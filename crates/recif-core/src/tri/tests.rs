use super::*;
use crate::entree::{DateLocale, Ouverture, Provenance};
use crate::groupes::{Jour, groupes};

fn dossier(nom: &str) -> Entree {
    Entree {
        nom: nom.into(),
        est_dossier: true,
        ..Entree::default()
    }
}

fn fichier(nom: &str, taille: u64) -> Entree {
    Entree {
        nom: nom.into(),
        taille,
        ..Entree::default()
    }
}

fn noms(entrees: &[Entree]) -> Vec<&str> {
    entrees.iter().map(|e| e.nom.to_str().unwrap()).collect()
}

/// Un élément de la corbeille, sous le contenu `nom`.
fn jete(nom: &str, origine: &str, supprime_ms: i64) -> Entree {
    Entree {
        jete: Some(Box::new(Provenance {
            origine: origine.into(),
            supprime_ms,
            ..Provenance::default()
        })),
        ..fichier(nom, 0)
    }
}

#[test]
fn la_corbeille_se_trie_par_date_et_par_origine() {
    let mut liste = vec![
        jete("$R1", r"C:\b\a.txt", 10),
        jete("$R2", r"C:\a 10\z.txt", 30),
        jete("$R3", r"C:\a 2\z.txt", 20),
        jete("$R4", r"C:\a 10\a.txt", 30),
    ];
    let mut ranger = |colonne, croissant| {
        let tri = Tri {
            colonne,
            croissant,
            dossiers_d_abord: false,
            ..Tri::default()
        };
        trier(&mut liste, &tri);
        noms(&liste).join(" ")
    };
    // La plus récente d'abord ; à la même date, le nom d'origine.
    assert_eq!(ranger(Colonne::Supprime, false), "$R4 $R2 $R3 $R1");
    assert_eq!(ranger(Colonne::Origine, true), "$R3 $R4 $R2 $R1");
    // Deux éléments du même nom : leur dossier d'origine.
    assert_eq!(ranger(Colonne::Nom, true), "$R4 $R1 $R3 $R2");
}

#[test]
fn naturel_sans_accents_ni_forme_de_l_unicode() {
    use std::cmp::Ordering::*;
    // Un nom décomposé (NFD) se range avec le même nom composé, juste après lui.
    let decompose = "e\u{301}te\u{301} 2.jpg";
    assert_eq!(comparer_naturel(decompose, "ete 10.jpg"), Less);
    assert_eq!(comparer_naturel("été 10.jpg", decompose), Greater);
    assert_eq!(comparer_naturel("Straße 1", "strasse 2"), Less);
    assert_eq!(comparer_naturel("Øre", "orf"), Less);
}

#[test]
fn naturel() {
    use std::cmp::Ordering::*;
    assert_eq!(comparer_naturel("fichier 2", "fichier 10"), Less);
    assert_eq!(comparer_naturel("IMG_0383.jpg", "img_0608.png"), Less); // sans casse
    assert_eq!(comparer_naturel("été", "ete2"), Less); // accents repliés
    // Égalité numérique : le plus de zéros passe après.
    assert_eq!(comparer_naturel("a01", "a1"), Greater);
    assert_eq!(comparer_naturel("Kings.png", "Kings_pn-1.png"), Less);
    assert_eq!(comparer_naturel("😀 photo", "😀 photo"), Equal);
    assert_eq!(
        comparer_naturel("x99999999999999999999", "x100000000000000000000"),
        Less
    ); // pas de dépassement
}

/// Range `attendu`, donné à l'envers, et le retrouve : par comparaison et par le tri de la liste.
fn se_rangent_ainsi(attendu: &[&str]) {
    let mut compares: Vec<&str> = attendu.iter().rev().copied().collect();
    compares.sort_by(|a, b| comparer_naturel(a, b));
    assert_eq!(compares, attendu);
    let mut listes: Vec<Entree> = attendu.iter().rev().map(|nom| fichier(nom, 0)).collect();
    trier(&mut listes, &Tri::default());
    assert_eq!(noms(&listes), attendu);
}

