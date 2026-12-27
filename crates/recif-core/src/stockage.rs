//! Lecture et écriture des fichiers de données : jamais de perte silencieuse.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use serde::Serialize;
use serde::de::DeserializeOwned;

/// `<nom complet><suffixe>` à côté de `chemin` (`etat.json` donne `etat.json.bak`).
fn avec_suffixe(chemin: &Path, suffixe: &str) -> PathBuf {
    let mut nom = chemin.as_os_str().to_owned();
    nom.push(suffixe);
    PathBuf::from(nom)
}

/// Les attentes avant chaque nouvelle tentative de lire un fichier qui existe peut-être mais ne
/// s'est pas lu (verrouillé un instant par un antivirus ou une sauvegarde) : 175 ms au plus, au
/// démarrage, et seulement dans ce cas.
const NOUVELLES_TENTATIVES: [Duration; 3] = [
    Duration::from_millis(25),
    Duration::from_millis(50),
    Duration::from_millis(100),
];

/// Ce que rend la lecture d'un fichier de données.
#[derive(Debug)]
pub struct Lecture<T> {
    /// Les valeurs lues, ou celles par défaut.
    pub valeurs: T,
    /// Le fichier existe peut-être, mais il ne s'est pas lu, même après les nouvelles
    /// tentatives (verrouillé, accès refusé, erreur du disque, partage réseau ou disque
    /// injoignable) : `valeurs` sont celles par défaut, et le fichier ne doit pas être réécrit
    /// pendant la session, sous peine de perdre ce qu'il contient.
    pub illisible: Option<io::Error>,
}

impl<T: Default> Lecture<T> {
    fn par_defaut(illisible: Option<io::Error>) -> Self {
        Self {
            valeurs: T::default(),
            illisible,
        }
    }
}

/// Lit un fichier JSON. Fichier absent (le système le dit introuvable, voir [`dit_absent`]) :
/// `Default`, sans rien copier. Contenu abîmé (pas de l'UTF-8, JSON invalide) : `Default`, et le
/// fichier est mis de côté (voir [`mettre_de_cote`]) pour que l'utilisateur ne perde pas ce qu'il
/// contenait ; si cette copie échoue aussi, on rend quand même `Default` : l'appli doit démarrer.
/// Fichier qui ne se lit pas, ou que le système ne trouve pas sans prouver qu'il est absent
/// (partage réseau, disque) : relu après de courtes attentes (voir [`NOUVELLES_TENTATIVES`]),
/// puis `Default`, sans rien copier, et l'erreur dans [`Lecture::illisible`].
pub fn lire_json<T: DeserializeOwned + Default>(chemin: &Path) -> Lecture<T> {
    lire_avec(chemin, lire_le_fichier, thread::sleep, |texte| {
        serde_json::from_str(texte).ok()
    })
}

fn lire_le_fichier(chemin: &Path) -> io::Result<String> {
    fs::read_to_string(chemin)
}

/// Vrai si le système dit le fichier absent, seul cas où il n'y a rien à garder. Sous Windows,
/// seuls `ERROR_FILE_NOT_FOUND` (2) et `ERROR_PATH_NOT_FOUND` (3) le prouvent : std range aussi
/// sous `ErrorKind::NotFound` `ERROR_BAD_NETPATH` (53), `ERROR_BAD_NET_NAME` (67) et
/// `ERROR_INVALID_DRIVE` (15), un partage qui hoquette ou un disque débranché, derrière lesquels
/// le fichier existe peut-être (R138).
fn dit_absent(erreur: &io::Error) -> bool {
    if cfg!(windows) {
        const ERROR_FILE_NOT_FOUND: i32 = 2;
        const ERROR_PATH_NOT_FOUND: i32 = 3;
        matches!(
            erreur.raw_os_error(),
            Some(ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND)
        )
    } else {
        erreur.kind() == io::ErrorKind::NotFound
    }
}

/// Le contenu de `chemin`, relu comme par [`lire_json`] s'il ne se laisse pas lire ; `None` s'il est absent.
/// L'erreur dit de ne pas le réécrire (voir [`Lecture::illisible`]).
pub fn lire_octets(chemin: &Path) -> io::Result<Option<Vec<u8>>> {
    insister(chemin, |chemin| fs::read(chemin), thread::sleep)
}

