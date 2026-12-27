//! Règles des noms de fichiers et de dossiers : validation, nettoyage d'une saisie, noms de
//! copie à la manière de Windows. Logique pure, aucun accès au disque.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::iter;
use std::ops::Range;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path};

use crate::chemin::{CleDeChemin, meme_chemin};
use crate::citation::citer;

/// Plus longue taille d'un nom, en unités UTF-16.
const LONGUEUR_MAX: usize = 255;

/// Ce qu'une extension laisse au reste du nom d'une copie qu'il faut raccourcir : la marque (« - Copie
/// (12345) ») et de quoi le reconnaître. Plus longue, elle se coupe comme le reste.
const PLACE_DE_LA_MARQUE: usize = 32;

/// Caractères qu'aucun nom ne peut contenir (les caractères sous U+0020 le sont aussi).
const INTERDITS: [char; 9] = ['\\', '/', ':', '*', '?', '"', '<', '>', '|'];

/// L'avis d'un renommage refusé : un autre élément du dossier porte ce nom.
pub const NOM_PRIS: &str = "Un élément porte déjà ce nom.";

/// Pourquoi un nom est refusé.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErreurNom {
    Vide,
    /// Nom réservé par Windows, en majuscules (« CON », « NUL »…).
    Reserve(String),
    CaracteresInterdits,
    /// « . », « .. » ou rien que des points.
    Points,
    TropLong,
    /// Un nom ne finit pas par un point ou une espace.
    FinInvalide,
}

impl fmt::Display for ErreurNom {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Vide => f.write_str("Le nom ne peut pas être vide."),
            Self::Reserve(nom) => write!(f, "« {nom} » est un nom réservé par Windows."),
            Self::CaracteresInterdits => {
                f.write_str("Un nom ne peut pas contenir \\ / : * ? \" < > |")
            }
            Self::Points => f.write_str("« . » et « .. » ne sont pas des noms possibles."),
            Self::TropLong => f.write_str("Ce nom est trop long (255 caractères au plus)."),
            Self::FinInvalide => {
                f.write_str("Un nom ne peut pas finir par un point ou une espace.")
            }
        }
    }
}

/// Retire les espaces de tête et de fin et les points de fin, comme Windows : seule l'espace
/// ordinaire compte (ni tabulation, ni espace insécable).
pub fn nettoyer_nom(saisie: &str) -> String {
    saisie
        .trim_start_matches(' ')
        .trim_end_matches([' ', '.'])
        .to_string()
}

/// Le nom d'un appareil réservé (« NUL » pour « nul.txt »), en majuscules : CON, PRN, AUX, NUL,
/// CONIN$, CONOUT$, COM1 à COM9 et LPT1 à LPT9, chiffres en exposant compris (Windows 11).
fn nom_reserve(nom: &str) -> Option<String> {
    let radical = nom.split('.').next().unwrap_or(nom).trim_end_matches(' ');
    let haut = radical.to_uppercase();
    let reserve = matches!(
        haut.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|p| {
        haut.strip_prefix(p).is_some_and(|n| {
            n.chars().count() == 1 && n.chars().all(|c| "123456789¹²³".contains(c))
        })
    });
    reserve.then_some(haut)
}

/// Vrai si aucun nom ne peut contenir `c`.
pub(crate) fn caractere_interdit(c: char) -> bool {
    c < '\u{20}' || INTERDITS.contains(&c)
}

/// Vérifie un nom déjà nettoyé : tout nom saisi passe d'abord par `nom_saisi`, qui le nettoie
/// puis appelle cette vérification (un point ou une espace de fin est refusé ici).
pub fn verifier_nom(nom: &str) -> Result<(), ErreurNom> {
    if nom.is_empty() {
        return Err(ErreurNom::Vide);
    }
    if nom == "." || nom == ".." {
        return Err(ErreurNom::Points);
    }
    if nom.encode_utf16().count() > LONGUEUR_MAX {
        return Err(ErreurNom::TropLong);
    }
    if nom.chars().any(caractere_interdit) {
        return Err(ErreurNom::CaracteresInterdits);
    }
    if nom.ends_with(['.', ' ']) {
        return Err(ErreurNom::FinInvalide);
    }
    match nom_reserve(nom) {
        Some(reserve) => Err(ErreurNom::Reserve(reserve)),
        None => Ok(()),
    }
}