/// Les deux suites mesurées avec `StrCmpLogicalW` (R954).
#[test]
fn les_noms_se_rangent_comme_dans_windows() {
    se_rangent_ainsi(&[
        "#1", "$a", "(a)", ".git", "[x]", "_a", "~x", "001", "1a", "a b", "a.b", "a.txt", "a+b",
        "ab",
    ]);
    se_rangent_ainsi(&[
        "c",
        "c - Copie.txt",
        "c (2).txt",
        "c 1.txt",
        "c.txt",
        "c_1.txt",
        "c1.txt",
        "c2.txt",
        "C10.txt",
        "ca.txt",
    ]);
}

/// Le rang des signes entre eux (R954), et ce qui ne suit pas Windows.
#[test]
fn les_signes_ont_leur_rang() {
    se_rangent_ainsi(&[
        "a", "a b", "a-b", "a'b", "a!b", "a#b", "a,b", "a.b", "a@b", "a_b", "a{b", "a~b", "a+b",
        "a=b", "a…b", "a€b", "a😀b", "a1", "a01", "ab", "aが",
    ]);
    // Une marque qui change la lettre (ici, son « ゛ ») se range avec elle ; celle d'un émoji, non.
    se_rangent_ainsi(&["あかき", "あがき", "かき", "がき"]);
    se_rangent_ainsi(&["a☀\u{fe0f}", "a1", "ab"]);
}

/// Un chemin (une archive, une vue à plat) se range dossier par dossier : « c » avant « c (2) ».
#[test]
fn les_chemins_se_rangent_dossier_par_dossier() {
    for separateur in ["/", r"\"] {
        let chemins = [
            "c|b.txt",
            "c|d|a.txt",
            "c (2)|a.txt",
            "c.old|a.txt",
            "c1|a.txt",
        ]
        .map(|chemin| chemin.replace('|', separateur));
        let mut ranges = chemins.clone();
        ranges.reverse();
        ranges.sort_by(|a, b| comparer_naturel(a, b));
        assert_eq!(ranges, chemins);
    }
}

/// Le coût du tri, à lancer à la main en release : la médiane de 15 passages, en ms.
#[test]
#[ignore = "une mesure, pas une vérification"]
fn le_cout_du_tri() {
    let modeles: [fn(usize) -> String; 5] = [
        |i| format!("IMG_{i:05}.jpg"),
        |i| format!("Photo de vacances {i} (copie).png"),
        |i| format!("rapport-{}_v{}.docx", i % 997, i % 13),
        |i| format!("Été à la mer n° {i}.mp4"),
        |i| format!("{i:x}.tmp"),
    ];
    let mediane = |mut passage: Box<dyn FnMut() -> std::time::Duration>| {
        let mut durees: Vec<_> = (0..15).map(|_| passage()).collect();
        durees.sort();
        durees[7].as_secs_f64() * 1000.0
    };
    for nombre in [10_000, 100_000] {
        let liste: Vec<Entree> = (0..nombre)
            .map(|i| i * 7919 % nombre)
            .map(|i| fichier(&modeles[i % 5](i), 0))
            .collect();
        let a_trier = liste.clone();
        let trier = mediane(Box::new(move || {
            let mut liste = a_trier.clone();
            let depart = std::time::Instant::now();
            trier(&mut liste, &Tri::default());
            depart.elapsed()
        }));
        let comparer = mediane(Box::new(move || {
            let mut noms: Vec<&str> = noms(&liste);
            let depart = std::time::Instant::now();
            noms.sort_by(|a, b| comparer_naturel(a, b));
            depart.elapsed()
        }));
        println!("{nombre} noms : trier {trier:.2} ms ; comparer_naturel {comparer:.2} ms");
    }
}

