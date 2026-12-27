use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use super::*;
use crate::distant::{EntreeDistante, Etat, NomDistant};
use crate::entree::{DateLocale, Entree};
use crate::famille::Famille;
use crate::selection::Selection;

fn genre(nom: &str) -> Genre {
    genre_de(OsStr::new(nom))
}

fn fichier(nom: &str, taille: u64) -> Entree {
    Entree {
        nom: nom.into(),
        taille,
        ..Entree::default()
    }
}

fn dossier(nom: &str) -> Entree {
    Entree {
        nom: nom.into(),
        est_dossier: true,
        ..Entree::default()
    }
}

fn choisir(liste: &[Entree], rangs: &[usize]) -> Selection {
    let mut selection = Selection::new();
    selection.choisir_ces(liste, rangs);
    selection
}

#[test]
fn genres_par_extension() {
    let attendus = [
        ("photo.JPG", Genre::Image),
        ("anime.gif", Genre::Animation),
        ("logo.svg", Genre::Vectoriel),
        ("logo.svgz", Genre::Vectoriel),
        ("notes.txt", Genre::Texte),
        ("journal.log", Genre::Texte),
        ("main.rs", Genre::Code),
        ("script.ps1", Genre::Code),
        ("Cargo.toml", Genre::Code),
        ("lisez-moi.md", Genre::Markdown),
        ("film.mkv", Genre::Video),
        ("chanson.flac", Genre::Son),
        ("bilan.pdf", Genre::Pdf),
        ("a.zip", Genre::Archive),
        ("a.7z", Genre::Archive),
        ("a.rar", Genre::Archive),
        ("a.tar", Genre::Archive),
        ("police.ttf", Genre::Police),
        ("police.otf", Genre::Police),
        ("police.ttc", Genre::Police),
        ("compte.docx", Genre::Office),
        ("compte.xlsx", Genre::Office),
        ("compte.pptx", Genre::Office),
        ("setup.exe", Genre::Programme),
        ("lib.dll", Genre::Programme),
        ("paquet.msi", Genre::Programme),
        ("lien.lnk", Genre::Raccourci),
        ("site.url", Genre::Raccourci),
        ("piece.stl", Genre::Modele3d),
        ("piece.obj", Genre::Modele3d),
        ("piece.3mf", Genre::Modele3d),
        ("scene.glb", Genre::Modele3d),
        ("scene.gltf", Genre::Modele3d),
        ("photo.HEIC", Genre::Image),
        ("x.avif", Genre::Image),
        ("x.jxl", Genre::Image),
        ("x.cr3", Genre::Image),
        ("x.dng", Genre::Image),
        ("film.webm", Genre::Video),
        ("x.m2ts", Genre::Video),
        ("voix.opus", Genre::Son),
        ("son.m4a", Genre::Son),
        ("app.ts", Genre::Code),
        ("sans_extension", Genre::Autre),
        ("x.bin", Genre::Autre),
        ("x.psd", Genre::Autre),
    ];
    for (nom, genre_attendu) in attendus {
        assert_eq!(genre(nom), genre_attendu, "{nom}");
    }
}

#[test]
fn noms_entiers_avant_l_extension() {
    for nom in [
        "Dockerfile",
        "Makefile",
        "justfile",
        "CMakeLists.txt",
        ".gitignore",
    ] {
        assert_eq!(genre(nom), Genre::Code, "{nom}");
    }
    assert_eq!(genre("notes.txt"), Genre::Texte);
}

#[test]
fn archives_a_double_extension() {
    for nom in [
        "s.tar.gz",
        "s.tgz",
        "s.tar.xz",
        "s.txz",
        "s.tar.zst",
        "S.TAR.GZ",
    ] {
        assert_eq!(genre(nom), Genre::Archive, "{nom}");
    }
    assert_eq!(genre("s.gz"), Genre::Autre);
}