/// Vrai si Windows pourrait lire dans `chemin` un autre nom que ceux écrits : il retire le point ou l'espace à la fin
/// d'un nom (« a. » devient « a », un autre fichier), et prend « nul.txt » pour un appareil. Un tel chemin ne se donne
/// ni au shell ni à un autre programme.
pub fn windows_le_corrige(chemin: &Path) -> bool {
    chemin.components().any(|composant| match composant {
        Component::Normal(nom) => verifier_nom(&nom.to_string_lossy()).is_err(),
        _ => false,
    })
}

/// Le premier nom de `chemin` dont Windows retire la fin, un point ou un espace : « a. » y devient « a », un autre
/// élément. Le shell et les autres programmes ne savent pas le nommer. `None` d'un chemin en `\\?\`, pris à la lettre.
/// Moins large que [`windows_le_corrige`] : « nul.txt », que Windows 11 lit bien dans un dossier, n'en est pas.
pub fn nom_que_windows_change(chemin: &Path) -> Option<&OsStr> {
    chemin.components().find_map(|composant| match composant {
        Component::Prefix(prefixe) if prefixe.kind().is_verbatim() => Some(None),
        Component::Normal(nom) if nom.to_string_lossy().ends_with(['.', ' ']) => Some(Some(nom)),
        _ => None,
    })?
}

/// Pourquoi rien ne se fait de `chemin`, à la suite de « … : » ; `None` si Windows n'en change aucun nom.
pub fn raison_du_nom_change(chemin: &Path) -> Option<String> {
    let nom = nom_que_windows_change(chemin)?;
    let cite = |nom: &OsStr| citer(&nom.to_string_lossy());
    let mut raison = format!("Windows ne sait pas nommer {}", cite(nom));
    if let Some(element) = chemin.file_name().filter(|&element| element != nom) {
        raison += &format!(", un dossier au-dessus de {}", cite(element));
    }
    Some(raison)
}

/// L'avis d'une action refusée à cause de `nom` (voir [`nom_que_windows_change`]).
pub fn avis_de_nom_change(nom: &OsStr) -> String {
    let nom = citer(&nom.to_string_lossy());
    format!("Windows ne sait pas nommer cet élément : {nom}")
}

/// La voie du renommage : nettoie la saisie puis la vérifie. Un reste fait seulement de points
/// (« . », « .. », « ... ») donne `Points`, avant que le nettoyage ne vide le nom.
pub fn nom_saisi(saisie: &str) -> Result<String, ErreurNom> {
    let rogne = saisie.trim_matches(' ');
    if !rogne.is_empty() && rogne.chars().all(|c| c == '.') {
        return Err(ErreurNom::Points);
    }
    let nom = nettoyer_nom(saisie);
    verifier_nom(&nom)?;
    Ok(nom)
}

/// Le nom libre d'un nouvel élément, comme Windows : « Nouveau dossier », puis
/// « Nouveau dossier (2) », « (3) »… ; avec extension, « Nouveau document texte.txt », puis
/// « Nouveau document texte (2).txt ». `existe` répond sans tenir compte de la casse.
pub fn nom_libre(base: &str, extension: Option<&str>, existe: impl Fn(&OsStr) -> bool) -> OsString {
    let fin = extension.map(|e| format!(".{e}")).unwrap_or_default();
    let premier = OsString::from(format!("{base}{fin}"));
    if !existe(&premier) {
        return premier;
    }
    (2..)
        .map(|n| OsString::from(format!("{base} ({n}){fin}")))
        .find(|nom| !existe(nom))
        .expect("la suite des nombres est infinie")
}

/// Le nom libre d'une copie faite dans le dossier de l'original, comme Windows : « x - Copie.txt »,
/// puis « x - Copie (2).txt »… Un dossier n'a pas d'extension, et une extension n'a pas d'espace
/// (`PathFindExtensionW`). Le nom est repris unité pour unité, même mal formé ; trop long avec sa
/// marque, il perd sa fin, avant l'extension.
pub fn nom_de_copie(nom: &OsStr, est_dossier: bool, pris: impl Fn(&OsStr) -> bool) -> OsString {
    iter::once(marquer(nom, est_dossier, " - Copie"))
        .chain((2..).map(|n| marquer(nom, est_dossier, &format!(" - Copie ({n})"))))
        .find(|copie| !pris(copie))
        .expect("la suite des nombres est infinie")
}

