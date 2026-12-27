//! Les infos de l'aperçu : leur mise en mots, les immédiates d'un élément, la date EXIF et les
//! lignes au plus d'un genre.

use std::ffi::OsString;
use std::path::PathBuf;

use super::*;
use crate::distant::{EntreeDistante, NomDistant};
use crate::entree::Provenance;

fn date(jour: u8, mois: u8, annee: u16, heure: u8, minute: u8) -> DateLocale {
    DateLocale {
        annee,
        mois,
        jour,
        heure,
        minute,
    }
}

#[test]
fn mises_en_mots() {
    assert_eq!(duree_lisible(0), "0 s");
    assert_eq!(duree_lisible(12_400), "12 s");
    assert_eq!(duree_lisible(192_000), "3 min 12 s");
    assert_eq!(duree_lisible(3_720_000), "1 h 02 min");

    assert_eq!(dimensions(1200, 800), "1200 × 800");
    assert_eq!(images_par_seconde(29.97), "29,97 images/s");
    assert_eq!(images_par_seconde(25.0), "25 images/s");
    assert_eq!(debit(320_000), "320 kbit/s");
    assert_eq!(debit(2_500_000), "2,5 Mbit/s");
    assert_eq!(debit(999_400), "999 kbit/s");
    assert_eq!(debit(999_600), "1 Mbit/s");
    assert_eq!(exposition(0.004), "1/250 s");
    assert_eq!(exposition(2.5), "2,5 s");
    assert_eq!(exposition(0.5), "1/2 s");
    assert_eq!(exposition(0.9999), "1 s");
    assert_eq!(exposition(1.0), "1 s");
    assert_eq!(ouverture(2.8), "f/2,8");
    assert_eq!(focale(35.0), "35 mm");

    assert_eq!(
        date_et_heure(&date(14, 7, 2026, 18, 32)),
        "14/07/2026 à 18:32"
    );

    assert_eq!(temps_de_lecture(12.4, 225.0), "0:12 / 3:45");
    assert_eq!(temps_de_lecture(12.0, 3723.0), "0:00:12 / 1:02:03");
    assert_eq!(temps_de_lecture(12.4, 0.0), "0:12", "durée inconnue");
    assert_eq!(temps_de_lecture(3723.0, f64::NAN), "1:02:03");

    assert_eq!(dossiers_et_fichiers(2, 3), "2 dossiers, 3 fichiers");
    assert_eq!(dossiers_et_fichiers(1, 1), "1 dossier, 1 fichier");
    let beaucoup = format!("{} dossiers, 2 fichiers", nombre(24_299));
    assert_eq!(dossiers_et_fichiers(24_299, 2), beaucoup);
    assert_eq!(dossiers_et_fichiers(0, 0), "0 dossier, 0 fichier");
    assert_eq!(dossiers_et_fichiers(0, 2), "0 dossier, 2 fichiers");

    assert_eq!(
        taille_totale(Some(13_002_342), 2).as_deref(),
        Some("12,4 Mo, dont 2 dossiers")
    );
    assert_eq!(taille_totale(Some(1024), 0).as_deref(), Some("1,0 Ko"));
    assert_eq!(taille_totale(None, 3), None);

    assert_eq!(
        familles_lisibles(&[(Famille::Image, 3), (Famille::Document, 2)]),
        "3 images, 2 documents"
    );
    assert_eq!(familles_lisibles(&[(Famille::Video, 1)]), "1 vidéo");
    assert_eq!(
        familles_lisibles(&[(Famille::Document, 10_000)]),
        format!("{} documents", nombre(10_000))
    );
    assert_eq!(
        taille_totale(Some(1024), 1_200),
        Some(format!("1,0 Ko, dont {} dossiers", nombre(1_200)))
    );
}

