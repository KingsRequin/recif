//! L'extraction : ce qui arrive, sous quel nom, et ce qui l'arrête.

use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::time::{Duration, SystemTime};

use ::zip::unstable::write::FileOptionsExt;
use ::zip::write::SimpleFileOptions;
use recif_core::extraction::{Borne, Bornes, Mot, Taux};

use sevenz_rust2::EncoderMethod;

use super::fabriques::entree_tar;
use super::*;

/// Des bornes d'essai : une bombe qui passerait n'écrit pas plus.
pub const BORNES: Bornes = Bornes {
    place: 1 << 20,
    entrees: 3000,
    taux: Some(Taux {
        a_partir_de: 1 << 20,
        fois: 1000,
    }),
    memoire_kio: 160 << 10,
    noms: 1 << 20,
};

/// Un dossier avec un voisin à ne pas toucher, l'archive, et le provisoire où extraire.
pub struct Banc {
    pub dossier: tempfile::TempDir,
    pub archive: PathBuf,
    pub provisoire: PathBuf,
}

impl Banc {
    pub fn new(nom: &str, octets: &[u8]) -> Self {
        let dossier = tempfile::tempdir().unwrap();
        let archive = dossier.path().join(nom);
        fs::write(&archive, octets).unwrap();
        fs::write(dossier.path().join("voisin.txt"), "intact").unwrap();
        let provisoire = dossier.path().join("provisoire");
        fs::create_dir(&provisoire).unwrap();
        Self {
            dossier,
            archive,
            provisoire,
        }
    }

    pub fn extraire(&self, bornes: &Bornes, secret: &str) -> Result<Extrait, EchecDExtraction> {
        self.extraire_en_voyant(bornes, secret, &mut |_| {})
    }

    /// De même ; `avancee` reçoit ce qui se fait.
    pub fn extraire_en_voyant(
        &self,
        bornes: &Bornes,
        secret: &str,
        avancee: &mut dyn FnMut(Avance),
    ) -> Result<Extrait, EchecDExtraction> {
        extraire(
            &self.archive,
            &self.provisoire,
            bornes,
            &Secret::new(secret.to_owned()),
            &jeton(),
            avancee,
        )
    }

    /// Ce qui est dans le provisoire : les chemins, « / » à la fin d'un dossier, et le contenu.
    pub fn contenu(&self) -> Vec<(String, Vec<u8>)> {
        let mut vus = Vec::new();
        parcourir(&self.provisoire, "", &mut vus);
        vus.sort();
        vus
    }

    pub fn noms(&self) -> Vec<String> {
        self.contenu().into_iter().map(|(nom, _)| nom).collect()
    }