#[test]
fn tri_dossiers_d_abord_puis_colonne() {
    let mut v = vec![
        fichier("petit.txt", 10),
        dossier("zeta"),
        fichier("gros.bin", 5000),
        dossier("alpha"),
        fichier("moyen 10.bin", 300),
        dossier("milieu"),
        fichier("moyen 2.bin", 300),
    ];
    trier(
        &mut v,
        &Tri {
            colonne: Colonne::Taille,
            croissant: false,
            dossiers_d_abord: true,
            ..Tri::default()
        },
    );
    // Dossiers en tête (par nom croissant), puis fichiers du plus gros au plus petit ;
    // à taille égale, nom croissant.
    assert_eq!(
        noms(&v),
        [
            "alpha",
            "milieu",
            "zeta",
            "gros.bin",
            "moyen 2.bin",
            "moyen 10.bin",
            "petit.txt"
        ]
    );
    trier(
        &mut v,
        &Tri {
            colonne: Colonne::Taille,
            croissant: true,
            dossiers_d_abord: true,
            ..Tri::default()
        },
    );
    assert_eq!(
        noms(&v),
        [
            "alpha",
            "milieu",
            "zeta",
            "petit.txt",
            "moyen 2.bin",
            "moyen 10.bin",
            "gros.bin"
        ]
    );
}

/// Des noms qui exercent chaque règle de l'ordre naturel.
const NOMS_VARIES: [&str; 24] = [
    "fichier 10.txt",
    "fichier 2.txt",
    "Fichier 2.TXT",
    "a01",
    "a1",
    "a001b2",
    "a1b02",
    "été.png",
    "ete2.png",
    "Été.PNG",
    "Cœur.jpg",
    "coeur.jpg",
    "😀 photo.mp4",
    "😀 photo",
    "x99999999999999999999",
    "x100000000000000000000",
    "LISEZMOI",
    "lisezmoi",
    "archive.tar.gz",
    "archive.zzz",
    "007",
    "7",
    "",
    "Kings_pn-1.png",
];

#[test]
fn le_tri_aux_cles_calculees_suit_comparer() {
    let mut entrees: Vec<Entree> = NOMS_VARIES
        .iter()
        .enumerate()
        .map(|(i, nom)| Entree {
            nom: (*nom).into(),
            est_dossier: i % 5 == 0,
            taille: (i % 3) as u64,
            modifie_ms: (i % 4) as i64,
            ..Entree::default()
        })
        .collect();
    // Des doublons, pour la stabilité.
    entrees.extend(entrees.clone());
    for colonne in [
        Colonne::Nom,
        Colonne::Modifie,
        Colonne::Type,
        Colonne::Taille,
    ] {
        for croissant in [true, false] {
            for dossiers_d_abord in [true, false] {
                let tri = Tri {
                    colonne,
                    croissant,
                    dossiers_d_abord,
                    ..Tri::default()
                };
                let mut attendu = entrees.clone();
                attendu.sort_by(|a, b| comparer(a, b, &tri));
                let mut v = entrees.clone();
                trier(&mut v, &tri);
                assert_eq!(v, attendu, "{tri:?}");
            }
        }
    }
}

#[test]
fn tri_par_type_utilise_nom_de_type() {
    let mut v = vec![
        fichier("c.mp4", 0),
        fichier("b.png", 0),
        fichier("a.gif", 0),
        fichier("z.zzz", 0),
        fichier("LISEZMOI", 0),
        dossier("d"),
    ];
    trier(
        &mut v,
        &Tri {
            colonne: Colonne::Type,
            ..Tri::default()
        },
    );
    // « Dossier » en tête, puis Fichier, Fichier ZZZ, Image GIF, Image PNG, Vidéo MP4.
    assert_eq!(
        noms(&v),
        ["d", "LISEZMOI", "z.zzz", "a.gif", "b.png", "c.mp4"]
    );
}

#[test]
fn sans_dossiers_d_abord_les_dossiers_se_melent_aux_fichiers() {
    let mut v = vec![
        fichier("b", 1),
        dossier("c"),
        fichier("a", 1),
        dossier("a2"),
    ];
    trier(
        &mut v,
        &Tri {
            colonne: Colonne::Nom,
            croissant: true,
            dossiers_d_abord: false,
            ..Tri::default()
        },
    );
    assert_eq!(noms(&v), ["a", "a2", "b", "c"]);
}