#[test]
fn infos_immediates_d_un_fichier_et_d_un_dossier() {
    let fiche = |libelle, valeur: &str| Info::new(libelle, valeur.to_string());
    let emplacement = |valeur: &str| Info::chemin("Emplacement", valeur.to_string());
    let element = Element {
        chemin: PathBuf::from(r"C:\photos\vacances.jpg"),
        nom: "vacances.jpg".into(),
        est_dossier: false,
        taille: 2048,
        modifie: date(14, 7, 2026, 18, 32),
        modifie_ms: 0,
        famille: Famille::Image,
        jete: None,
        present: true,
        ailleurs: None,
    };
    assert_eq!(
        infos_immediates(&element, "Image JPEG"),
        vec![
            fiche("Type", "Image JPEG"),
            fiche("Taille", "2,0 Ko"),
            fiche("Modifié", "14/07/2026 à 18:32"),
            emplacement(r"C:\photos"),
        ]
    );
    let jete = Element {
        chemin: PathBuf::from(r"C:\$Recycle.Bin\S-1\$RABCDEF.jpg"),
        jete: Some(Box::new(Provenance {
            origine: PathBuf::from(r"C:\photos\vacances.jpg"),
            supprime_ms: 0,
            supprime: date(2, 8, 2026, 7, 4),
        })),
        ..element
    };
    assert_eq!(
        infos_immediates(&jete, "Image JPEG"),
        vec![
            fiche("Type", "Image JPEG"),
            fiche("Taille", "2,0 Ko"),
            fiche("Supprimé", "02/08/2026 à 07:04"),
            Info::chemin("Origine", r"C:\photos".to_string()),
        ]
    );

    let repertoire = Element {
        chemin: PathBuf::from(r"C:\photos\2026"),
        nom: "2026".into(),
        est_dossier: true,
        taille: 0,
        modifie: date(1, 1, 2026, 9, 5),
        modifie_ms: 0,
        famille: Famille::Dossier,
        jete: None,
        present: true,
        ailleurs: None,
    };
    assert_eq!(
        infos_immediates(&repertoire, "Dossier"),
        vec![
            fiche("Type", "Dossier"),
            fiche("Modifié", "01/01/2026 à 09:05"),
            emplacement(r"C:\photos"),
        ]
    );
}

/// Ce que l'hôte ne dit pas n'a pas de ligne, et aucun emplacement ne se lit comme un dossier de ce PC.
#[test]
fn infos_d_un_element_distant() {
    let element = |etat: Etat| Element {
        chemin: PathBuf::from(r"C:\apercus\3\carte.png"),
        nom: "carte.png".into(),
        est_dossier: false,
        taille: 2048,
        modifie: date(14, 7, 2026, 18, 32),
        modifie_ms: 0,
        famille: Famille::Image,
        jete: None,
        present: false,
        ailleurs: Some(Box::new(EntreeDistante {
            nom: NomDistant::new("carte.png").unwrap(),
            etat,
            cible: None,
        })),
    };
    let lignes = |element: &Element| {
        let infos = infos_immediates(element, "Image PNG").into_iter();
        infos
            .map(|i| format!("{} {}", i.libelle, i.valeur))
            .collect::<Vec<_>>()
    };
    let entier = Etat {
        genre: GenreDistant::Fichier,
        taille: 2048,
        modifie: Some(1),
        droits: Some(0o640),
        proprietaire: Some(1000),
        groupe: Some(33),
    };
    let attendues = [
        "Type Image PNG",
        "Taille 2,0 Ko",
        "Modifié 14/07/2026 à 18:32",
        "Droits rw-r-----",
        "Propriétaire 1000 (groupe 33)",
    ];
    assert_eq!(lignes(&element(entier)), attendues);
    let avare = Etat {
        genre: GenreDistant::Lien,
        ..Etat::default()
    };
    assert_eq!(lignes(&element(avare)), ["Type Image PNG"]);
    assert_eq!(
        lignes_au_plus(Genre::Archive, true),
        attendues.len() + 1,
        "la cible d'un lien"
    );
}

