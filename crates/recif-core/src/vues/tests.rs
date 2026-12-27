use serde_json::{Value, json};

use super::*;
use crate::etat::Etat;
use crate::groupes::{Groupement, Jour};
use crate::tri::Colonne;

/// La liste compacte, par date décroissante.
fn regle() -> Affichage {
    Affichage {
        vue: Vue {
            genre: GenreVue::Compacte,
            ..Vue::default()
        },
        tri: Tri {
            colonne: Colonne::Modifie,
            croissant: false,
            ..Tri::default()
        },
    }
}

fn miniatures(mini: u16) -> Affichage {
    Affichage {
        vue: Vue {
            genre: GenreVue::Miniatures,
            mini,
        },
        tri: Tri::default(),
    }
}

fn dossier(n: usize) -> PathBuf {
    PathBuf::from(format!(r"D:\essai\{n}"))
}

#[test]
fn un_dossier_ne_retient_pas_un_tri_de_la_corbeille() {
    for colonne in [Colonne::Origine, Colonne::Supprime, Colonne::Ouvert] {
        let mut affichage = regle();
        affichage.tri.colonne = colonne;
        let mut vues = VuesRetenues::default();
        vues.retenir(&dossier(1), &affichage);
        let relues = etat_lu(serde_json::to_value(&vues).unwrap()).vues;
        assert_eq!(relues.de(&dossier(1)).tri.colonne, Colonne::Nom);
    }
}

/// Les dossiers qui s'écrivent, du plus récent au plus ancien.
fn ecrits(vues: &VuesRetenues) -> Vec<String> {
    let Value::Array(liste) = serde_json::to_value(vues).unwrap() else {
        panic!("une liste");
    };
    (liste.iter())
        .map(|v| v["dossier"].as_str().unwrap().to_owned())
        .collect()
}

fn etat_lu(vues: Value) -> Etat {
    serde_json::from_str(&json!({ "vues": vues }).to_string()).unwrap()
}

#[test]
fn un_dossier_jamais_regle_prend_le_defaut() {
    let mut vues = VuesRetenues::default();
    let defaut = vues.ouvrir(Path::new(r"D:\essai"));
    assert_eq!(defaut, Affichage::default());
    assert_eq!(
        (defaut.vue.genre, defaut.vue.mini),
        (GenreVue::Details, 132)
    );
    assert_eq!(defaut.tri, Tri::default());
    assert!(vues.est_vide(), "ouvrir ne retient rien");
    assert!(vues.retenir(Path::new(r"D:\essai"), &regle()));
    assert_eq!(vues.de(Path::new(r"D:\essai")), regle());
    // Ni son parent, ni ses sous-dossiers.
    for autre in [r"D:\", r"D:\essai\a", r"D:\essais"] {
        assert_eq!(vues.de(Path::new(autre)), Affichage::default(), "{autre}");
    }
}

#[test]
fn jamais_regle_suit_le_defaut() {
    let mut vues = VuesRetenues::default();
    let (a, b, c) = (dossier(1), dossier(2), dossier(3));
    vues.retenir(&a, &regle());
    vues.poser_le_defaut(miniatures(180));
    assert_eq!(vues.de(&b), miniatures(180));
    assert_eq!(vues.ouvrir(&b), miniatures(180));
    assert_eq!(vues.de(&a), regle(), "réglé, il garde sa vue");
    // Montré ainsi sans l'avoir choisi, il n'est pas réglé.
    assert!(!vues.retenir(&c, &miniatures(180)));
    assert_eq!(ecrits(&vues), [r"D:\essai\1"]);
    vues.poser_le_defaut(Affichage::default());
    for dossier in [&b, &c] {
        assert_eq!(vues.de(dossier), Affichage::default());
    }
}

/// Que le défaut soit Détails à ce moment-là, ou non.
#[test]
fn remis_en_details_expres_reste_en_details() {
    let details = Affichage::default();
    for (defaut, ensuite) in [
        (miniatures(180), regle()),
        (Affichage::default(), miniatures(180)),
    ] {
        let mut vues = VuesRetenues::default();
        vues.poser_le_defaut(defaut);
        assert!(vues.retenir(&dossier(1), &regle()));
        assert!(vues.retenir(&dossier(1), &details));
        assert!(!vues.retenir(&dossier(1), &details), "rien de neuf");
        vues.poser_le_defaut(ensuite);
        assert_eq!(vues.de(&dossier(1)), details);
        // Et d'un lancement à l'autre.
        let mut relues = etat_lu(serde_json::to_value(&vues).unwrap()).vues;
        relues.poser_le_defaut(ensuite);
        assert_eq!(relues.de(&dossier(1)), details);
    }
}