#[test]
fn tri_stable() {
    // Deux noms identiques gardent leur ordre d'origine.
    let mut w = vec![fichier("a", 3), fichier("a", 1), fichier("a", 2)];
    trier(
        &mut w,
        &Tri {
            colonne: Colonne::Modifie,
            croissant: true,
            dossiers_d_abord: false,
            ..Tri::default()
        },
    );
    assert_eq!(w.iter().map(|e| e.taille).collect::<Vec<_>>(), [3, 1, 2]);
}

#[test]
fn tri_nom_decroissant_inverse_les_noms() {
    let mut v = vec![
        fichier("b", 0),
        dossier("x"),
        fichier("c", 0),
        dossier("y"),
        fichier("a", 0),
    ];
    trier(
        &mut v,
        &Tri {
            colonne: Colonne::Nom,
            croissant: false,
            dossiers_d_abord: true,
            ..Tri::default()
        },
    );
    assert_eq!(noms(&v), ["y", "x", "c", "b", "a"]);
}

/// Les dossiers dont la taille est connue se rangent par elle ; les autres comptent pour 0.
#[test]
fn tri_taille_range_les_dossiers_mesures() {
    let mesure = |nom, taille| Entree {
        taille,
        ..dossier(nom)
    };
    let mut v = vec![
        fichier("a.txt", 70),
        mesure("petit", 10),
        dossier("inconnu"),
        mesure("gros", 900),
        fichier("b.txt", 20),
    ];
    let mut tri = Tri {
        colonne: Colonne::Taille,
        croissant: false,
        ..Tri::default()
    };
    trier(&mut v, &tri);
    assert_eq!(noms(&v), ["gros", "petit", "inconnu", "a.txt", "b.txt"]);
    tri.croissant = true;
    trier(&mut v, &tri);
    assert_eq!(noms(&v), ["inconnu", "petit", "gros", "b.txt", "a.txt"]);
}

#[test]
fn tri_taille_sans_dossiers_d_abord_est_un_ordre_total() {
    // Cycle d'un ordre non total : c (5) < a (10), a < b (nom), b < c (nom).
    let mut v = vec![fichier("a", 10), dossier("b"), fichier("c", 5)];
    trier(
        &mut v,
        &Tri {
            colonne: Colonne::Taille,
            croissant: true,
            dossiers_d_abord: false,
            ..Tri::default()
        },
    );
    // Le dossier compte pour 0 : il passe avant les deux fichiers.
    assert_eq!(noms(&v), ["b", "c", "a"]);
}

#[test]
fn fusion_d_un_lot_trie() {
    let tri = Tri::default();
    let mut liste = vec![dossier("b"), fichier("a 2", 0), fichier("c", 0)];
    let lot = vec![
        dossier("a"),
        dossier("z"),
        fichier("a 10", 0),
        fichier("d", 0),
    ];
    fusionner(&mut liste, lot, &tri);
    assert_eq!(noms(&liste), ["a", "b", "z", "a 2", "a 10", "c", "d"]);

    // Dans une liste vide, ou avec un lot vide.
    let mut vide = Vec::new();
    fusionner(&mut vide, vec![fichier("x", 0)], &tri);
    assert_eq!(noms(&vide), ["x"]);
    fusionner(&mut vide, Vec::new(), &tri);
    assert_eq!(noms(&vide), ["x"]);
}

#[test]
fn fusion_egale_au_tri_de_l_ensemble() {
    let tri = Tri {
        colonne: Colonne::Taille,
        croissant: false,
        dossiers_d_abord: true,
        ..Tri::default()
    };
    let tout: Vec<Entree> = (0..40)
        .map(|i| {
            if i % 7 == 0 {
                dossier(&format!("d{i}"))
            } else {
                fichier(&format!("f{i}"), (i * 37 % 11) as u64)
            }
        })
        .collect();
    let mut attendu = tout.clone();
    trier(&mut attendu, &tri);
    let mut liste = Vec::new();
    for morceau in tout.chunks(9) {
        let mut lot = morceau.to_vec();
        trier(&mut lot, &tri);
        fusionner(&mut liste, lot, &tri);
    }
    assert_eq!(noms(&liste), noms(&attendu));
}