/// Les noms de ces éléments (nom, est un dossier), rendus distincts pour qu'ils arrivent ensemble dans un
/// même dossier : le premier garde le sien, l'homonyme devient « x (2).txt », ou le premier nombre qu'aucun
/// autre ne porte. La casse ne distingue pas, ni d'être un dossier.
pub fn noms_distincts(elements: &[(OsString, bool)]) -> Vec<OsString> {
    let mut distincts = Distincts {
        pris: (elements.iter())
            .map(|(nom, _)| CleDeChemin::de(nom))
            .collect(),
        ..Distincts::default()
    };
    let mut vus = HashSet::new();
    let distinct = |(nom, est_dossier): &(OsString, bool)| {
        if vus.insert(CleDeChemin::de(nom)) {
            nom.clone()
        } else {
            distincts.numeroter(nom, *est_dossier)
        }
    };
    elements.iter().map(distinct).collect()
}

/// La règle de [`noms_distincts`] pour des noms qui arrivent un par un, sans connaître les suivants.
#[derive(Debug, Default)]
pub struct Distincts {
    pris: HashSet<CleDeChemin>,
    /// Le prochain nombre à essayer, pour chaque nom numéroté de zéros (« x (0).txt », « x (00).txt ») : des noms trop longs qui
    /// se raccourcissent au même le partagent, sans quoi chacun referait tous les essais des autres.
    suivants: HashMap<CleDeChemin, u32>,
    /// Les noms essayés.
    #[cfg(test)]
    essais: u64,
}

impl Distincts {
    /// `nom`, ou son premier numéro libre s'il est déjà pris ; ce qui est rendu devient pris.
    pub fn nommer(&mut self, nom: &OsStr, est_dossier: bool) -> OsString {
        if self.pris.insert(CleDeChemin::de(nom)) {
            return nom.to_owned();
        }
        self.numeroter(nom, est_dossier)
    }

    fn numeroter(&mut self, nom: &OsStr, est_dossier: bool) -> OsString {
        let mut chiffres = 1;
        loop {
            let famille = marquer(nom, est_dossier, &format!(" ({:0chiffres$})", 0));
            let premier = 10_u32.pow(chiffres as u32 - 1).max(2);
            let n = (self.suivants.entry(CleDeChemin::de(&famille))).or_insert(premier);
            while n.to_string().len() == chiffres {
                let essaye = marquer(nom, est_dossier, &format!(" ({n})"));
                *n += 1;
                #[cfg(test)]
                {
                    self.essais += 1;
                }
                if self.pris.insert(CleDeChemin::de(&essaye)) {
                    return essaye;
                }
            }
            chiffres += 1;
        }
    }
}

/// `nom` dans la limite de Windows : trop long, il perd sa fin, avant l'extension.
pub fn raccourci(nom: &OsStr, est_dossier: bool) -> OsString {
    marquer(nom, est_dossier, "")
}

/// `nom`, `marque` mise avant son extension, dans la limite de Windows (voir [`nom_de_copie`]).
fn marquer(nom: &OsStr, est_dossier: bool, marque: &str) -> OsString {
    let unites: Vec<u16> = nom.encode_wide().collect();
    let point = (unites.iter())
        .rposition(|&u| u == u16::from(b'.'))
        .filter(|&point| !est_dossier && !unites[point..].contains(&u16::from(b' ')));
    let tient = unites.len() + marque.len() <= LONGUEUR_MAX;
    let point =
        point.filter(|point| tient || unites.len() - point + PLACE_DE_LA_MARQUE <= LONGUEUR_MAX);
    let (base, extension) = unites.split_at(point.unwrap_or(unites.len()));
    let place = LONGUEUR_MAX.saturating_sub(marque.len() + extension.len());
    let mut marque_mise = OsString::from_wide(debut_entier(base, place));
    marque_mise.push(marque);
    marque_mise.push(OsString::from_wide(extension));
    marque_mise
}

/// Les `place` premières unités d'un nom, sans couper en deux un caractère qui en prend deux.
fn debut_entier(unites: &[u16], place: usize) -> &[u16] {
    let premiere_moitie = |u: u16| (0xD800..0xDC00).contains(&u);
    let seconde_moitie = |u: u16| (0xDC00..0xE000).contains(&u);
    match unites.get(place) {
        None => unites,
        Some(&u) if place > 0 && seconde_moitie(u) && premiere_moitie(unites[place - 1]) => {
            &unites[..place - 1]
        }
        Some(_) => &unites[..place],
    }
}

