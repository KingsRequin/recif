//! L'extraction d'un RAR. Rien ici ne sait en écrire un : ce sont ceux de `tests/donnees`, le nom ou les attributs de l'un
//! d'eux changés sur place.

use recif_core::chemin::chemin_exact;
use recif_core::extraction::{Borne, Bornes};

use super::extraction::{BORNES, Banc};
use super::*;

/// `version.rar`, son en-tête de fichier changé par `changer`, et sa somme refaite.
fn version(changer: impl FnOnce(&mut [u8])) -> Vec<u8> {
    let mut octets = fs::read(donnees("version.rar")).unwrap();
    // L'en-tête du fichier : 39 octets à partir du vingtième, dont deux de somme.
    let entete = &mut octets[20..59];
    changer(entete);
    let mut somme = flate2::Crc::new();
    somme.update(&entete[2..]);
    let somme = somme.sum() as u16;
    entete[..2].copy_from_slice(&somme.to_le_bytes());
    octets
}

fn nommee(nom: &[u8; 7]) -> Vec<u8> {
    version(|entete| entete[32..].copy_from_slice(nom))
}

#[test]
fn un_rar_s_extrait() {
    let banc = Banc::new("a.rar", &version(|_| {}));
    let extrait = banc.extraire(&BORNES, "").unwrap();
    assert_eq!(
        banc.contenu(),
        [("VERSION".to_owned(), b"unrar-0.4.0".to_vec())]
    );
    assert_eq!((extrait.fichiers, extrait.octets), (1, 11));
    assert_eq!(extrait.racines, ["VERSION"]);
    // Avril 2018, dans l'heure du PC.
    let date = fs::metadata(banc.provisoire.join("VERSION"))
        .unwrap()
        .modified()
        .unwrap();
    let date = date
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    assert!((1_300_000_000..1_800_000_000).contains(&date), "{date}");
    // L'archive se libère dès la fin.
    fs::remove_file(&banc.archive).unwrap();
    assert_eq!(veut_un_enfant(&donnees("version.rar"), &jeton()), Ok(true));
}

#[test]
fn un_rar_hostile_ne_sort_pas() {
    for nom in [br"..\..\x", br"..\abcd", br"\abcdef", br"a\..\.."] {
        let banc = Banc::new("a.rar", &nommee(nom));
        let echec = banc.extraire(&BORNES, "");
        assert_eq!(
            echec,
            Err(EchecDExtraction::Hostile),
            "{:?}",
            nom.escape_ascii().to_string()
        );
        banc.verifier_les_alentours();
    }
    for (nom, attendu) in [(b"nul.txt", "_nul.txt"), (b"abcdef.", "abcdef_")] {
        let banc = Banc::new("a.rar", &nommee(nom));
        assert_eq!(banc.extraire(&BORNES, "").unwrap().noms_corriges, 1);
        assert_eq!(banc.noms(), [attendu]);
    }
    // UnRAR change lui-même les « : » en « _ » : ni disque, ni flux n'arrive jusqu'ici, et le nom ne compte pas comme corrigé.
    for (nom, attendu) in [
        (br"C:\abcd", &["C_/", "C_/abcd"][..]),
        (b"abc.t:x", &["abc.t_x"]),
    ] {
        let banc = Banc::new("a.rar", &nommee(nom));
        assert_eq!(banc.extraire(&BORNES, "").unwrap().noms_corriges, 0);
        assert_eq!(banc.noms(), attendu);
        banc.verifier_les_alentours();
    }
    // Un lien d'Unix : son mode est 0xA1FF.
    let lien = version(|entete| entete[28..32].copy_from_slice(&0xA1FF_u32.to_le_bytes()));
    let banc = Banc::new("a.rar", &lien);
    assert_eq!(banc.extraire(&BORNES, "").unwrap().liens_sautes, 1);
    assert!(banc.noms().is_empty());
}

#[test]
fn un_volume_manquant_s_arrete() {
    let banc = Banc::new(
        "archive.part1.rar",
        &fs::read(donnees("archive.part1.rar")).unwrap(),
    );
    assert_eq!(
        banc.extraire(&BORNES, ""),
        Err(EchecDExtraction::VolumeManquant)
    );
    banc.verifier_les_alentours();
}

/// Par un chemin pris à la lettre, UnRAR lit l'archive et trouve encore le volume suivant, ici illisible.
#[test]
fn un_chemin_exact_mene_au_volume_suivant() {
    let mut banc = Banc::new("a.rar", &version(|_| {}));
    banc.archive = chemin_exact(&banc.archive);
    assert_eq!(banc.extraire(&BORNES, "").unwrap().fichiers, 1);

    let premier = fs::read(donnees("archive.part1.rar")).unwrap();
    let mut banc = Banc::new("archive.part1.rar", &premier);
    fs::write(banc.archive.with_file_name("archive.part2.rar"), "abîmé").unwrap();
    banc.archive = chemin_exact(&banc.archive);
    let echec = banc.extraire(&BORNES, "").unwrap_err();
    assert_ne!(echec, EchecDExtraction::VolumeManquant);
}