#[test]
fn aucun_tri_ne_panique_sur_un_melange() {
    // Générateur congruentiel à graine fixe : pas de dépendance.
    let mut etat: u64 = 0x2545_F491_4F6C_DD1D;
    let mut suivant = || {
        etat = etat
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        etat >> 33
    };
    let extensions = ["png", "gif", "mp4", "zzz", ""];
    let entrees: Vec<Entree> = (0..200)
        .map(|i| {
            let ext = extensions[(suivant() % 5) as usize];
            let nom = format!(
                "n{}{}{}",
                suivant() % 20,
                if ext.is_empty() { "" } else { "." },
                ext
            );
            Entree {
                nom: format!("{nom}{}", i % 3).into(),
                est_dossier: suivant() % 4 == 0,
                taille: suivant() % 6,
                modifie_ms: (suivant() % 6) as i64,
                ..Entree::default()
            }
        })
        .collect();
    for colonne in [
        Colonne::Nom,
        Colonne::Modifie,
        Colonne::Type,
        Colonne::Taille,
    ] {
        for croissant in [true, false] {
            for dossiers_d_abord in [true, false] {
                let mut v = entrees.clone();
                trier(
                    &mut v,
                    &Tri {
                        colonne,
                        croissant,
                        dossiers_d_abord,
                        ..Tri::default()
                    },
                );
                assert_eq!(v.len(), 200);
            }
        }
    }
}

#[test]
fn le_groupe_passe_avant_la_colonne() {
    let par_type = |colonne, croissant, dossiers_d_abord| Tri {
        groupe: Groupement::Type,
        colonne,
        croissant,
        dossiers_d_abord,
        ..Tri::default()
    };
    let mut v = vec![
        fichier("b.zip", 1),
        fichier("a.jpg", 5),
        dossier("z"),
        fichier("b.jpg", 9),
        fichier("a.inconnu", 3),
        dossier("m"),
        fichier("c.jpg", 1),
    ];
    trier(&mut v, &par_type(Colonne::Taille, false, true));
    let attendu = ["m", "z", "b.jpg", "a.jpg", "c.jpg", "b.zip", "a.inconnu"];
    assert_eq!(noms(&v), attendu);
    // Le sens du tri ne retourne que l'intérieur des groupes.
    trier(&mut v, &par_type(Colonne::Nom, true, false));
    let attendu = ["m", "z", "a.jpg", "b.jpg", "c.jpg", "b.zip", "a.inconnu"];
    assert_eq!(noms(&v), attendu);

    // Par date, « Dossiers en premier » vaut dans chaque groupe.
    let hier = |e: Entree| Entree {
        modifie: crate::entree::DateLocale {
            annee: 2026,
            mois: 12,
            jour: 22,
            ..Default::default()
        },
        ..e
    };
    let aujourd_hui = |e: Entree| {
        let mut e = hier(e);
        e.modifie.jour = 23;
        e
    };
    let mut v = vec![
        hier(fichier("a", 0)),
        aujourd_hui(fichier("b", 0)),
        hier(dossier("c")),
        aujourd_hui(dossier("d")),
    ];
    let jour = crate::groupes::Jour {
        annee: 2026,
        mois: 12,
        jour: 23,
    };
    let mut tri = Tri {
        groupe: Groupement::Date(jour),
        ..Tri::default()
    };
    for croissant in [true, false] {
        tri.croissant = croissant;
        trier(&mut v, &tri);
        assert_eq!(noms(&v), ["d", "b", "c", "a"]);
    }
    tri = Tri {
        dossiers_d_abord: false,
        croissant: true,
        ..tri
    };
    trier(&mut v, &tri);
    assert_eq!(noms(&v), ["b", "d", "a", "c"]);
}