    /// Rien d'autre que le provisoire n'a changé.
    #[track_caller]
    pub fn verifier_les_alentours(&self) {
        let mut noms: Vec<_> = fs::read_dir(self.dossier.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        noms.sort();
        let archive = self.archive.file_name().unwrap();
        let mut attendus = [archive, "provisoire".as_ref(), "voisin.txt".as_ref()];
        attendus.sort();
        assert_eq!(noms, attendus);
        let voisin = fs::read(self.dossier.path().join("voisin.txt")).unwrap();
        assert_eq!(voisin, b"intact");
    }
}

fn parcourir(dossier: &Path, devant: &str, vus: &mut Vec<(String, Vec<u8>)>) {
    for entree in fs::read_dir(dossier).unwrap() {
        let entree = entree.unwrap();
        let nom = format!("{devant}{}", entree.file_name().to_str().unwrap());
        if entree.file_type().unwrap().is_dir() {
            vus.push((format!("{nom}/"), Vec::new()));
            parcourir(&entree.path(), &format!("{nom}/"), vus);
        } else {
            vus.push((nom, fs::read(entree.path()).unwrap()));
        }
    }
}

/// Les mêmes éléments dans chaque format qui s'écrit ici.
pub fn partout(elements: &[(&str, &[u8])]) -> Vec<(&'static str, Vec<u8>)> {
    let brut = fabriques::tar_plein(elements);
    vec![
        ("a.zip", fabriques::zip_plein(elements)),
        ("a.7z", fabriques::sept_z_plein(elements)),
        ("a.tar.gz", gz(&brut)),
        ("a.tar.xz", xz(&brut)),
        ("a.tar.zst", zst(&brut)),
        ("a.tar", brut),
    ]
}

#[test]
fn chaque_format_s_extrait() {
    let gros = vec![b'x'; 300_000];
    let elements: [(&str, &[u8]); 5] = [
        ("Photos/", b""),
        ("Photos/été.jpg", &gros),
        ("vide.txt", b""),
        ("a/b/implicite.txt", b"bonjour"),
        ("creux/", b""),
    ];
    for (nom, octets) in partout(&elements) {
        let banc = Banc::new(nom, &octets);
        let mut derniere = Avance::default();
        let extrait = extraire(
            &banc.archive,
            &banc.provisoire,
            &BORNES,
            &Secret::default(),
            &jeton(),
            &mut |avance| derniere = avance,
        );
        let extrait = extrait.unwrap_or_else(|e| panic!("{nom} : {e:?}"));
        let attendus = [
            ("Photos/", &b""[..]),
            ("Photos/été.jpg", &gros),
            ("a/", b""),
            ("a/b/", b""),
            ("a/b/implicite.txt", b"bonjour"),
            ("creux/", b""),
            ("vide.txt", b""),
        ];
        let attendus = attendus.map(|(nom, contenu)| (nom.to_owned(), contenu.to_vec()));
        assert_eq!(banc.contenu(), attendus, "{nom}");
        let mut racines = extrait.racines.clone();
        racines.sort();
        assert_eq!(racines, ["Photos", "a", "creux", "vide.txt"], "{nom}");
        assert_eq!((extrait.fichiers, extrait.octets), (3, 300_007), "{nom}");
        assert_eq!((extrait.liens_sautes, extrait.noms_corriges), (0, 0));
        assert_eq!((derniere.fichiers, derniere.octets), (3, 300_007), "{nom}");
        let annonces = (!nom.contains("tar")).then_some(300_007);
        assert_eq!(derniere.annonces, annonces, "{nom}");
        banc.verifier_les_alentours();
    }
}

/// Même nom, à la casse près, à une correction près, un fichier et un dossier : chacun garde son contenu.
#[test]
fn deux_noms_qui_n_en_font_qu_un_ne_s_ecrasent_pas() {
    let elements: [(&str, &[u8]); 9] = [
        ("a.txt", b"1"),
        ("a.txt", b"2"),
        ("A.TXT", b"3"),
        ("b?", b"4"),
        ("b*", b"5"),
        ("b_", b"6"),
        ("c", b"7"),
        ("c/d", b"8"),
        ("C/d", b"9"),
    ];
    for (nom, octets) in partout(&elements) {
        let banc = Banc::new(nom, &octets);
        let extrait = banc.extraire(&BORNES, "").unwrap();
        let attendus = [
            ("A (3).TXT", "3"),
            ("a (2).txt", "2"),
            ("a.txt", "1"),
            ("b_", "4"),
            ("b_ (2)", "5"),
            ("b_ (3)", "6"),
            ("c", "7"),
            ("c (2)/", ""),
            ("c (2)/d", "8"),
            ("c (2)/d (2)", "9"),
        ];
        let attendus = attendus.map(|(nom, contenu)| (nom.to_owned(), contenu.into()));
        assert_eq!(banc.contenu(), attendus, "{nom}");
        // Deux « a.txt », trois « b_ », le dossier « c » et le second « d ».
        assert_eq!(extrait.noms_corriges, 7, "{nom}");
    }
}

/// Deux dossiers qui ne diffèrent que par la casse ou une correction se réunissent.
#[test]
fn deux_dossiers_du_meme_nom_se_reunissent() {
    let elements: [(&str, &[u8]); 4] = [
        ("Photos/a", b"1"),
        ("photos/b", b"2"),
        ("d./x", b"3"),
        ("d_/x", b"4"),
    ];
    for (nom, octets) in partout(&elements) {
        let banc = Banc::new(nom, &octets);
        let extrait = banc.extraire(&BORNES, "").unwrap();
        let attendus = ["Photos/", "Photos/a", "Photos/b", "d_/", "d_/x", "d_/x (2)"];
        assert_eq!(banc.noms(), attendus, "{nom}");
        assert_eq!(extrait.racines, ["Photos", "d_"], "{nom}");
    }
}

/// Un nom de plus de 260 signes avec son dossier.
#[test]
fn un_chemin_long_s_ecrit() {
    let long = format!("{0}/{0}/{0}.txt", "d".repeat(200));
    let banc = Banc::new("a.zip", &fabriques::zip_plein(&[(&long, b"x")]));
    banc.extraire(&BORNES, "").unwrap();
    let ecrit = banc.provisoire.join(&long);
    assert_eq!(fs::read(ecrit).unwrap(), b"x");
}

fn secondes(n: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(n)
}

#[test]
fn la_date_de_modification_se_reprend() {
    const DATE: u64 = 1_500_000_000;
    let modifie = |banc: &Banc| {
        banc.extraire(&BORNES, "").unwrap();
        let lues = fs::metadata(banc.provisoire.join("a.txt")).unwrap();
        // Les attributs ne se reprennent pas.
        assert!(!lues.permissions().readonly());
        lues.modified().unwrap()
    };

    let mut entete = ::tar::Header::new_gnu();
    entete.set_size(1);
    entete.set_mode(0o444);
    entete.set_mtime(DATE);
    let mut archive = ::tar::Builder::new(Vec::new());
    archive
        .append_data(&mut entete, "a.txt", &b"x"[..])
        .unwrap();
    let banc = Banc::new("a.tar", &archive.into_inner().unwrap());
    assert_eq!(modifie(&banc), secondes(DATE), "tar");

    // PAX l'emporte sur l'en-tête, fraction laissée.
    let octets = [
        fabriques::pax(&[("mtime", "1400000000.75")]),
        entree_tar(b"a.txt", b'0', b"x"),
        vec![0; 1024],
    ]
    .concat();
    let banc = Banc::new("a.tar", &octets);
    assert_eq!(modifie(&banc), secondes(1_400_000_000), "pax");

    let mut entree = sevenz_rust2::ArchiveEntry::new_file("a.txt");
    entree.has_last_modified_date = true;
    entree.last_modified_date = secondes(DATE).try_into().unwrap();
    let mut archive = sevenz_rust2::ArchiveWriter::new(std::io::Cursor::new(Vec::new())).unwrap();
    archive.push_archive_entry(entree, Some(&b"x"[..])).unwrap();
    let banc = Banc::new("a.7z", &archive.finish().unwrap().into_inner());
    assert_eq!(modifie(&banc), secondes(DATE), "7z");

    // Le zip : l'heure universelle quand il l'a, sinon l'heure du PC, à deux secondes près.
    let options = SimpleFileOptions::default();
    let locale = ::zip::DateTime::from_date_and_time(2020, 7, 14, 12, 30, 10).unwrap();
    let banc = Banc::new(
        "a.zip",
        &fabriques::zip_options(&[("a.txt", b"x")], options.last_modified_time(locale)),
    );
    let lue = modifie(&banc);
    assert_eq!(
        crate::archives::dates::du_dos(locale.datepart(), locale.timepart()),
        Some(lue)
    );
    // Le 14 juillet 2020 à midi et demi, quelque part sur Terre.
    let universelle = secondes(1_594_729_810);
    let ecart = lue
        .duration_since(universelle)
        .unwrap_or_else(|e| e.duration());
    assert!(ecart <= Duration::from_secs(14 * 3600), "{ecart:?}");
    assert_eq!(ecart.as_secs() % 900, 0);
}

/// Un jeton périmé en route arrête vite, et laisse peu.
#[test]
fn arreter_arrete_a_mi_chemin() {
    let gros = vec![b'x'; 900_000];
    for (nom, octets) in partout(&[("a", &gros), ("b", &gros)]) {
        let banc = Banc::new(nom, &octets);
        let courante = Arc::new(AtomicU64::new(1));
        let jeton = Jeton::new(courante.clone(), 1);
        let bornes = Bornes {
            place: 4 << 20,
            ..BORNES
        };
        let mut vus = 0;
        let arrete = extraire(
            &banc.archive,
            &banc.provisoire,
            &bornes,
            &Secret::default(),
            &jeton,
            &mut |avance| {
                vus = avance.octets;
                if vus > 0 {
                    courante.store(2, std::sync::atomic::Ordering::Release);
                }
            },
        );
        assert_eq!(arrete, Err(EchecDExtraction::Arrete), "{nom}");
        assert!(vus > 0 && vus < 900_000, "{nom} : {vus}");
    }
}

#[test]
fn un_mot_de_passe_se_demande_et_se_verifie() {
    let elements: [(&str, &[u8]); 2] = [("a.txt", b"secret bien garde"), ("b/", b"")];
    let options = SimpleFileOptions::default();
    let aes = options.with_aes_encryption(::zip::AesMode::Aes256, "motdepasse");
    let vieux = options.with_deprecated_encryption(b"motdepasse").unwrap();
    for (genre, nom, octets) in [
        ("aes", "a.zip", fabriques::zip_options(&elements, aes)),
        (
            "zipcrypto",
            "a.zip",
            fabriques::zip_options(&elements, vieux),
        ),
        (
            "7z",
            "a.7z",
            fabriques::sept_z_protege(&elements, "motdepasse", false),
        ),
        (
            "7z, noms compris",
            "a.7z",
            fabriques::sept_z_protege(&elements, "motdepasse", true),
        ),
        (
            "rar",
            "a.rar",
            fs::read(donnees("comment-hpw-password.rar")).unwrap(),
        ),
    ] {
        let secret = if genre == "rar" {
            "password"
        } else {
            "motdepasse"
        };
        let essayer = |secret: &str| {
            let banc = Banc::new(nom, &octets);
            let extrait = banc.extraire(&BORNES, secret);
            banc.verifier_les_alentours();
            (extrait.map(|e| e.fichiers), banc.contenu())
        };
        let (sans, contenu) = essayer("");
        assert_eq!(
            sans,
            Err(EchecDExtraction::MotDePasse(Mot::Absent)),
            "{genre}"
        );
        assert_eq!(contenu, [], "{genre}");
        // Le zip en AES et le RAR 5 vérifient le mot de passe ; les autres le confondent avec une archive abîmée.
        let refus = match genre {
            "aes" | "rar" => Mot::Faux,
            _ => Mot::Douteux,
        };
        // Plusieurs : un zip à l'ancienne laisse passer un mot de passe faux sur 256.
        for faux in ["faux", "Motdepasse", "x", "motdepasse "] {
            let (lue, _) = essayer(faux);
            assert_eq!(
                lue,
                Err(EchecDExtraction::MotDePasse(refus)),
                "{genre}, {faux}"
            );
        }
        let (bon, contenu) = essayer(secret);
        assert_eq!(bon, Ok(1), "{genre}");
        if genre != "rar" {
            assert_eq!(
                contenu[0],
                ("a.txt".to_owned(), b"secret bien garde".to_vec())
            );
        }
    }
}

/// Un mot de passe donné à une archive qui n'en veut pas ne gêne pas ; il ne se montre jamais.
#[test]
fn un_mot_de_passe_de_trop_ne_gene_pas() {
    for (nom, octets) in partout(&[("a", b"x")]) {
        let banc = Banc::new(nom, &octets);
        assert!(banc.extraire(&BORNES, "inutile").is_ok(), "{nom}");
        // Abîmée, elle n'accuse pas le mot de passe.
        let banc = Banc::new(nom, &octets[..octets.len() / 2 - 10]);
        assert_eq!(
            banc.extraire(&BORNES, "inutile"),
            Err(EchecDExtraction::Abime),
            "{nom}"
        );
    }
    let secret = Secret::new("motdepasse".to_owned());
    assert!(!format!("{secret:?}").contains("motdepasse"));
}

/// Une méthode inconnue se nomme, avant d'avoir rien écrit.
#[test]
fn une_methode_inconnue_se_nomme() {
    for (methode, nom_attendu) in [(12, "BZip2"), (14, "LZMA"), (77, "méthode 77")] {
        let mut octets = fabriques::zip_plein(&[("a", b"x"), ("b", b"y")]);
        fabriques::changer_la_methode(&mut octets, 1, methode);
        let banc = Banc::new("a.zip", &octets);
        let echec = banc.extraire(&BORNES, "").unwrap_err();
        assert_eq!(echec, EchecDExtraction::Methode(nom_attendu.to_owned()));
        assert!(echec.to_string().contains(nom_attendu));
        assert!(banc.noms().is_empty());
    }
}

/// Sans longue répétition, un flux Deflate en est aussi un de Deflate64.
#[test]
fn le_deflate64_d_un_zip_s_extrait() {
    let mut octets = fabriques::zip_plein(&[("a", b"bonjour")]);
    fabriques::changer_la_methode(&mut octets, 0, 9);
    let banc = Banc::new("a.zip", &octets);
    assert_eq!(banc.extraire(&BORNES, "").map(|e| e.octets), Ok(7));
    assert_eq!(banc.contenu(), [("a".to_owned(), b"bonjour".to_vec())]);
}

#[test]
fn le_deflate_d_un_7z_s_extrait_et_le_bzip2_se_nomme() {
    let octets = fabriques::sept_z_par(&[EncoderMethod::DEFLATE.into()], &[("a", b"bonjour")]);
    let banc = Banc::new("a.7z", &octets);
    assert_eq!(banc.extraire(&BORNES, "").map(|e| e.octets), Ok(7));
    assert_eq!(banc.contenu(), [("a".to_owned(), b"bonjour".to_vec())]);

    for (methode, nom) in [([4, 2, 2], "BZIP2"), ([3, 4, 1], "PPMD")] {
        let banc = Banc::new("a.7z", &fabriques::changer_le_deflate(&octets, methode));
        let echec = banc.extraire(&BORNES, "");
        assert_eq!(echec, Err(EchecDExtraction::Methode(nom.to_owned())));
    }
}

/// Un vieux zip a chiffré avec les octets de la console, pas avec de l'UTF-8.
#[test]
fn un_mot_de_passe_accentue_s_essaie_aussi_en_oem() {
    let secret = "clé";
    let options = SimpleFileOptions::default();
    let mut essaye = 0;
    for octets_du_secret in [
        Some(secret.as_bytes().to_vec()),
        super::super::noms::en_oem(secret),
    ] {
        let Some(octets_du_secret) = octets_du_secret else {
            continue;
        };
        // Les options d'écriture veulent un secret qui dure.
        let octets_du_secret: &'static [u8] = octets_du_secret.leak();
        essaye += 1;
        let aes = options.with_aes_encryption_bytes(::zip::AesMode::Aes256, octets_du_secret);
        let vieux = options
            .with_deprecated_encryption(octets_du_secret)
            .unwrap();
        for (options, refus) in [(aes, Mot::Faux), (vieux, Mot::Douteux)] {
            let elements: [(&str, &[u8]); 3] = [("a", b"bonjour"), ("b", b"x"), ("c", b"y")];
            let banc = Banc::new("a.zip", &fabriques::zip_options(&elements, options));
            assert_eq!(banc.extraire(&BORNES, secret).map(|e| e.fichiers), Ok(3));
            let banc = Banc::new("a.zip", &fabriques::zip_options(&elements, options));
            let faux = Err(EchecDExtraction::MotDePasse(refus));
            assert_eq!(banc.extraire(&BORNES, "clè"), faux);
        }
    }
    assert_eq!(essaye, 2, "la page de la console n'a pas de « é »");
}

#[test]
fn un_tar_sans_marque_de_fin_le_dit() {
    let entier = fabriques::tar_plein(&[("a", b"x"), ("b", b"y")]);
    // La marque, puis en plus le second fichier.
    for (fin, incertaine) in [(entier.len(), false), (2048, true), (1024, true)] {
        let coupe = &entier[..fin];
        for (nom, octets) in [("a.tar", coupe.to_vec()), ("a.tar.gz", gz(coupe))] {
            let extrait = Banc::new(nom, &octets).extraire(&BORNES, "").unwrap();
            assert_eq!(extrait.fin_incertaine, incertaine, "{nom}, {fin}");
        }
    }
}

/// Des zéros de remplissage après le dernier membre : ceux d'une bande, d'une copie par blocs.
#[test]
fn un_tar_gz_suivi_de_zeros_s_extrait() {
    let brut = fabriques::tar_plein(&[("a", b"bonjour")]);
    let (debut, fin) = brut.split_at(700);
    let deux_membres = [gz(debut), gz(fin)].concat();
    for octets in [gz(&brut), deux_membres] {
        let rempli = [octets, vec![0; 100_000]].concat();
        let banc = Banc::new("a.tar.gz", &rempli);
        let extrait = banc.extraire(&BORNES, "").unwrap();
        assert_eq!((extrait.octets, extrait.fin_incertaine), (7, false));
        assert_eq!(listee("a.tar.gz", &rempli).unwrap().total, Some(1));
        // Autre chose que des zéros : ce qui précède est entier et vérifié, mais la suite n'est peut-être pas là.
        let sale = [rempli, b"x".to_vec()].concat();
        let banc = Banc::new("a.tar.gz", &sale);
        let extrait = banc.extraire(&BORNES, "").unwrap();
        assert_eq!((extrait.octets, extrait.fin_incertaine), (7, true));
    }
    // Du bruit qui commence comme un membre, après des zéros ou non, jusqu'au bout ou non.
    let entier = gz(&brut);
    for bruit in [&b"\x1f"[..], b"\x1fbruit", b"\0\0\x1f\0\0\0\0\0\0\0\0\0\0"] {
        let banc = Banc::new("a.tar.gz", &[&entier, bruit].concat());
        let extrait = banc.extraire(&BORNES, "").unwrap();
        assert_eq!((extrait.octets, extrait.fin_incertaine), (7, true));
    }
    // Coupé dans la somme qui le finit : tout y est, sans qu'on puisse le vérifier.
    let banc = Banc::new("a.tar.gz", &entier[..entier.len() - 3]);
    let extrait = banc.extraire(&BORNES, "").unwrap();
    assert_eq!((extrait.octets, extrait.fin_incertaine), (7, true));
}

/// La somme d'un flux compressé se vérifie, aussi loin que soit son bout.
#[test]
fn la_somme_se_verifie_apres_un_long_remplissage() {
    let brut = fabriques::tar_plein(&[("a", b"bonjour")]);
    let mut octets = gz(&[brut, vec![0; 3 << 20]].concat());
    let bornes = Bornes {
        taux: None,
        ..BORNES
    };
    let banc = Banc::new("a.tar.gz", &octets);
    assert_eq!(banc.extraire(&bornes, "").map(|e| e.octets), Ok(7));
    let somme = octets.len() - 8;
    octets[somme] ^= 1;
    let banc = Banc::new("a.tar.gz", &octets);
    assert_eq!(banc.extraire(&bornes, ""), Err(EchecDExtraction::Abime));
}

/// Une « anti-entrée » demande d'effacer un fichier : elle ne crée ni n'efface rien.
#[test]
fn une_anti_entree_de_7z_se_saute() {
    let mut anti = sevenz_rust2::ArchiveEntry::new_file("a.txt");
    anti.is_anti_item = true;
    let mut archive = sevenz_rust2::ArchiveWriter::new(std::io::Cursor::new(Vec::new())).unwrap();
    let entree = sevenz_rust2::ArchiveEntry::new_file("a.txt");
    archive.push_archive_entry(entree, Some(&b"x"[..])).unwrap();
    archive.push_archive_entry::<&[u8]>(anti, None).unwrap();
    let banc = Banc::new("a.7z", &archive.finish().unwrap().into_inner());
    assert_eq!(banc.extraire(&BORNES, "").unwrap().fichiers, 1);
    assert_eq!(banc.contenu(), [("a.txt".to_owned(), b"x".to_vec())]);
}

/// R1711 : la marque « vient d'Internet » suit chaque fichier.
#[test]
fn la_marque_d_internet_se_recopie() {
    let marque = b"[ZoneTransfer]\r\nZoneId=3\r\n";
    let flux = |chemin: &Path| PathBuf::from(format!("{}:Zone.Identifier", chemin.display()));
    let banc = Banc::new("a.zip", &fabriques::zip_plein(&[("d/a.txt", b"x")]));
    fs::write(flux(&banc.archive), marque).unwrap();
    banc.extraire(&BORNES, "").unwrap();
    let extrait = banc.provisoire.join("d/a.txt");
    assert_eq!(fs::read(flux(&extrait)).unwrap(), marque);
    assert_eq!(fs::read(&extrait).unwrap(), b"x");

    let banc = Banc::new("a.zip", &fabriques::zip_plein(&[("a.txt", b"x")]));
    banc.extraire(&BORNES, "").unwrap();
    assert!(!flux(&banc.provisoire.join("a.txt")).exists());

    // Elle occupe le disque comme le reste.
    let banc = Banc::new("a.zip", &fabriques::zip_plein(&[("a.txt", b"x")]));
    fs::write(flux(&banc.archive), marque).unwrap();
    let place = marque.len() as u64;
    let bornes = Bornes { place, ..BORNES };
    assert_eq!(banc.extraire(&bornes, ""), Err(Borne::Place.into()));

    // Illisible, elle ne passe pas pour absente.
    let banc = Banc::new("a.zip", &fabriques::zip_plein(&[("a.txt", b"x")]));
    let _tenue = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .share_mode(0)
        .open(flux(&banc.archive))
        .unwrap();
    let echec = banc.extraire(&BORNES, "");
    assert!(
        matches!(echec, Err(EchecDExtraction::Disque(_))),
        "{echec:?}"
    );
}

#[test]
fn une_archive_absente_ou_inconnue_se_dit() {
    let banc = Banc::new("a.zip", &fabriques::zip_plein(&[]));
    assert_eq!(banc.extraire(&BORNES, ""), Ok(Extrait::default()));
    fs::remove_file(&banc.archive).unwrap();
    assert!(veut_un_enfant(&banc.archive, &jeton()).is_err());
    let absente = EchecDExtraction::Disque(std::io::ErrorKind::NotFound);
    assert_eq!(banc.extraire(&BORNES, ""), Err(absente));
    let banc = Banc::new("a.iso", b"x");
    assert!(matches!(
        banc.extraire(&BORNES, ""),
        Err(EchecDExtraction::Methode(_))
    ));
    // Un disque plein, et non « abîmée ».
    let plein = std::io::Error::from_raw_os_error(112);
    assert_eq!(
        EchecDExtraction::en_ecrivant(&plein),
        EchecDExtraction::Plein
    );
    assert_eq!(
        EchecDExtraction::TropGros(Borne::Place).to_string(),
        EchecDExtraction::Plein.to_string()
    );
}