/// Lit par `lire`, encore après chaque attente de [`NOUVELLES_TENTATIVES`] ; `None` si le fichier est absent :
/// il n'y a rien à garder. Un autre « introuvable » (réseau, disque) est une lecture manquée. Un contenu
/// abîmé (`InvalidData`) a été lu : il se rend aussitôt.
fn insister<T>(
    chemin: &Path,
    mut lire: impl FnMut(&Path) -> io::Result<T>,
    mut attendre: impl FnMut(Duration),
) -> io::Result<Option<T>> {
    let mut attentes = NOUVELLES_TENTATIVES.iter();
    loop {
        match lire(chemin) {
            Ok(lu) => return Ok(Some(lu)),
            Err(e) if e.kind() == io::ErrorKind::InvalidData => return Err(e),
            Err(e) if dit_absent(&e) => return Ok(None),
            Err(e) => match attentes.next() {
                Some(&attente) => attendre(attente),
                None => return Err(e),
            },
        }
    }
}

/// La lecture de [`lire_json`] ; `lire` lit le fichier (le disque, hors des
/// essais), `attendre` fait les attentes entre les tentatives.
fn lire_avec<T: Default>(
    chemin: &Path,
    lire: impl FnMut(&Path) -> io::Result<String>,
    attendre: impl FnMut(Duration),
    analyser: impl FnOnce(&str) -> Option<T>,
) -> Lecture<T> {
    let texte = match insister(chemin, lire, attendre) {
        Ok(Some(texte)) => texte,
        Ok(None) => return Lecture::par_defaut(None),
        // Pas de l'UTF-8 : le contenu est abîmé.
        Err(e) if e.kind() == io::ErrorKind::InvalidData => {
            // Voulu : sans copie possible, les valeurs par défaut se rendent quand même.
            let _ = mettre_de_cote(chemin);
            return Lecture::par_defaut(None);
        }
        Err(e) => return Lecture::par_defaut(Some(e)),
    };
    match analyser(&texte) {
        Some(valeurs) => Lecture {
            valeurs,
            illisible: None,
        },
        None => {
            // Voulu : sans copie possible, les valeurs par défaut se rendent quand même.
            let _ = mettre_de_cote(chemin);
            Lecture::par_defaut(None)
        }
    }
}

/// Au-delà, plus aucune copie : l'appelant garde alors le fichier tel quel.
const COPIES_MAX: usize = 99;