#[test]
fn sujet_selon_la_selection() {
    let dossier_courant = Path::new(r"C:\essai");
    let liste = [
        fichier("a.txt", 10),
        fichier("b.png", 20),
        dossier("d"),
        dossier("e"),
    ];

    assert_eq!(
        sujet_de(dossier_courant, &liste, &Selection::new()),
        Sujet::Rien
    );

    match sujet_de(dossier_courant, &liste, &choisir(&liste, &[0])) {
        Sujet::Fichier { element, genre } => {
            assert_eq!(genre, Genre::Texte);
            assert_eq!(element.chemin, dossier_courant.join("a.txt"));
            assert_eq!(element.taille, 10);
            assert_eq!(element.famille, Famille::Document);
            assert!(!element.est_dossier);
        }
        autre => panic!("un fichier attendu : {autre:?}"),
    }

    match sujet_de(dossier_courant, &liste, &choisir(&liste, &[2])) {
        Sujet::Dossier(element) => {
            assert_eq!(element.nom, OsString::from("d"));
            assert_eq!(element.famille, Famille::Dossier);
            assert!(element.est_dossier);
        }
        autre => panic!("un dossier attendu : {autre:?}"),
    }

    match sujet_de(dossier_courant, &liste, &choisir(&liste, &[0, 1, 2])) {
        Sujet::Plusieurs(p) => {
            assert_eq!(p.nombre, 3);
            assert_eq!(p.taille, Some(30));
            assert_eq!(p.dossiers_mesures, 0);
        }
        autre => panic!("plusieurs attendus : {autre:?}"),
    }

    match sujet_de(dossier_courant, &liste, &choisir(&liste, &[2, 3])) {
        Sujet::Plusieurs(p) => {
            assert_eq!(p.nombre, 2);
            assert_eq!(p.taille, None);
            assert_eq!(p.dossiers_mesures, 0);
        }
        autre => panic!("plusieurs attendus : {autre:?}"),
    }
    let mut mesuree = liste.clone();
    mesuree[2].taille = 500;
    match sujet_de(dossier_courant, &mesuree, &choisir(&mesuree, &[0, 2, 3])) {
        Sujet::Plusieurs(p) => assert_eq!((p.taille, p.dossiers_mesures), (Some(510), 1)),
        autre => panic!("plusieurs attendus : {autre:?}"),
    }
}

#[cfg(windows)]
#[test]
fn sujet_garde_le_nom_hors_unicode() {
    use std::os::windows::ffi::OsStringExt;
    let nom = OsString::from_wide(&[0x61, 0xD800, 0x2E, 0x74, 0x78, 0x74]);
    let liste = [Entree {
        nom: nom.clone(),
        ..Entree::default()
    }];
    let dossier_courant = Path::new(r"C:\essai");
    match sujet_de(dossier_courant, &liste, &choisir(&liste, &[0])) {
        Sujet::Fichier { element, genre } => {
            assert_eq!(element.chemin, dossier_courant.join(&nom));
            assert_eq!(element.nom, nom);
            assert_eq!(genre, Genre::Texte);
        }
        autre => panic!("un fichier attendu : {autre:?}"),
    }
}

#[test]
fn plusieurs_garde_neuf_premiers_et_compte_les_familles() {
    let mut liste = Vec::new();
    // Les textes d'abord : le compte ne doit pas suivre l'ordre de la liste.
    for i in 0..5 {
        liste.push(fichier(&format!("t{i:02}.txt"), 1));
    }
    for i in 0..7 {
        liste.push(fichier(&format!("i{i:02}.png"), 1));
    }
    let mut selection = Selection::new();
    selection.tout(&liste);
    let Sujet::Plusieurs(p) = sujet_de(Path::new(r"C:\essai"), &liste, &selection) else {
        panic!("plusieurs attendus");
    };
    assert_eq!(p.nombre, 12);
    assert_eq!(p.premiers.len(), 9);
    assert_eq!(p.premiers[0].nom, OsString::from("t00.txt"));
    assert_eq!(
        p.familles,
        vec![(Famille::Image, 7), (Famille::Document, 5)]
    );
}