#[test]
fn fusionner_garde_les_groupes() {
    let extensions = ["zip", "jpg", "txt", "inconnu"];
    let tout: Vec<Entree> = (0..60)
        .map(|i| match i % 7 {
            0 => dossier(&format!("d{i}")),
            _ => fichier(&format!("f{i}.{}", extensions[i % 4]), (i * 37 % 11) as u64),
        })
        .collect();
    let tri = Tri {
        groupe: Groupement::Type,
        colonne: Colonne::Taille,
        ..Tri::default()
    };
    let mut attendu = tout.clone();
    attendu.sort_by(|a, b| comparer(a, b, &tri));
    let mut liste = Vec::new();
    for morceau in tout.chunks(9) {
        let mut lot = morceau.to_vec();
        trier(&mut lot, &tri);
        fusionner(&mut liste, lot, &tri);
    }
    assert_eq!(noms(&liste), noms(&attendu));
    let groupes = crate::groupes::groupes(&liste, &tri);
    assert_eq!(groupes.len(), 5, "un groupe par type : {groupes:?}");
}

#[test]
fn l_endroit_passe_avant_le_groupe() {
    use crate::requete::Endroit::{Dossier, SousDossiers, Technique};
    let de = |endroit, e: Entree| Entree { endroit, ..e };
    let tout = vec![
        de(Technique, dossier("a")),
        de(SousDossiers, fichier("z.jpg", 1)),
        de(Dossier, fichier("c.zip", 1)),
        de(SousDossiers, dossier("b")),
        de(Dossier, fichier("y.jpg", 9)),
        de(Technique, fichier("x.jpg", 1)),
    ];
    let cas = [
        (
            Groupement::Aucun,
            ["c.zip", "y.jpg", "b", "z.jpg", "a", "x.jpg"],
        ),
        (
            Groupement::Type,
            ["y.jpg", "c.zip", "b", "z.jpg", "a", "x.jpg"],
        ),
    ];
    for (groupe, attendu) in cas {
        let mut tri = Tri {
            par_endroit: true,
            groupe,
            ..Tri::default()
        };
        let mut v = tout.clone();
        trier(&mut v, &tri);
        assert_eq!(noms(&v), attendu, "{groupe:?}");
        // `comparer` et les clés s'accordent, et un lot se range à sa place.
        assert!(v.is_sorted_by(|a, b| comparer(a, b, &tri).is_le()));
        let mut liste = Vec::new();
        for lot in tout.chunks(2) {
            let mut lot = lot.to_vec();
            trier(&mut lot, &tri);
            fusionner(&mut liste, lot, &tri);
        }
        assert_eq!(noms(&liste), attendu, "{groupe:?}");
        tri.par_endroit = false;
        trier(&mut v, &tri);
        assert_eq!(
            noms(&v)[..2],
            ["a", "b"],
            "les dossiers d'abord : {groupe:?}"
        );
    }
}

#[test]
fn le_tri_a_plat_compare_les_noms_seuls() {
    let melees = [
        r"b\note 10.txt",
        r"z\image.png",
        r"b\note 2.txt",
        "note 3.txt",
        r"a 10\note 2.txt",
        r"a 2\note 2.txt",
    ];
    let ranger = |tri: &Tri| {
        let mut entrees: Vec<Entree> = melees.iter().map(|&nom| fichier(nom, 1)).collect();
        trier(&mut entrees, tri);
        // Par lots, la liste se range pareil.
        let mut fondues = Vec::new();
        for nom in melees {
            fusionner(&mut fondues, vec![fichier(nom, 1)], tri);
        }
        assert_eq!(noms(&fondues), noms(&entrees));
        noms(&entrees).join("|")
    };
    // Les noms d'abord, puis, à noms égaux, leurs chemins, en ordre naturel.
    assert_eq!(
        ranger(&Tri::default()),
        r"z\image.png|a 2\note 2.txt|a 10\note 2.txt|b\note 2.txt|note 3.txt|b\note 10.txt"
    );
    // La colonne s'inverse, les chemins non ; par taille, les noms puis les chemins départagent.
    assert_eq!(
        ranger(&Tri::default().par(Colonne::Nom)),
        r"b\note 10.txt|note 3.txt|a 2\note 2.txt|a 10\note 2.txt|b\note 2.txt|z\image.png"
    );
    assert_eq!(
        ranger(&Tri::default().par(Colonne::Taille)),
        ranger(&Tri::default())
    );
    // Le type d'un fichier sans extension ne vient pas du nom de son dossier.
    let mut types = vec![fichier(r"v1.2\LISEZMOI", 1), fichier("a.xyz", 1)];
    trier(&mut types, &Tri::default().par(Colonne::Type));
    assert_eq!(noms(&types), [r"v1.2\LISEZMOI", "a.xyz"]);
}