/// Une compression de RAR à venir n'est pas une archive abîmée.
#[test]
fn un_rar_d_une_version_a_venir_se_nomme() {
    let octets = version(|entete| entete[24] = 99);
    let echec = Banc::new("a.rar", &octets).extraire(&BORNES, "");
    assert!(
        matches!(echec, Err(EchecDExtraction::Methode(_))),
        "{echec:?}"
    );
}

#[test]
fn un_rar_a_ses_bornes() {
    let cas = [
        (
            Borne::Place,
            Bornes {
                place: 10,
                ..BORNES
            },
        ),
        (
            Borne::Memoire,
            Bornes {
                memoire_kio: 1,
                ..BORNES
            },
        ),
        (
            Borne::Entrees,
            Bornes {
                entrees: 0,
                ..BORNES
            },
        ),
    ];
    for (borne, bornes) in cas {
        let banc = Banc::new("a.rar", &version(|_| {}));
        assert_eq!(banc.extraire(&bornes, ""), Err(borne.into()));
        assert!(banc.contenu().iter().all(|(_, o)| o.is_empty()));
    }
    // Un octet de trop ou de moins que l'annonce.
    for annonce in [10_u32, 12] {
        let banc = Banc::new(
            "a.rar",
            &version(|e| e[11..15].copy_from_slice(&annonce.to_le_bytes())),
        );
        assert_eq!(
            banc.extraire(&BORNES, ""),
            Err(EchecDExtraction::Abime),
            "{annonce}"
        );
    }
}

/// Un puits qui n'écrit rien.
#[derive(Default)]
struct Bouche {
    noms: Vec<String>,
    octets: usize,
    paniquer: bool,
}

impl Puits for Bouche {
    fn annoncer(&mut self, _octets: u64) {}

    fn entree(&mut self, entete: &Entete) -> Result<(), EchecDExtraction> {
        self.noms.push(entete.nom.clone());
        Ok(())
    }

    fn octets(&mut self, octets: &[u8]) -> Result<(), EchecDExtraction> {
        assert!(!self.paniquer, "panique d'essai");
        self.octets += octets.len();
        Ok(())
    }

    fn jeter(&mut self, _octets: u64) -> Result<(), EchecDExtraction> {
        Ok(())
    }

    fn fin_incertaine(&mut self) {}
}

/// UnRAR ne crée rien lui-même : ni dans le dossier courant, ni à côté de l'archive, même sous un nom qui remonte.
#[test]
fn un_rar_ne_fait_rien_ecrire_a_unrar() {
    let courant = || {
        let dossier = std::env::current_dir().unwrap();
        let parent = dossier.parent().unwrap().to_owned();
        let noms = |d: PathBuf| fs::read_dir(d).unwrap().map(|e| e.unwrap().file_name());
        noms(dossier).chain(noms(parent)).collect::<Vec<_>>()
    };
    let avant = courant();
    let multiple = fs::read(donnees("archive.part1.rar")).unwrap();
    for (octets, attendu, lus) in [
        (version(|_| {}), Ok(()), 1),
        (nommee(br"..\abcd"), Ok(()), 1),
        (nommee(br"C:\abcd"), Ok(()), 1),
        (multiple, Err(EchecDExtraction::VolumeManquant), 7),
    ] {
        let banc = Banc::new("a.rar", &octets);
        let mut bouche = Bouche::default();
        let lue = lire(
            &banc.archive,
            &Secret::default(),
            1 << 20,
            &jeton(),
            &mut bouche,
        );
        assert_eq!(lue, attendu);
        assert!(
            bouche.noms.len() >= lus && bouche.octets >= 11,
            "{:?}",
            bouche.noms
        );
        banc.verifier_les_alentours();
        assert!(banc.noms().is_empty());
    }
    assert_eq!(courant(), avant);
}

/// Une panique du puits remonte par Rust, pas à travers UnRAR, et l'archive se referme.
#[test]
fn une_panique_ne_traverse_pas_unrar() {
    let banc = Banc::new("a.rar", &version(|_| {}));
    let mut bouche = Bouche {
        paniquer: true,
        ..Bouche::default()
    };
    let lue = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        lire(
            &banc.archive,
            &Secret::default(),
            1 << 20,
            &jeton(),
            &mut bouche,
        )
    }));
    let panique = lue.unwrap_err();
    assert_eq!(panique.downcast_ref::<&str>(), Some(&"panique d'essai"));
    fs::remove_file(&banc.archive).unwrap();
}
