use super::*;

use std::path::{Component, Path};

use essais_par_regles::prelude::*;

fn juge(nom: &str) -> Result<String, Refus> {
    juger(nom, false).map(|chemin| chemin.to_str().unwrap().to_owned())
}

#[test]
fn un_chemin_ordinaire_reste_le_sien() {
    for (nom, attendu) in [
        ("a.txt", r"a.txt"),
        ("Photos/été 2026/a.jpg", r"Photos\été 2026\a.jpg"),
        (r"Photos\a.jpg", r"Photos\a.jpg"),
        ("./a//b/./c", r"a\b\c"),
        (".gitignore", ".gitignore"),
        (" a", " a"),
        ("..a/b..c", r"..a\b..c"),
    ] {
        assert_eq!(juge(nom), Ok(attendu.to_owned()), "{nom}");
    }
    assert_eq!(juger("./", true), Ok(PathBuf::new()));
}

#[test]
fn un_chemin_qui_nuit_refuse_l_archive() {
    use Refus::{Absolu, Sortant};
    for (nom, refus) in [
        ("..", Sortant),
        ("../a", Sortant),
        (r"a\..\..\b", Sortant),
        ("a/../b", Sortant),
        ("a/.. /b", Sortant),
        ("a/ ..", Sortant),
        ("/etc/passwd", Absolu),
        (r"\Windows", Absolu),
        (r"\\serveur\partage\a", Absolu),
        (r"\\?\C:\a", Absolu),
        (r"\\.\PhysicalDrive0", Absolu),
        (r"\??\C:\a", Absolu),
        ("C:/a", Absolu),
        ("c:a", Absolu),
        ("d:x/a", Absolu),
    ] {
        assert_eq!(juge(nom), Err(refus), "{nom}");
    }
}

#[test]
fn un_nom_que_windows_refuse_se_corrige() {
    for (nom, attendu) in [
        ("a?.txt", "a_.txt"),
        ("a\0b\n<>|*\"", "a_b______"),
        ("a.", "a_"),
        ("a. ", "a._"),
        ("...", ".._"),
        ("CON", "_CON"),
        // Celui d'un provisoire : Récif ne le montrerait pas.
        (
            "~recif-0123456789abcdef0123456789abcdef",
            "_~recif-0123456789abcdef0123456789abcdef",
        ),
        (
            "~RECIF-0123456789abcdef0123456789abcdef",
            "~RECIF-0123456789abcdef0123456789abcdef",
        ),
        ("nul.txt", "_nul.txt"),
        ("COM1 .log", "_COM1 .log"),
        ("con/aux.c", r"_con\_aux.c"),
        ("d./e /f", r"d_\e_\f"),
        ("", "_"),
        // Un « : » ne nomme jamais un flux caché : il se corrige comme un autre signe interdit.
        ("a.txt:x", "a.txt_x"),
        ("d/a.txt::$DATA", r"d\a.txt__$DATA"),
        ("dd:x/a", r"dd_x\a"),
        ("./C:/a", r"C_\a"),
        ("Réunion 10:30", "Réunion 10_30"),
    ] {
        assert_eq!(juge(nom), Ok(attendu.to_owned()), "{nom:?}");
    }
    // Trop long, il garde son extension.
    let long = juge(&format!("{}.txt", "é".repeat(400))).unwrap();
    assert_eq!(long.encode_utf16().count(), 255);
    assert!(long.ends_with("é.txt"));
    // Raccourci, il pourrait devenir réservé.
    let long = juge(&format!("CON{}x.txt", " ".repeat(400))).unwrap();
    assert_eq!(verifier_nom(&long), Ok(()));
}

#[test]
fn une_profondeur_de_trop_se_refuse() {
    let profond = |n: usize| vec!["d"; n].join("/");
    assert!(juge(&profond(PROFONDEUR_MAX)).is_ok());
    assert_eq!(juge(&profond(PROFONDEUR_MAX + 1)), Err(Refus::TropProfond));
}