/// Vrai si deux noms sont le même pour NTFS : égalité sans casse.
pub fn meme_nom(a: &OsStr, b: &OsStr) -> bool {
    meme_chemin(a, b)
}

/// La plage choisie d'abord dans un champ de renommage : le nom sans son extension (le dernier
/// point, sauf en tête), le nom entier pour un dossier. En **octets UTF-8**, comme
/// `TextInput.set-selection-offsets`.
pub fn etendue_du_nom(nom: &str, est_dossier: bool) -> Range<usize> {
    if est_dossier {
        return 0..nom.len();
    }
    match nom.rfind('.') {
        Some(point) if point > 0 => 0..point,
        _ => 0..nom.len(),
    }
}

/// Le type que Windows donne au fichier `nom`, donc ce qu'il lance pour l'ouvrir (`PathFindExtension`) : ce qui suit son dernier
/// point, même en tête (« .bat » est un script), une fois ôtés les points et les espaces de la fin, qu'il ne garde pas. À prendre
/// pour tout contrôle de ce qui s'exécute : `Path::extension` ne voit aucun type dans « .bat ».
pub fn type_de_windows(nom: &str) -> Option<&str> {
    let (_, fin) = nom.trim_end_matches(['.', ' ']).rsplit_once('.')?;
    Some(fin)
}

#[cfg(test)]
mod regles;

#[cfg(test)]
mod tests {
    use super::*;
    use essais_par_regles::prelude::*;

    #[test]
    fn noms_interdits() {
        assert_eq!(verifier_nom(""), Err(ErreurNom::Vide));
        assert_eq!(verifier_nom("a:b"), Err(ErreurNom::CaracteresInterdits));
        assert_eq!(verifier_nom("a\u{1}b"), Err(ErreurNom::CaracteresInterdits));
        assert_eq!(
            verifier_nom("nul.txt"),
            Err(ErreurNom::Reserve("NUL".into()))
        );
        assert_eq!(verifier_nom("Com9"), Err(ErreurNom::Reserve("COM9".into())));
        for (nom, reserve) in [
            ("prn", "PRN"),
            ("aux", "AUX"),
            ("lpt1", "LPT1"),
            ("con .txt", "CON"),
            ("conin$", "CONIN$"),
            ("CONOUT$.log", "CONOUT$"),
            ("com¹", "COM¹"),
            ("LPT³.txt", "LPT³"),
        ] {
            assert_eq!(
                verifier_nom(nom),
                Err(ErreurNom::Reserve(reserve.into())),
                "{nom}"
            );
        }
        assert!(verifier_nom("COM0").is_ok());
        assert!(verifier_nom("COM10").is_ok());
        assert_eq!(verifier_nom("a."), Err(ErreurNom::FinInvalide));
        assert_eq!(verifier_nom("a "), Err(ErreurNom::FinInvalide));
        // 127 émojis + 1 caractère = 255 unités UTF-16 : permis ; une de plus : trop long
        assert!(verifier_nom(&format!("{}a", "😀".repeat(127))).is_ok());
        assert_eq!(
            verifier_nom(&format!("{}ab", "😀".repeat(127))),
            Err(ErreurNom::TropLong)
        );
        // seule l'espace ordinaire se retire (comme Windows)
        assert_eq!(nettoyer_nom("\u{a0}a\u{a0}"), "\u{a0}a\u{a0}");
        assert_eq!(nettoyer_nom(" . a. . "), ". a");
        assert!(verifier_nom("console").is_ok());
        assert_eq!(verifier_nom(".."), Err(ErreurNom::Points));
        assert!(verifier_nom(&"é".repeat(256)).is_err());
        assert!(verifier_nom(&"é".repeat(255)).is_ok());
        // 128 émojis = 256 unités UTF-16 : trop long, alors que 128 caractères.
        assert_eq!(verifier_nom(&"😀".repeat(128)), Err(ErreurNom::TropLong));
        assert!(verifier_nom("😀 photo; été.jpg").is_ok());
        assert_eq!(nettoyer_nom("  rapport.  "), "rapport");
        assert_eq!(nettoyer_nom(".gitignore"), ".gitignore");
        assert_eq!(nom_saisi(" .. "), Err(ErreurNom::Points));
        assert_eq!(nom_saisi("..."), Err(ErreurNom::Points));
        assert_eq!(nom_saisi("  rapport.  "), Ok("rapport".to_string()));
        assert_eq!(nom_saisi("   "), Err(ErreurNom::Vide));
        assert_eq!(nom_saisi(" a|b "), Err(ErreurNom::CaracteresInterdits));
    }