/// Celui de la version d'avant n'écrivait que ce qui n'était pas d'origine : cela veut toujours dire la même chose.
#[test]
fn un_etat_d_avant_garde_ses_vues() {
    let mut vues = etat_lu(json!([
        { "dossier": r"D:\a", "genre": "miniatures" },
        { "dossier": r"D:\b", "colonne": "taille", "decroissant": true },
    ]))
    .vues;
    vues.poser_le_defaut(Affichage {
        tri: regle().tri,
        ..miniatures(200)
    });
    assert_eq!(vues.de(Path::new(r"D:\a")), miniatures(MINI_AU_DEPART));
    let b = vues.de(Path::new(r"D:\b"));
    assert_eq!((b.vue, b.tri.colonne), (Vue::default(), Colonne::Taille));
    assert!(!b.tri.croissant);
}

#[test]
fn cinq_cents_dossiers_et_le_plus_ancien_part() {
    let mut vues = VuesRetenues::default();
    for n in 0..500 {
        vues.retenir(&dossier(n), &regle());
    }
    // Rouvert, le premier redevient le plus récent : c'est le deuxième qui part.
    assert_eq!(vues.ouvrir(&dossier(0)), regle());
    vues.retenir(&dossier(500), &regle());
    let ecrits = ecrits(&vues);
    assert_eq!(ecrits.len(), 500);
    assert_eq!(ecrits[..2], [r"D:\essai\500", r"D:\essai\0"]);
    assert_eq!(vues.de(&dossier(1)), Affichage::default());
    assert_eq!(vues.de(&dossier(2)), regle());
    // Regarder sans ouvrir ne rajeunit rien.
    vues.retenir(&dossier(501), &regle());
    assert_eq!(vues.de(&dossier(2)), Affichage::default());
}