#[test]
fn le_compte_s_arrete_avant_d_ecrire_de_trop() {
    let bornes = Bornes {
        place: 1000,
        entrees: 2,
        taux: Some(Taux {
            a_partir_de: 100,
            fois: 10,
        }),
        memoire_kio: 1,
        noms: 100,
    };
    // Une archive de 50 octets : 500 au plus.
    let mut compte = Compte::new(&bornes, 50);
    assert_eq!(compte.ecrire(500), Ok(()));
    assert_eq!(compte.ecrire(1), Err(Borne::Taux));
    // Une archive minuscule a droit à `a_partir_de`.
    let mut compte = Compte::new(&bornes, 1);
    assert_eq!(compte.ecrire(100), Ok(()));
    assert_eq!(compte.ecrire(1), Err(Borne::Taux));
    // Sans le taux, la place reste. Elle passe d'abord : elle n'a pas de recours.
    let mut compte = Compte::new(&bornes.sans_taux(), 1);
    assert_eq!(compte.ecrire(1000), Ok(()));
    assert_eq!(compte.ecrire(1), Err(Borne::Place));
    assert_eq!(compte.ecrire(u64::MAX), Err(Borne::Place));
    assert_eq!(Compte::new(&bornes, 1).ecrire(1001), Err(Borne::Place));

    // Ce qui se jette compte dans le taux, pas dans la place.
    let mut compte = Compte::new(&bornes, 1);
    assert_eq!(compte.jeter(60), Ok(()));
    assert_eq!(compte.ecrire(41), Err(Borne::Taux));
    assert_eq!(compte.ecrire(40), Ok(()));
    assert_eq!(compte.jeter(1), Err(Borne::Taux));
    let mut compte = Compte::new(&bornes.sans_taux(), 1);
    assert_eq!(compte.jeter(5000), Ok(()));
    assert_eq!(compte.ecrire(1000), Ok(()));

    assert_eq!(compte.garder(100), Ok(()));
    assert_eq!(compte.garder(1), Err(Borne::Memoire));

    assert_eq!((compte.entree(), compte.entree()), (Ok(()), Ok(())));
    assert_eq!(compte.entree(), Err(Borne::Entrees));
}

#[test]
fn les_bornes_laissent_un_gio_ou_un_dixieme() {
    assert_eq!(Bornes::pour(30 << 30).place, 29 << 30);
    // Une petite clé USB sert encore.
    assert_eq!(Bornes::pour(500 << 20).place, 450 << 20);
    assert_eq!(Bornes::pour(5).place, 5);
    // Un dictionnaire de 256 Mio s'extrait, avec ce que son décodeur prend autour ; la liste en reste à 160.
    assert_eq!(Bornes::pour(5).memoire_kio, 272 << 10);
    assert_eq!(MEMOIRE_MAX_KIO, 160 << 10);
}

#[test]
fn plusieurs_racines_arrivent_dans_un_dossier() {
    let arrive = |nom: &str, racines: &[&str]| {
        let racines: Vec<_> = racines.iter().map(|r| (*r).to_owned()).collect();
        arrivee(nom, &racines)
    };
    let dossier = |nom: &str| Arrivee::Dossier(nom.to_owned());
    assert_eq!(arrive("a.zip", &["Photos"]), Arrivee::Telle);
    assert_eq!(arrive("a.zip", &["b", "c"]), dossier("a"));
    assert_eq!(arrive("vide.zip", &[]), dossier("vide"));
    for (nom, attendu) in [
        ("a.tar.gz", "a"),
        ("a.TAR.XZ", "a"),
        ("a.tar.zst", "a"),
        ("a.tgz", "a"),
        ("v1.2.zip", "v1.2"),
        ("a.part01.rar", "a"),
        ("a.party.rar", "a.party"),
        ("a.part1.zip", "a.part1"),
        ("a .zip", "a_"),
        ("nul.zip", "_nul"),
        (".zip", ".zip"),
        (".tar.gz", ".tar"),
    ] {
        assert_eq!(arrive(nom, &["b", "c"]), dossier(attendu), "{nom}");
    }
}