    #[test]
    fn un_chemin_que_windows_corrige_se_reconnait() {
        for chemin in [
            r"C:\x\a.",
            r"C:\x\a ",
            r"C:\x\a. .",
            r"C:\x.\a",
            r"C:\x \a",
            r"C:\x\nul.txt",
            r"C:\aux\a",
            r"\\serveur\partage\a.",
            r"\\?\C:\x\a.",
            r"\\?\Volume{12345678-0000-0000-0000-000000000000}\a ",
        ] {
            assert!(windows_le_corrige(Path::new(chemin)), "{chemin}");
        }
        for chemin in [
            r"C:\",
            r"C:\x\..a",
            r"C:\x.y\ a.txt",
            r"C:\x\console",
            r"\\serveur\partage\été\a",
            r"\\?\C:\x\a",
        ] {
            assert!(!windows_le_corrige(Path::new(chemin)), "{chemin}");
        }
        // Une moitié de caractère seule reste telle quelle.
        let seule = OsString::from_wide(&[u16::from(b'a'), 0xD800]);
        assert!(!windows_le_corrige(&Path::new(r"C:\x").join(seule)));
    }

    #[test]
    fn la_raison_dit_si_c_est_un_dossier_au_dessus() {
        let raison = |chemin| raison_du_nom_change(Path::new(chemin));
        let (d, x) = (citer("d."), citer("x.txt"));
        assert_eq!(
            raison(r"C:\d."),
            Some(format!("Windows ne sait pas nommer {d}"))
        );
        assert_eq!(
            raison(r"C:\d.\e\x.txt"),
            Some(format!(
                "Windows ne sait pas nommer {d}, un dossier au-dessus de {x}"
            ))
        );
        assert_eq!(raison(r"C:\d"), None);
    }

    #[test]
    fn les_noms_que_windows_change() {
        for (chemin, nom) in [
            (r"C:\x\a.", "a."),
            (r"C:\x\a ", "a "),
            (r"C:\d.\x.txt", "d."),
            (r"C:\d. \a.", "d. "),
            (r"C:\x\...", "..."),
            (r"\\serveur\partage\a.", "a."),
            ("a.", "a."),
        ] {
            assert_eq!(
                nom_que_windows_change(Path::new(chemin)),
                Some(OsStr::new(nom)),
                "{chemin}"
            );
        }
        for chemin in [
            r"C:\",
            r"C:\x\.\..\a",
            r"C:\x\nul.txt",
            r"C:\x\.a b",
            r"\\?\C:\x\a.",
            r"\\?\UNC\serveur\partage\a.",
        ] {
            assert_eq!(nom_que_windows_change(Path::new(chemin)), None, "{chemin}");
        }
    }