#[test]
fn jeton_perime_quand_la_generation_change() {
    let courante = Arc::new(AtomicU64::new(4));
    let jeton = Jeton::new(Arc::clone(&courante), 4);
    let copie = jeton.clone();
    assert!(!jeton.perime());
    courante.store(5, Ordering::SeqCst);
    assert!(jeton.perime());
    assert!(copie.perime());
    assert!(!Jeton::new(courante, 5).perime());
}

#[test]
fn plusieurs_a_jour_rend_ce_que_rend_sujet_de() {
    let dossier_courant = Path::new(r"C:\essai");
    let plusieurs =
        |liste: &[Entree], selection: &Selection| match sujet_de(dossier_courant, liste, selection)
        {
            Sujet::Plusieurs(p) => p,
            autre => panic!("plusieurs attendus : {autre:?}"),
        };
    // Textes et images à égalité, les textes en tête de liste : l'ordre fixe des familles met
    // les images devant, quel que soit l'ordre de la liste (R316). Plus de neuf éléments.
    let noms = [
        "t1.txt", "i1.png", "t2.txt", "i2.png", "z1.zip", "t3.txt", "i3.png", "z2.zip", "t4.txt",
        "i4.png",
    ];
    let mut liste: Vec<Entree> = (1..)
        .zip(noms)
        .map(|(taille, nom)| fichier(nom, taille))
        .collect();
    liste.push(dossier("d"));
    let mut selection = Selection::new();
    selection.tout(&liste);
    let revision = selection.revision();
    let mut ancien = plusieurs(&liste, &selection);
    let attendues = [
        (Famille::Image, 4),
        (Famille::Document, 4),
        (Famille::Archive, 2),
        (Famille::Dossier, 1),
    ];
    assert_eq!(ancien.familles, attendues);
    let changements: [fn(&mut Vec<Entree>); 3] = [
        // Un tri inverse.
        |l| l.reverse(),
        // Une salve : un fichier choisi grandit.
        |l| l[3].taille = 1_000,
        // Un lot : un élément arrive en tête, sans être choisi.
        |l| l.insert(0, fichier("nouveau.txt", 9)),
    ];
    for changer in changements {
        changer(&mut liste);
        selection.retirer_absents(&liste);
        assert_eq!(selection.revision(), revision, "le choix n'a pas changé");
        let a_jour = plusieurs_a_jour(dossier_courant, &liste, &selection, &ancien);
        assert_eq!(a_jour, plusieurs(&liste, &selection));
        ancien = a_jour;
    }
    assert_eq!(ancien.familles, attendues);
}

/// La taille d'un dossier n'est pas ce qu'on en a lu : elle arrive sans que rien ne se relise.
#[test]
fn deux_sujets_ne_different_que_des_tailles_de_leurs_dossiers() {
    let mesure = |nom, taille| Entree {
        taille,
        ..dossier(nom)
    };
    let sujet = |liste: &[Entree]| {
        let mut selection = Selection::new();
        selection.tout(liste);
        sujet_de(Path::new(r"C:\essai"), liste, &selection)
    };
    let pareils =
        |a: &[Entree], b: &[Entree]| sujet(a).ne_differe_que_de_tailles_de_dossiers(&sujet(b));
    let f = || fichier("f.txt", 1);
    assert!(pareils(&[dossier("d")], &[mesure("d", 5)]));
    assert!(pareils(&[mesure("d", 4), f()], &[mesure("d", 5), f()]));
    assert!(!pareils(&[dossier("d")], &[mesure("e", 5)]));
    assert!(!pareils(&[f()], &[fichier("f.txt", 2)]));
    assert!(!pareils(
        &[dossier("d"), f()],
        &[mesure("d", 5), fichier("f.txt", 2)]
    ));
    assert!(
        !pareils(&[dossier("d"), f()], &[f(), mesure("d", 5)]),
        "l'ordre"
    );
    assert!(!pareils(&[dossier("d")], &[mesure("d", 5), f()]));
}