#[test]
fn le_premier_volume_se_deduit_du_nom() {
    let premiers = |nom: &str| {
        let premiers = volumes::premiers(&Path::new(r"C:\d").join(nom));
        let noms = premiers.iter().map(|p| p.strip_prefix(r"C:\d").unwrap());
        noms.map(|nom| nom.to_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    for (nom, attendus) in [
        ("x.part2.rar", &["x.part1.rar"][..]),
        ("x.été.PART10.RAR", &["x.été.PART01.RAR", "x.été.PART1.RAR"]),
        ("x.r00", &["x.rar"]),
        ("x.S12", &["x.rar"]),
        ("x.part1.rar", &[]),
        ("x.part001.rar", &[]),
        ("x.rar", &[]),
        ("x.party.rar", &[]),
        ("x.part.rar", &[]),
        ("x.part2.zip", &[]),
        ("x.réé.rar", &[]),
        ("x.r1", &[]),
        (".r00", &[]),
        (".part2.rar", &[]),
    ] {
        assert_eq!(premiers(nom), attendus, "{nom}");
    }
    let ancien = |nom: &str| volumes::est_un_ancien_volume(nom.as_ref());
    assert!(ancien("x.r00") && ancien("X.S99"));
    assert!(!ancien("x.rar") && !ancien("x.z01") && !ancien("r00") && !ancien("x.r0é"));
}

#[test]
fn chaque_archive_decoupee_ne_garde_qu_un_volume() {
    let reunis = |noms: &[&str]| {
        let reunis = volumes::reunir(noms.iter().map(PathBuf::from).collect(), |_| false);
        let noms = reunis.iter().map(|p| p.to_str().unwrap().to_owned());
        noms.collect::<Vec<_>>()
    };
    let seul = [
        r"C:\d\x.part2.rar",
        r"C:\d\X.part1.rar",
        r"C:\d\x.part10.rar",
    ];
    assert_eq!(reunis(&seul), [r"C:\d\X.part1.rar"]);
    let ancien = [r"C:\d\x.r01", r"C:\d\x.r00", r"C:\d\x.rar"];
    assert_eq!(reunis(&ancien), [r"C:\d\x.rar"]);
    // Sans le premier, un suivant le fera chercher.
    assert_eq!(reunis(&ancien[..2]), [r"C:\d\x.r01"]);
    // Un autre dossier, un autre nom, une archive entière : rien de commun.
    let autres = [
        r"C:\d\x.part2.rar",
        r"C:\e\x.part2.rar",
        r"C:\d\y.part2.rar",
        r"C:\d\x.rar",
        r"C:\d\x.zip",
    ];
    assert_eq!(reunis(&autres), autres);
}

/// Un nom de volume ne suffit pas : « Cours.part1.rar » et « Cours.part2.rar » peuvent être deux archives.
#[test]
fn une_archive_entiere_n_est_le_volume_de_personne() {
    let noms = ["x.part1.rar", "x.part2.rar", "x.part3.rar"];
    let reunis = |entieres: &[&str]| {
        let archives = noms.iter().map(PathBuf::from).collect();
        let entiere = |archive: &Path| entieres.iter().any(|nom| archive == Path::new(nom));
        let reunis = volumes::reunir(archives, entiere);
        let noms = reunis.iter().map(|p| p.to_str().unwrap().to_owned());
        noms.collect::<Vec<_>>()
    };
    assert_eq!(reunis(&noms), noms);
    assert_eq!(reunis(&["x.part2.rar"]), noms[..2]);
    // La première n'est pas le début des deux autres.
    assert_eq!(reunis(&["x.part1.rar"]), noms[..2]);
}

#[test]
fn l_en_tete_dit_si_l_archive_est_entiere() {
    // Avant la version 5 : somme (2), genre, drapeaux (2), taille (2).
    let ancien =
        |drapeaux: u8| [&b"Rar!\x1a\x07\0"[..], &[0, 0, 0x73, drapeaux, 0x11, 13, 0]].concat();
    assert!(volumes::est_entiere(&ancien(0)));
    assert!(volumes::est_entiere(&ancien(0x08)));
    assert!(!volumes::est_entiere(&ancien(0x01)));
    // Ensuite : somme (4), puis taille, genre et drapeaux en longueur variable.
    let nouveau = |suite: &[u8]| [&b"Rar!\x1a\x07\x01\0"[..], &[0; 4], suite].concat();
    assert!(volumes::est_entiere(&nouveau(&[3, 1, 0, 0])));
    assert!(!volumes::est_entiere(&nouveau(&[3, 1, 0, 1])));
    assert!(!volumes::est_entiere(&nouveau(&[4, 1, 0, 3, 1])));
    // Des données en plus, dont la taille tient sur deux octets.
    assert!(volumes::est_entiere(&nouveau(&[0x85, 1, 1, 1, 0x80, 1, 4])));
    assert!(!volumes::est_entiere(&nouveau(&[
        0x85, 1, 1, 1, 0x80, 1, 5
    ])));
    // Noms chiffrés, archive coupée, autre chose : rien ne le prouve.
    assert!(!volumes::est_entiere(&nouveau(&[0x21, 4, 0, 0])));
    assert!(!volumes::est_entiere(&nouveau(&[3, 1, 0])));
    assert!(!volumes::est_entiere(&nouveau(&[0xff; 20])));
    assert!(!volumes::est_entiere(&ancien(0)[..10]));
    assert!(!volumes::est_entiere(b"PK\x03\x04"));
    assert!(!volumes::est_entiere(b""));
}

proptest! {
    #![proptest_config(reglages(3000))]

    /// Un chemin jugé bon est fait de noms ordinaires, et reste sous son dossier quoi qu'en fasse Windows.
    #[test]
    fn un_chemin_juge_ne_sort_jamais(
        morceaux in vec(prop_oneof![
            Just(".."), Just("."), Just("/"), Just("\\"), Just("C:"), Just(r"\\?\"), Just(":"),
            Just("CON"), Just(" "), Just("a"), Just("é"), Just("\0"), Just("?"), Just("~1"),
        ], 0..12),
        est_dossier: bool,
    ) {
        let nom = morceaux.concat();
        let Ok(chemin) = juger(&nom, est_dossier) else { return Ok(()) };
        for composant in chemin.components() {
            let Component::Normal(composant) = composant else { panic!("{nom:?} : {chemin:?}") };
            prop_assert_eq!(verifier_nom(composant.to_str().unwrap()), Ok(()), "{:?}", nom);
        }
        let base = Path::new(r"C:\base");
        let absolu = std::path::absolute(base.join(&chemin)).unwrap();
        prop_assert_eq!(absolu, base.join(&chemin), "{:?}", nom);
        prop_assert!(est_dossier || chemin != Path::new(""));
    }
}

#[test]
fn les_volumes_se_suivent() {
    for (volume, suivant) in [
        ("x.part1.rar", Some("x.part2.rar")),
        ("x.part09.rar", Some("x.part10.rar")),
        ("x.part9.rar", Some("x.part10.rar")),
        ("x.PART099.RAR", Some("x.PART100.RAR")),
        ("x.rar", Some("x.r00")),
        ("x.r00", Some("x.r01")),
        ("x.r99", Some("x.s00")),
        ("x.s99", None),
        ("x.zip", None),
    ] {
        let suite = volumes::suivant(&Path::new(r"C:\d").join(volume));
        let suivant = suivant.map(|nom| Path::new(r"C:\d").join(nom));
        assert_eq!(suite, suivant, "{volume}");
    }
}