    proptest::proptest! {
        #![proptest_config(reglages(2000))]

        /// Windows rend tel quel tout chemin qui n'est pas reconnu.
        #[test]
        fn ce_qui_n_est_pas_reconnu_reste_tel_quel(noms in vec("[a. 1]{1,4}|(nul|com1|LPT9)[. a]{0,2}", 1..4)) {
            let chemin = Path::new(r"C:\").join(noms.join(r"\"));
            let parents = noms.iter().any(|nom| nom == "." || nom == "..");
            let absolu = std::path::absolute(&chemin).unwrap();
            if !parents && !windows_le_corrige(&chemin) {
                prop_assert_eq!(absolu.as_os_str(), chemin.as_os_str());
            }
        }
    }

    #[test]
    fn messages_d_erreur() {
        assert_eq!(ErreurNom::Vide.to_string(), "Le nom ne peut pas être vide.");
        assert_eq!(
            ErreurNom::Reserve("CON".into()).to_string(),
            "« CON » est un nom réservé par Windows."
        );
        assert_eq!(
            ErreurNom::CaracteresInterdits.to_string(),
            "Un nom ne peut pas contenir \\ / : * ? \" < > |"
        );
        assert_eq!(
            ErreurNom::Points.to_string(),
            "« . » et « .. » ne sont pas des noms possibles."
        );
        assert_eq!(
            ErreurNom::TropLong.to_string(),
            "Ce nom est trop long (255 caractères au plus)."
        );
        assert_eq!(
            ErreurNom::FinInvalide.to_string(),
            "Un nom ne peut pas finir par un point ou une espace."
        );
    }

    #[test]
    fn nom_libre_comme_windows() {
        let existants = ["nouveau dossier", "Nouveau dossier (2)"];
        let existe = |nom: &OsStr| existants.iter().any(|e| meme_nom(OsStr::new(e), nom));
        assert_eq!(
            nom_libre("Nouveau dossier", None, existe),
            OsString::from("Nouveau dossier (3)")
        );
        assert_eq!(
            nom_libre("Nouveau document texte", Some("txt"), existe),
            OsString::from("Nouveau document texte.txt")
        );
        let pris = ["Nouveau document texte.txt"];
        let existe = |nom: &OsStr| pris.iter().any(|e| meme_nom(OsStr::new(e), nom));
        assert_eq!(
            nom_libre("Nouveau document texte", Some("txt"), existe),
            OsString::from("Nouveau document texte (2).txt")
        );
        assert_eq!(
            nom_libre("Nouveau dossier", None, |_| false),
            OsString::from("Nouveau dossier")
        );
    }

    #[test]
    fn nom_de_copie_comme_windows() {
        let copie = |nom: &str, est_dossier| {
            nom_de_copie(OsStr::new(nom), est_dossier, |_| false)
                .into_string()
                .unwrap()
        };
        for (nom, attendu) in [
            ("x.txt", "x - Copie.txt"),
            ("archive.tar.gz", "archive.tar - Copie.gz"),
            (".gitignore", " - Copie.gitignore"),
            ("sans", "sans - Copie"),
            ("Rapport v1.2 final", "Rapport v1.2 final - Copie"),
            ("x - Copie.txt", "x - Copie - Copie.txt"),
        ] {
            assert_eq!(copie(nom, false), attendu);
        }
        assert_eq!(copie("v1.2", true), "v1.2 - Copie");

        let pris = ["X - COPIE.txt", "x - Copie (2).txt"];
        let pris = |nom: &OsStr| pris.iter().any(|p| meme_nom(OsStr::new(p), nom));
        assert_eq!(
            nom_de_copie(OsStr::new("x.txt"), false, pris),
            "x - Copie (3).txt"
        );

        // Une moitié de paire isolée reste telle quelle.
        let casse = |fin: &str| {
            let mut nom = OsString::from_wide(&[0xD800]);
            nom.push(fin);
            nom
        };
        assert_eq!(
            nom_de_copie(&casse(".txt"), false, |_| false),
            casse(" - Copie.txt")
        );
    }

    #[test]
    fn des_homonymes_arrivent_sous_des_noms_distincts() {
        let distincts = |elements: &[(&str, bool)]| {
            let elements: Vec<_> = (elements.iter())
                .map(|&(nom, est_dossier)| (OsString::from(nom), est_dossier))
                .collect();
            let noms = noms_distincts(&elements).into_iter();
            noms.map(|nom| nom.into_string().unwrap())
                .collect::<Vec<_>>()
        };
        let (fichier, dossier) = (false, true);
        assert_eq!(
            distincts(&[("a.txt", fichier), ("b.txt", fichier)]),
            ["a.txt", "b.txt"]
        );
        // Deux fichiers, une autre casse.
        assert_eq!(
            distincts(&[
                ("été.txt", fichier),
                ("été.txt", fichier),
                ("ÉTÉ.TXT", fichier)
            ]),
            ["été.txt", "été (2).txt", "ÉTÉ (3).TXT"]
        );
        // Un fichier et un dossier ; le point d'un dossier n'est pas celui d'une extension.
        assert_eq!(
            distincts(&[("v1.2", fichier), ("v1.2", dossier), ("v1.2", dossier)]),
            ["v1.2", "v1.2 (2)", "v1.2 (3)"]
        );
        // Un numéro déjà porté dans le lot, avant ou après, ne se redonne pas.
        assert_eq!(
            distincts(&[
                ("x.txt", fichier),
                ("x.txt", fichier),
                ("X (2).txt", fichier),
                ("x (2).txt", fichier),
            ]),
            ["x.txt", "x (3).txt", "X (2).txt", "x (2) (2).txt"]
        );
    }

    #[test]
    fn des_noms_qui_arrivent_un_par_un_restent_distincts() {
        let mut distincts = Distincts::default();
        let mut nommer = |nom: &str| distincts.nommer(OsStr::new(nom), false);
        assert_eq!(nommer("x.txt"), "x.txt");
        assert_eq!(nommer("X.TXT"), "X (2).TXT");
        // Le vrai « x (2).txt » vient après : son nom est pris.
        assert_eq!(nommer("x (2).txt"), "x (2) (2).txt");
        assert_eq!(nommer("x.txt"), "x (3).txt");
    }

    /// Des noms trop longs qui, numérotés, se raccourcissent au même : chacun ne repart pas de 2.
    #[test]
    fn numeroter_de_longs_noms_reste_rapide() {
        let mut distincts = Distincts::default();
        let mut vus = HashSet::new();
        for _ in 0..2 {
            for i in 0..2000 {
                let nom = OsString::from(format!("{}{i:04}", "x".repeat(251)));
                assert!(vus.insert(distincts.nommer(&nom, true)));
            }
        }
        assert!(distincts.essais < 2100, "{}", distincts.essais);
    }

    #[test]
    fn meme_nom_sans_casse() {
        assert!(meme_nom(OsStr::new("Été.TXT"), OsStr::new("été.txt")));
        assert!(!meme_nom(OsStr::new("Ete"), OsStr::new("Été")));
    }

    #[test]
    fn etendue_sans_extension() {
        assert_eq!(etendue_du_nom("photo.jpg", false), 0..5);
        assert_eq!(etendue_du_nom("archive.tar.gz", false), 0..11);
        assert_eq!(etendue_du_nom(".gitignore", false), 0..10);
        assert_eq!(etendue_du_nom("sans", false), 0..4);
        assert_eq!(etendue_du_nom("Photos.2024", true), 0..11);
        assert_eq!(etendue_du_nom("été.txt", false), 0..5); // octets
    }

    /// Trouvé par les essais par règles (`regles.rs`).
    #[test]
    fn la_copie_d_un_nom_presque_a_la_limite_est_raccourcie() {
        let copie = |nom: &str, est_dossier| {
            let copie = nom_de_copie(OsStr::new(nom), est_dossier, |_| false);
            assert_eq!(verifier_nom(copie.to_str().unwrap()), Ok(()));
            copie.into_string().unwrap()
        };
        let long = "x".repeat(251);
        let coupe = "x".repeat(243);
        assert_eq!(
            copie(&format!("{long}.txt"), false),
            format!("{coupe} - Copie.txt")
        );
        assert_eq!(
            copie(&"x".repeat(255), true),
            format!("{} - Copie", "x".repeat(247))
        );
        // Un caractère de deux unités n'est pas coupé en son milieu.
        let emoji = format!("{}😀xxxx", "x".repeat(246));
        assert_eq!(copie(&emoji, false), format!("{} - Copie", "x".repeat(246)));
        // Une fin trop longue pour être une extension se coupe comme le reste.
        let fin = format!("c.{}", "e".repeat(250));
        assert_eq!(copie(&fin, false), format!("{} - Copie", &fin[..247]));
        // Rien ne change pour un nom qui tient.
        let tient = "x".repeat(243);
        assert_eq!(
            copie(&format!("{tient}.txt"), false),
            format!("{tient} - Copie.txt")
        );
        // Pas même sa longue extension.
        let extension = "e".repeat(245);
        let nom = format!("c.{extension}");
        assert_eq!(copie(&nom, false), format!("c - Copie.{extension}"));
    }

    #[test]
    fn le_type_se_lit_comme_windows_le_lit() {
        for (nom, attendu) in [
            (".exe", Some("exe")),
            (".bat", Some("bat")),
            ("a.exe.", Some("exe")),
            ("a.exe  ", Some("exe")),
            ("a.EXE . .", Some("EXE")),
            ("a.txt:b.exe", Some("exe")),
            ("facture.pdf.exe", Some("exe")),
            (".gitignore", Some("gitignore")),
            ("notes", None),
            ("notes.", None),
            ("...", None),
            ("", None),
        ] {
            assert_eq!(type_de_windows(nom), attendu, "{nom:?}");
        }
    }
}