#[test]
fn la_casse_ne_fait_pas_deux_dossiers() {
    let mut vues = VuesRetenues::default();
    vues.retenir(Path::new(r"D:\Été\Photos"), &regle());
    assert_eq!(vues.de(Path::new(r"d:\été\PHOTOS\")), regle());
    vues.retenir(Path::new(r"\\?\D:\ÉTÉ\photos"), &miniatures(96));
    assert_eq!(ecrits(&vues).len(), 1);
    assert_eq!(vues.de(Path::new(r"D:\Été\Photos")), miniatures(96));
    // Un accent en fait deux, comme pour Windows.
    assert_eq!(vues.de(Path::new(r"D:\Ete\Photos")), Affichage::default());
}

#[test]
fn les_vues_suivent_un_dossier_renomme() {
    let mut vues = VuesRetenues::default();
    let chemin = PathBuf::from;
    vues.retenir(Path::new(r"D:\a"), &regle());
    vues.retenir(Path::new(r"D:\a\b"), &miniatures(200));
    vues.retenir(Path::new(r"D:\ab"), &miniatures(100));
    assert!(vues.chemins_deplaces(&[(chemin(r"D:\A"), chemin(r"D:\z"))]));
    assert_eq!(vues.de(Path::new(r"D:\z")), regle());
    assert_eq!(vues.de(Path::new(r"D:\z\b")), miniatures(200));
    assert_eq!(vues.de(Path::new(r"D:\ab")), miniatures(100));
    assert_eq!(vues.de(Path::new(r"D:\a")), Affichage::default());
    assert!(!vues.chemins_deplaces(&[(chemin(r"D:\a"), chemin(r"D:\y"))]));
    // Il prend la place d'un dossier parti, dont l'affichage ne vaut plus.
    assert!(vues.chemins_deplaces(&[(chemin(r"D:\z\b"), chemin(r"D:\ab"))]));
    assert_eq!(vues.de(Path::new(r"D:\ab")), miniatures(200));
    assert_eq!(ecrits(&vues).len(), 2);
    // Deux déplacements de suite, le second du dossier que le premier a posé.
    let suite = [(r"D:\z", r"E:\n\z"), (r"E:\n", r"E:\m")].map(|(a, b)| (chemin(a), chemin(b)));
    assert!(vues.chemins_deplaces(&suite));
    assert_eq!(vues.de(Path::new(r"E:\m\z")), regle());
}

/// Un lot échange les noms de deux dossiers, ou les décale : chacun garde son affichage.
#[test]
fn les_vues_suivent_un_lot_d_un_bloc() {
    let mut vues = VuesRetenues::default();
    vues.retenir(Path::new(r"D:\a"), &regle());
    vues.retenir(Path::new(r"D:\b"), &miniatures(200));
    vues.retenir(Path::new(r"D:\c"), &miniatures(100));
    let lot = |paires: &[(&str, &str)]| -> Vec<(PathBuf, PathBuf)> {
        paires.iter().map(|(a, n)| (a.into(), n.into())).collect()
    };
    let echange = lot(&[(r"D:\a", r"D:\b"), (r"D:\b", r"D:\a")]);
    assert!(vues.deplaces_ensemble(&Deplacements::de(echange)));
    assert_eq!(vues.de(Path::new(r"D:\a")), miniatures(200));
    assert_eq!(vues.de(Path::new(r"D:\b")), regle());
    // « c » n'a pas bougé : celui qui arrive à sa place y amène le sien.
    let chaine = lot(&[(r"D:\a", r"D:\b"), (r"D:\b", r"D:\C")]);
    assert!(vues.deplaces_ensemble(&Deplacements::de(chaine)));
    assert_eq!(vues.de(Path::new(r"D:\b")), miniatures(200));
    assert_eq!(vues.de(Path::new(r"D:\c")), regle());
    assert_eq!(ecrits(&vues).len(), 2);
    let ailleurs = lot(&[(r"D:\x", r"D:\b")]);
    assert!(!vues.deplaces_ensemble(&Deplacements::de(ailleurs)));
}

#[test]
fn une_vue_illisible_ne_perd_qu_elle() {
    let etat = etat_lu(json!([
        { "dossier": r"D:\a", "genre": "miniatures", "mini": 180,
          "colonne": "modifie", "decroissant": true },
        { "dossier": r"D:\b", "genre": "en 3D" },
        { "dossier": 12, "genre": "compacte" },
        { "genre": "compacte" },
        "rien",
        { "dossier": r"D:\c", "genre": "compacte", "colonne": "couleur" },
        { "dossier": r"relatif\d", "genre": "compacte" },
        { "dossier": r"D:\e", "genre": "details" },
        { "dossier": r"D:\A", "genre": "compacte" },
        { "dossier": r"D:\f", "genre": "miniatures", "mini": 4000 },
        { "dossier": r"D:\g", "genre": "compacte", "avenir": true },
    ]));
    // `D:\A` est un doublon : il ne se compte pas.
    assert_eq!(etat.vues_illisibles, 6);
    let vues = etat.vues;
    assert_eq!(ecrits(&vues), [r"D:\a", r"D:\e", r"D:\f", r"D:\g"]);
    let a = vues.de(Path::new(r"D:\a"));
    assert_eq!(a.vue, miniatures(180).vue);
    assert_eq!(a.tri, regle().tri);
    assert_eq!(vues.de(Path::new(r"D:\f")), miniatures(260));
    // Tout le champ illisible : le reste de l'état tient.
    let etat: Etat = serde_json::from_str(r#"{ "vues": 3, "apercu_ferme": true }"#).unwrap();
    assert!(etat.apercu_ferme && etat.vues.est_vide());
    assert_eq!(etat.vues_illisibles, 1);
}

#[test]
fn chaque_champ_s_ecrit_s_il_n_est_pas_au_defaut() {
    let mut vues = VuesRetenues::default();
    vues.retenir(Path::new(r"D:\a"), &regle());
    let mut b = miniatures(180);
    b.tri.colonne = Colonne::Taille;
    vues.retenir(Path::new(r"D:\b"), &b);
    let etat = Etat {
        vues,
        ..Etat::default()
    };
    let ecrit = serde_json::to_value(&etat).unwrap();
    let attendu = json!([
        { "dossier": r"D:\b", "genre": "miniatures", "mini": 180, "colonne": "taille" },
        { "dossier": r"D:\a", "genre": "compacte", "colonne": "modifie", "decroissant": true },
    ]);
    assert_eq!(ecrit["vues"], attendu);
    assert_eq!(serde_json::from_value::<Etat>(ecrit).unwrap(), etat);
    // Sans rien à retenir, le champ n'est pas là.
    let vide = serde_json::to_value(Etat::default()).unwrap();
    assert_eq!(vide.get("vues"), None);
}

#[test]
fn l_etat_du_plan_4_se_lit_encore() {
    let etat: Etat = serde_json::from_value(json!({
        "places": [],
        "apercu_ferme": true,
        "session": { "fenetres": [
            { "rangees": [{ "onglets": [r"D:\a", r"D:\b"], "actif": 1 }] }
        ] },
    }))
    .unwrap();
    assert!(etat.apercu_ferme && etat.vues.est_vide());
    assert_eq!(etat.session.unwrap().fenetres[0].rangees[0].actif, 1);
}

#[test]
fn le_groupe_se_retient_sans_son_jour() {
    let par_date = |jour| Affichage {
        tri: Tri {
            groupe: Groupement::Date(Jour {
                annee: 2026,
                mois: 12,
                jour,
            }),
            ..Tri::default()
        },
        ..Affichage::default()
    };
    let sans_jour = Groupement::Date(Jour::default());
    let mut vues = VuesRetenues::default();
    assert!(vues.retenir(&dossier(1), &par_date(23)));
    assert_eq!(vues.de(&dossier(1)).tri.groupe, sans_jour);
    // Un autre jour n'est pas un autre réglage : rien à réécrire.
    assert!(!vues.retenir(&dossier(1), &par_date(24)));
    let melanges = Affichage {
        tri: Tri {
            groupe: Groupement::Type,
            dossiers_d_abord: false,
            ..Tri::default()
        },
        ..Affichage::default()
    };
    vues.retenir(&dossier(2), &melanges);
    let ecrit = json!([
        { "dossier": r"D:\essai\2", "groupe": "type", "dossiers_melanges": true },
        { "dossier": r"D:\essai\1", "groupe": "date" },
    ]);
    assert_eq!(serde_json::to_value(&vues).unwrap(), ecrit);
    let relues = etat_lu(ecrit).vues;
    assert_eq!(relues, vues);
    assert_eq!(relues.de(&dossier(2)), melanges);
}