/// Copie `chemin` en `<nom complet>.bak`, ou en `.2.bak`, `.3.bak`… si une copie plus ancienne y est : aucune
/// n'est jamais remplacée. Le même contenu ne se copie qu'une fois. En erreur, rien n'est gardé : le fichier
/// ne doit pas être réécrit. Rend la copie ; `None` sans fichier à copier.
pub fn mettre_de_cote(chemin: &Path) -> io::Result<Option<PathBuf>> {
    let Some(contenu) = lire_octets(chemin)? else {
        return Ok(None);
    };
    for numero in 1..=COPIES_MAX {
        let copie = match numero {
            1 => avec_suffixe(chemin, ".bak"),
            _ => avec_suffixe(chemin, &format!(".{numero}.bak")),
        };
        match fs::File::create_new(&copie) {
            Ok(mut fichier) => {
                let ecrit = (fichier.write_all(&contenu)).and_then(|()| fichier.sync_all());
                if ecrit.is_err() {
                    drop(fichier);
                    let _ = fs::remove_file(&copie);
                }
                return ecrit.map(|()| Some(copie));
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                if fs::read(&copie).is_ok_and(|ancien| ancien == contenu) {
                    return Ok(Some(copie));
                }
            }
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("trop de copies plus anciennes"))
}

/// Supprime les [`copies`] de `chemin`, qui lui-même reste. En erreur, il en reste peut-être.
pub fn effacer_les_copies(chemin: &Path) -> io::Result<()> {
    let mut manquee = None;
    for copie in copies(chemin)? {
        if let Err(e) = fs::remove_file(copie)
            && !dit_absent(&e)
        {
            manquee = Some(e);
        }
    }
    manquee.map_or(Ok(()), Err)
}

/// Ce que [`mettre_de_cote`] a gardé de `chemin`, et ce qu'une écriture coupée en a laissé ([`provisoire`], de
/// n'importe quel processus).
pub fn copies(chemin: &Path) -> io::Result<Vec<PathBuf>> {
    let (Some(dossier), Some(nom)) = (chemin.parent(), chemin.file_name()) else {
        return Ok(Vec::new());
    };
    let nom = nom.to_string_lossy().to_lowercase();
    let est_une_copie = |autre: &str| {
        let numero = |n: &str| !n.is_empty() && n.bytes().all(|o| o.is_ascii_digit());
        match autre.to_lowercase().strip_prefix(&nom) {
            Some(".bak") => true,
            Some(suffixe) => (suffixe.strip_prefix('.'))
                .and_then(|s| s.strip_suffix(".bak").or(s.strip_suffix(".tmp")))
                .is_some_and(numero),
            None => false,
        }
    };
    let voisins = match fs::read_dir(dossier) {
        Err(e) if dit_absent(&e) => return Ok(Vec::new()),
        voisins => voisins?,
    };
    let mut trouvees = Vec::new();
    for voisin in voisins {
        let voisin = voisin?;
        if est_une_copie(&voisin.file_name().to_string_lossy()) {
            trouvees.push(voisin.path());
        }
    }
    Ok(trouvees)
}

/// Écrit `valeur` en JSON indenté dans `chemin`, de façon atomique (voir [`ecrire_atomique`]).
pub fn ecrire_json<T: Serialize>(chemin: &Path, valeur: &T) -> io::Result<()> {
    let texte = serde_json::to_string_pretty(valeur).map_err(io::Error::other)?;
    ecrire_atomique(chemin, texte.as_bytes())
}

/// Le fichier provisoire d'une écriture de `chemin` : `<nom complet>.<processus>.tmp`. Deux
/// processus qui écrivent le même fichier (l'instance et l'essai de fluidité) n'écrivent pas le
/// même provisoire.
fn provisoire(chemin: &Path) -> PathBuf {
    avec_suffixe(chemin, &format!(".{}.tmp", std::process::id()))
}

/// Écrit `contenu` dans `chemin` sans jamais laisser un fichier à moitié écrit : le fichier
/// provisoire (voir [`provisoire`]) est écrit et synchronisé, puis renommé sur la cible (qu'il
/// remplace). Crée le dossier parent s'il manque. En cas d'erreur, le provisoire est supprimé.
pub fn ecrire_atomique(chemin: &Path, contenu: &[u8]) -> io::Result<()> {
    ecrire_atomique_avec(chemin, contenu, |de, vers| fs::rename(de, vers))
}

/// [`ecrire_atomique`], où `ranger` met le provisoire à sa place, sur ce qui y est.
pub fn ecrire_atomique_avec(
    chemin: &Path,
    contenu: &[u8],
    ranger: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    if let Some(parent) = chemin.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    let provisoire = provisoire(chemin);
    let resultat = (|| {
        let mut fichier = fs::File::create(&provisoire)?;
        fichier.write_all(contenu)?;
        fichier.sync_all()?;
        drop(fichier);
        ranger(&provisoire, chemin)
    })();
    if resultat.is_err() {
        let _ = fs::remove_file(&provisoire);
    }
    resultat
}

#[cfg(test)]
mod tests {
    use super::*;

    type Nombres = Vec<u32>;

    #[test]
    fn fichier_absent_donne_le_defaut_sans_copie() {
        let dossier = tempfile::tempdir().unwrap();
        let chemin = dossier.path().join("etat.json");
        let lecture: Lecture<Nombres> = lire_json(&chemin);
        assert_eq!(lecture.valeurs, Nombres::new());
        assert!(lecture.illisible.is_none(), "absent n'est pas illisible");
        assert!(!dossier.path().join("etat.json.bak").exists());
    }

    #[test]
    fn fichier_illisible_donne_le_defaut_et_une_copie() {
        let dossier = tempfile::tempdir().unwrap();
        let chemin = dossier.path().join("etat.json");
        fs::write(&chemin, "{{{").unwrap();
        let lecture: Lecture<Nombres> = lire_json(&chemin);
        assert_eq!(lecture.valeurs, Nombres::new());
        assert!(lecture.illisible.is_none(), "abîmé n'est pas illisible");
        let copie = dossier.path().join("etat.json.bak");
        assert_eq!(fs::read_to_string(copie).unwrap(), "{{{");
    }

    #[test]
    fn la_copie_precedente_reste() {
        let dossier = tempfile::tempdir().unwrap();
        let chemin = dossier.path().join("etat.json");
        let copie = dossier.path().join("etat.json.bak");
        fs::write(&copie, "ancienne").unwrap();
        fs::write(&chemin, "[[[").unwrap();
        let _: Lecture<Nombres> = lire_json(&chemin);
        assert_eq!(fs::read_to_string(copie).unwrap(), "ancienne");
        let copie = dossier.path().join("etat.json.2.bak");
        assert_eq!(fs::read_to_string(copie).unwrap(), "[[[");
    }

    #[test]
    fn un_fichier_mis_de_cote_ne_remplace_aucune_copie_et_ne_se_copie_qu_une_fois() {
        let dossier = tempfile::tempdir().unwrap();
        let chemin = dossier.path().join("pages.json");
        for contenu in ["un", "deux", "deux", "un", "trois"] {
            fs::write(&chemin, contenu).unwrap();
            mettre_de_cote(&chemin).unwrap();
        }
        let copie = |nom: &str| fs::read_to_string(dossier.path().join(nom)).unwrap();
        assert_eq!(copie("pages.json.bak"), "un");
        assert_eq!(copie("pages.json.2.bak"), "deux");
        assert_eq!(copie("pages.json.3.bak"), "trois");
        assert_eq!(fichiers(dossier.path()).len(), 4);
    }

    /// Les noms des fichiers du dossier, triés.
    fn fichiers(dossier: &Path) -> Vec<String> {
        let mut noms: Vec<String> = fs::read_dir(dossier)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        noms.sort();
        noms
    }

    #[test]
    fn ecriture_remplace_entierement_et_ne_laisse_pas_de_tmp() {
        let dossier = tempfile::tempdir().unwrap();
        let chemin = dossier.path().join("etat.json");
        ecrire_atomique(&chemin, b"un contenu assez long").unwrap();
        ecrire_atomique(&chemin, b"court").unwrap();
        assert_eq!(fs::read(&chemin).unwrap(), b"court");
        assert_eq!(fichiers(dossier.path()), ["etat.json"]);
    }

    #[test]
    fn le_fichier_provisoire_est_propre_au_processus() {
        // Deux processus (l'instance et l'essai de fluidité) n'écrivent pas le même.
        let provisoire = provisoire(Path::new(r"C:\Recif\etat.json"));
        assert_eq!(
            provisoire,
            PathBuf::from(format!(r"C:\Recif\etat.json.{}.tmp", std::process::id()))
        );
    }

    #[test]
    fn texte_qui_n_est_pas_de_l_utf8_donne_le_defaut_et_une_copie() {
        let dossier = tempfile::tempdir().unwrap();
        let chemin = dossier.path().join("etat.json");
        fs::write(&chemin, [0xFF, 0xFE, b'x']).unwrap();
        let lecture: Lecture<Nombres> = lire_json(&chemin);
        assert_eq!(lecture.valeurs, Nombres::new());
        assert!(lecture.illisible.is_none());
        let copie = dossier.path().join("etat.json.bak");
        assert_eq!(fs::read(copie).unwrap(), [0xFF, 0xFE, b'x']);
    }

    /// Ouvre `chemin` sans partage, comme un antivirus : personne d'autre ne le lit.
    #[cfg(windows)]
    fn verrouiller(chemin: &Path) -> fs::File {
        use std::os::windows::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(chemin)
            .unwrap()
    }

    #[cfg(windows)]
    #[test]
    fn fichier_verrouille_un_instant_se_relit() {
        let dossier = tempfile::tempdir().unwrap();
        let chemin = dossier.path().join("etat.json");
        fs::write(&chemin, "[7]").unwrap();
        let mut verrou = Some(verrouiller(&chemin));
        let mut attentes = Vec::new();
        // Le verrou part pendant la première attente.
        let lecture = lire_avec(
            &chemin,
            lire_le_fichier,
            |attente| {
                attentes.push(attente);
                verrou.take();
            },
            |texte| serde_json::from_str::<Nombres>(texte).ok(),
        );
        assert_eq!(lecture.valeurs, [7], "relu après l'attente");
        assert!(lecture.illisible.is_none());
        assert_eq!(attentes, [Duration::from_millis(25)]);
    }

    #[cfg(windows)]
    #[test]
    fn fichier_qui_reste_illisible_donne_le_defaut_sans_copie() {
        let dossier = tempfile::tempdir().unwrap();
        let chemin = dossier.path().join("etat.json");
        fs::write(&chemin, "[1, 2]").unwrap();
        let verrou = verrouiller(&chemin);
        // Les vraies attentes (175 ms au plus), toutes vaines : le contenu est bon, rien n'est
        // copié, et l'erreur dit à l'appli de ne pas réécrire le fichier.
        let lecture: Lecture<Vec<u32>> = lire_json(&chemin);
        assert!(lecture.valeurs.is_empty());
        let erreur = lecture.illisible.expect("illisible");
        assert_eq!(
            erreur.raw_os_error(),
            Some(32),
            "violation de partage : {erreur}"
        );
        drop(verrou);
        assert_eq!(fichiers(dossier.path()), ["etat.json"]);
        assert_eq!(fs::read_to_string(&chemin).unwrap(), "[1, 2]");
    }

    /// Lit `etat.json` dans un dossier d'essai, par un lecteur qui échoue toujours avec le
    /// code Windows `code` ; rend la lecture et les attentes faites. Le disque n'est pas lu.
    #[cfg(windows)]
    fn lire_en_echec(code: i32) -> (Lecture<Nombres>, Vec<Duration>) {
        let dossier = tempfile::tempdir().unwrap();
        let mut attentes = Vec::new();
        let lecture = lire_avec(
            &dossier.path().join("etat.json"),
            |_| Err(io::Error::from_raw_os_error(code)),
            |attente| attentes.push(attente),
            |texte| serde_json::from_str::<Nombres>(texte).ok(),
        );
        assert_eq!(
            fichiers(dossier.path()),
            Vec::<String>::new(),
            "rien de copié"
        );
        (lecture, attentes)
    }

    #[cfg(windows)]
    #[test]
    fn seul_un_fichier_dit_absent_donne_le_defaut_sans_erreur() {
        // ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND : absent, rien à garder ni à attendre.
        for absent in [2, 3] {
            let (lecture, attentes) = lire_en_echec(absent);
            assert_eq!(lecture.valeurs, Nombres::new());
            assert!(lecture.illisible.is_none(), "code {absent}");
            assert!(attentes.is_empty(), "code {absent}");
        }
        // ERROR_BAD_NETPATH, ERROR_BAD_NET_NAME, ERROR_INVALID_DRIVE : std les range sous
        // `NotFound`, mais le fichier existe peut-être derrière : illisible, après les nouvelles
        // tentatives, pour que l'appelant ne le réécrive pas.
        for douteux in [53, 67, 15] {
            assert_eq!(
                io::Error::from_raw_os_error(douteux).kind(),
                io::ErrorKind::NotFound
            );
            let (lecture, attentes) = lire_en_echec(douteux);
            assert_eq!(lecture.valeurs, Nombres::new());
            let erreur = lecture.illisible.expect("illisible");
            assert_eq!(erreur.raw_os_error(), Some(douteux));
            assert_eq!(attentes, NOUVELLES_TENTATIVES, "code {douteux}");
        }
    }

    #[test]
    fn ecriture_cree_le_dossier_parent() {
        let dossier = tempfile::tempdir().unwrap();
        let chemin = dossier.path().join("Recif").join("etat.json");
        ecrire_atomique(&chemin, b"x").unwrap();
        assert_eq!(fs::read(&chemin).unwrap(), b"x");
    }

    #[test]
    fn echec_d_ecriture_ne_laisse_pas_de_tmp() {
        let dossier = tempfile::tempdir().unwrap();
        // La cible est un dossier : le renommage échoue, le .tmp doit disparaître.
        let chemin = dossier.path().join("cible");
        fs::create_dir(&chemin).unwrap();
        assert!(ecrire_atomique(&chemin, b"x").is_err());
        assert_eq!(fichiers(dossier.path()), ["cible"]);
    }

    #[test]
    fn effacer_les_copies_ne_prend_que_les_siennes() {
        let dossier = tempfile::tempdir().unwrap();
        let chemin = dossier.path().join("recents.json");
        let gardes = [
            "recents-essai.json.bak",
            "recents.json",
            "recents.json.bak.txt",
            "recents.json.copie.bak",
            "x.recents.json.bak",
        ];
        let copies = [
            "recents.json.bak",
            "recents.json.12.bak",
            "recents.json.4321.tmp",
        ];
        for nom in gardes.iter().chain(&copies) {
            fs::write(dossier.path().join(nom), "x").unwrap();
        }
        effacer_les_copies(&chemin).unwrap();
        assert_eq!(fichiers(dossier.path()), gardes);
        // Rien à effacer, ni même de dossier : rien à dire.
        effacer_les_copies(&dossier.path().join("absent").join("recents.json")).unwrap();
    }

    #[test]
    fn json_absent_abime_puis_aller_retour() {
        let dossier = tempfile::tempdir().unwrap();
        let chemin = dossier.path().join("etat.json");
        let vide: Lecture<Vec<u32>> = lire_json(&chemin);
        assert!(vide.valeurs.is_empty());
        assert!(vide.illisible.is_none());
        assert!(!dossier.path().join("etat.json.bak").exists());
        fs::write(&chemin, "[1, 2,").unwrap();
        let abime: Lecture<Vec<u32>> = lire_json(&chemin);
        assert!(abime.valeurs.is_empty());
        assert!(abime.illisible.is_none());
        let copie = dossier.path().join("etat.json.bak");
        assert_eq!(fs::read_to_string(copie).unwrap(), "[1, 2,");
        ecrire_json(&chemin, &vec![3u32, 4]).unwrap();
        assert_eq!(lire_json::<Vec<u32>>(&chemin).valeurs, [3, 4]);
    }
}