#[test]
fn racine_d_un_lecteur_sans_ligne_emplacement() {
    let racine = Element {
        chemin: PathBuf::from(r"C:\"),
        nom: OsString::new(),
        est_dossier: true,
        taille: 0,
        modifie: date(1, 1, 2026, 9, 5),
        modifie_ms: 0,
        famille: Famille::Dossier,
        jete: None,
        present: true,
        ailleurs: None,
    };
    let libelles: Vec<_> = infos_immediates(&racine, "Disque local")
        .iter()
        .map(|i| i.libelle)
        .collect();
    assert_eq!(libelles, ["Type", "Modifié"]);
}

#[test]
fn date_exif_telle_que_l_appareil_l_a_ecrite() {
    // L'heure de l'appareil, sans fuseau ni conversion (R338).
    assert_eq!(
        date_exif("2026:07:14 18:32:05"),
        Some(date(14, 7, 2026, 18, 32))
    );
    assert_eq!(
        date_exif("2026-07-14 08:05:59\0"),
        Some(date(14, 7, 2026, 8, 5))
    );
    // Le dernier jour de chaque mois, le 29 février d'une année bissextile.
    assert_eq!(
        date_exif("2026:04:30 10:00:00"),
        Some(date(30, 4, 2026, 10, 0))
    );
    assert_eq!(
        date_exif("2024:02:29 10:00:00"),
        Some(date(29, 2, 2024, 10, 0))
    );
    assert_eq!(
        date_exif("2000:02:29 10:00:00"),
        Some(date(29, 2, 2000, 10, 0))
    );
    // Vide ou impossible : pas de ligne Prise le.
    for vide in [
        "0000:00:00 00:00:00",
        "    :  :     :  :  ",
        "",
        "2026:13:01 10:00:00",
        "2026:07:14 24:00:00",
        "2026:07:14",
        "2026:02:31 10:00:00",
        "2026:04:31 10:00:00",
        "2026:02:29 10:00:00",
        "1900:02:29 10:00:00",
        "2026:07:00 10:00:00",
    ] {
        assert_eq!(date_exif(vide), None, "{vide:?}");
    }
}

#[test]
fn lignes_d_infos_au_plus_connues_avant_la_lecture() {
    // Une image : Type, Taille, Modifié, Emplacement, puis Dimensions, Prise le, Appareil,
    // Objectif et Prise de vue (R332) ; un genre sans lecteur, les quatre immédiates.
    assert_eq!(lignes_au_plus(Genre::Image, false), 9);
    assert_eq!(lignes_au_plus(Genre::Archive, false), 4);
    // Un programme : Produit, Éditeur, Version, Description, Copyright ; un raccourci : Cible,
    // Arguments, Démarrer dans.
    assert_eq!(lignes_au_plus(Genre::Programme, false), 9);
    assert_eq!(lignes_au_plus(Genre::Raccourci, false), 7);
    // Un texte : Lignes et Encodage ; du code, et un inconnu qui en est peut-être : Langage aussi.
    assert_eq!(lignes_au_plus(Genre::Texte, false), 6);
    assert_eq!(lignes_au_plus(Genre::Markdown, false), 6);
    assert_eq!(lignes_au_plus(Genre::Code, false), 7);
    assert_eq!(lignes_au_plus(Genre::Autre, false), 7);
    // Une police : Famille, Style, Version, Glyphes.
    assert_eq!(lignes_au_plus(Genre::Police, false), 8);
    // Durée, Débit.
    assert_eq!(lignes_au_plus(Genre::Son, false), 6);
    // Un GIF ou un SVG : les quatre immédiates et Dimensions.
    assert_eq!(lignes_au_plus(Genre::Animation, false), 5);
    assert_eq!(lignes_au_plus(Genre::Vectoriel, false), 5);
    // Une vidéo : Durée, Dimensions, Format, Images par seconde.
    assert_eq!(lignes_au_plus(Genre::Video, false), 8);
    // Triangles, Dimensions, Format.
    assert_eq!(lignes_au_plus(Genre::Modele3d, false), 7);
    assert_eq!(lignes_au_plus(Genre::Office, false), 4);
}

#[test]
fn les_cotes_d_un_modele_se_lisent() {
    for (cotes, unite, lues) in [
        ([120.0, 80.0, 45.0], Some("mm"), "120 × 80 × 45 mm"),
        ([120.5, 80.126, 0.0], None, "120,5 × 80,13 × 0"),
        // Un petit modèle en mètres garde trois chiffres.
        ([0.012_345, 1.0, 0.5], Some("m"), "0,0123 × 1 × 0,5 m"),
        (
            [12_345.678, 1_234.0, 999.999],
            None,
            "12 345,68 × 1 234 × 1 000",
        ),
        // Ni une ligne de zéros, ni une de chiffres.
        ([1e-12, 3.5e20, f32::MAX], None, "1e-12 × 3,5e20 × 3,4e38"),
    ] {
        assert_eq!(cotes_d_un_modele(cotes, unite), lues);
    }
}

#[test]
fn plusieurs_resume_sans_lecture() {
    // La taille compte les dossiers mesurés, et les nomme ; les familles disent les autres.
    let mut plusieurs = Plusieurs {
        nombre: 7,
        taille: Some(13_002_342),
        dossiers_mesures: 2,
        familles: vec![
            (Famille::Image, 3),
            (Famille::Dossier, 2),
            (Famille::Document, 2),
        ],
        premiers: Vec::new(),
    };
    assert_eq!(
        infos_de_plusieurs(&plusieurs),
        [
            Info::new("Taille totale", "12,4 Mo, dont 2 dossiers".into()),
            Info::new("Types", "3 images, 2 documents".into()),
        ]
    );
    plusieurs.dossiers_mesures = 1;
    assert_eq!(
        infos_de_plusieurs(&plusieurs),
        [
            Info::new("Taille totale", "12,4 Mo, dont 1 dossier".into()),
            Info::new("Types", "3 images, 2 documents, 1 dossier".into()),
        ]
    );
    plusieurs.dossiers_mesures = 0;
    assert_eq!(
        infos_de_plusieurs(&plusieurs),
        [
            Info::new("Taille totale", "12,4 Mo".into()),
            Info::new("Types", "3 images, 2 dossiers, 2 documents".into()),
        ]
    );
}

#[test]
fn plusieurs_dossiers_seuls_sans_taille_totale() {
    let plusieurs = Plusieurs {
        nombre: 3,
        taille: None,
        dossiers_mesures: 0,
        familles: vec![(Famille::Dossier, 3)],
        premiers: Vec::new(),
    };
    let attendue = [Info::new("Types", "3 dossiers".into())];
    assert_eq!(infos_de_plusieurs(&plusieurs), attendue);
    // Tous mesurés : il ne reste aucun type à dire.
    let mesures = Plusieurs {
        taille: Some(1024),
        dossiers_mesures: 3,
        ..plusieurs
    };
    let attendue = [Info::new("Taille totale", "1,0 Ko, dont 3 dossiers".into())];
    assert_eq!(infos_de_plusieurs(&mesures), attendue);
}

#[test]
fn la_taille_d_un_dossier_ne_se_dit_exacte_que_si_elle_l_est() {
    let deux_giga = 2 << 30;
    let taille = |octets, partielle| taille_d_un_dossier(octets, partielle, 20_000);
    assert_eq!(taille(Some(deux_giga), false), taille_lisible(deux_giga));
    assert_eq!(
        taille(Some(deux_giga), true),
        format!("au moins {}", taille_lisible(deux_giga))
    );
    assert_eq!(
        taille(None, false),
        format!("plus de {} éléments", nombre(20_000))
    );
    assert_eq!(taille(None, true), taille(None, false));
}