/// Déjà rangée, une liste ne se retrie pas : ses éléments égaux gardent leur ordre, et un seul mal placé, à la
/// fin, la fait ranger.
#[test]
fn une_liste_deja_rangee_garde_l_ordre_de_ses_egaux() {
    let tailles = |entrees: &[Entree]| entrees.iter().map(|e| e.taille).collect::<Vec<_>>();
    let mut rangee: Vec<Entree> = [("a", 2), ("a", 3), ("a", 1), ("b", 9), ("b", 4)]
        .map(|(nom, taille)| fichier(nom, taille))
        .into();
    trier(&mut rangee, &Tri::default());
    assert_eq!(tailles(&rangee), [2, 3, 1, 9, 4]);
    rangee.push(fichier("a", 7));
    trier(&mut rangee, &Tri::default());
    assert_eq!(tailles(&rangee), [2, 3, 1, 7, 9, 4]);
    // À l'envers, les noms s'inversent, pas les égaux.
    trier(&mut rangee, &Tri::default().par(Colonne::Nom));
    assert_eq!(tailles(&rangee), [9, 4, 2, 3, 1, 7]);
}

/// Un élément des Récents, ouvert ce jour de décembre 2026 à cette heure.
fn recent(chemin: &str, est_dossier: bool, jour: u8, heure: usize) -> Entree {
    Entree {
        nom: chemin.into(),
        est_dossier,
        // Le jour où il a changé n'y compte pas.
        modifie_ms: 5_000 - heure as i64,
        recent: Some(Box::new(Ouverture {
            depuis: 31 * 24 - (usize::from(jour) * 24 + heure),
            ouvert: DateLocale {
                annee: 2026,
                mois: 12,
                jour,
                ..DateLocale::default()
            },
            lu: true,
        })),
        ..Entree::default()
    }
}

#[test]
fn les_recents_se_rangent_par_jour_d_ouverture_fichiers_et_dossiers_meles() {
    let mut liste = vec![
        recent(r"D:\photos\a.jpg", false, 24, 3),
        recent(r"D:\photos", true, 25, 1),
        recent(r"C:\z\a.txt", false, 25, 2),
        recent(r"C:\b\c.txt", false, 25, 9),
        recent(r"C:\b\d.txt", false, 2, 9),
    ];
    let mut tri = Tri {
        groupe: Groupement::Date(Jour {
            annee: 2026,
            mois: 12,
            jour: 25,
        }),
        colonne: Colonne::Ouvert,
        croissant: false,
        dossiers_d_abord: false,
        ..Tri::default()
    };
    trier(&mut liste, &tri);
    let dans_l_ordre = [
        r"C:\b\c.txt",
        r"C:\z\a.txt",
        r"D:\photos",
        r"D:\photos\a.jpg",
        r"C:\b\d.txt",
    ];
    assert_eq!(noms(&liste), dans_l_ordre);
    let titres: Vec<_> = groupes(&liste, &tri)
        .iter()
        .map(|g| (g.titre(tri.groupe).into_owned(), g.nombre))
        .collect();
    let attendus = [("Aujourd'hui", 3), ("Hier", 1), ("Ce mois-ci", 1)];
    assert_eq!(titres, attendus.map(|(titre, n)| (titre.to_owned(), n)));
    // Par emplacement, dans chaque jour.
    (tri.colonne, tri.croissant) = (Colonne::Origine, true);
    trier(&mut liste, &tri);
    let premiers = [r"C:\b\c.txt", r"C:\z\a.txt", r"D:\photos"];
    assert_eq!(noms(&liste)[..3], premiers);
}