#[test]
fn plusieurs_ne_construit_que_les_premiers_elements() {
    // Les familles comptent les 12 éléments, les `premiers` n'en gardent que 9, dans l'ordre.
    let liste: Vec<Entree> = (0..12)
        .map(|i| fichier(&format!("f{i:02}.png"), 1))
        .collect();
    let mut selection = Selection::new();
    selection.tout(&liste);
    let Sujet::Plusieurs(p) = sujet_de(Path::new(r"C:\essai"), &liste, &selection) else {
        panic!("plusieurs attendus");
    };
    assert_eq!(p.familles, vec![(Famille::Image, 12)]);
    let noms: Vec<_> = p.premiers.iter().map(|e| e.nom.clone()).collect();
    let attendus: Vec<OsString> = (0..9).map(|i| format!("f{i:02}.png").into()).collect();
    assert_eq!(noms, attendus);
}

#[test]
fn rang_a_l_instant_suit_les_delais() {
    use super::animation::rang_a_l_instant;
    // Douze images de 80 ms : un tour fait 960 ms, puis l'animation boucle. Un saut d'horloge
    // (1080, 1960) tombe sur la bonne image, avec ce qui reste de son délai.
    let douze = [80; 12];
    assert_eq!(rang_a_l_instant(&douze, 0), (0, 80));
    assert_eq!(rang_a_l_instant(&douze, 79), (0, 1));
    assert_eq!(rang_a_l_instant(&douze, 80), (1, 80));
    assert_eq!(rang_a_l_instant(&douze, 1080), (1, 40));
    assert_eq!(rang_a_l_instant(&douze, 960), (0, 80));
    assert_eq!(rang_a_l_instant(&douze, 1960), (0, 40));
    assert_eq!(rang_a_l_instant(&douze, 959), (11, 1));
    // Des délais inégaux.
    let inegaux = [100, 20, 50];
    assert_eq!(rang_a_l_instant(&inegaux, 110), (1, 10));
    assert_eq!(rang_a_l_instant(&inegaux, 120), (2, 50));
    assert_eq!(rang_a_l_instant(&inegaux, 170), (0, 100));
    // Très loin après le début, aucun débordement : u64::MAX vaut 255 modulo 960.
    assert_eq!(rang_a_l_instant(&douze, u64::MAX), (3, 65));
    // Sans délai : la première image, sans suite.
    assert_eq!(rang_a_l_instant(&[], 500), (0, 0));
    assert_eq!(rang_a_l_instant(&[0, 0], 500), (0, 0));
}

/// Un élément distant n'a pas de chemin : le sien serait relatif au dossier courant de Récif, où Windows trouverait un
/// autre fichier. Il se dit absent, avec ce que son hôte en sait.
#[test]
fn un_element_distant_n_a_pas_de_chemin_a_lire() {
    let distant = |nom: &str| {
        let entree = EntreeDistante {
            nom: NomDistant::new(nom).unwrap(),
            etat: Etat {
                taille: 7,
                ..Etat::default()
            },
            cible: None,
        };
        entree.en_liste(|_| DateLocale::default())
    };
    let liste = [distant(r"a\b.txt"), distant("c.png")];
    let choix = choisir(&liste, &[0]);
    let Sujet::Absent { element, etat } = sujet_de(Path::new(""), &liste, &choix) else {
        panic!("rien à lire");
    };
    assert_eq!(
        (element.chemin, element.taille, etat),
        (PathBuf::new(), 7, "")
    );
    assert!(!element.present && element.ailleurs.is_some());
    assert_eq!(element.nom, r"a\b.txt", "le vrai nom se montre");
    let choix = choisir(&liste, &[0, 1]);
    let Sujet::Plusieurs(plusieurs) = sujet_de(Path::new(""), &liste, &choix) else {
        panic!("deux éléments");
    };
    let lisible = |e: &Element| e.present || e.chemin != Path::new("");
    assert!(!plusieurs.premiers.iter().any(lisible));
    // Aucun disque ne les dit absents : ils n'en deviennent pas présents.
    let Sujet::Plusieurs(vus) = Sujet::Plusieurs(plusieurs).sans_lire_les_absents(|_| None) else {
        panic!("deux éléments");
    };
    assert!(!vus.premiers.iter().any(lisible));
}
