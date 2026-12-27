use super::*;
use crate::etat::Etat;

fn rangee(onglets: &[&str], actif: usize) -> RangeeRetenue {
    RangeeRetenue {
        onglets: onglets.iter().map(|o| Path::new(o).into()).collect(),
        actif,
    }
}

/// Une fenêtre d'un seul panneau sur ces dossiers.
fn fenetre(onglets: &[&str]) -> FenetreRetenue {
    FenetreRetenue {
        rangees: vec![rangee(onglets, 0)],
        ..FenetreRetenue::default()
    }
}

fn place(x: i32) -> PlaceRetenue {
    PlaceRetenue {
        ecran: r"\\.\DISPLAY1".into(),
        largeur_ecran: 1920,
        hauteur_ecran: 1080,
        x,
        y: 60,
        largeur: 1200,
        hauteur: 800,
        agrandie: false,
        dpi: 96,
    }
}

/// Un état avec deux places et l'aperçu fermé.
fn etat(session: Option<Session>) -> Etat {
    Etat {
        places: vec![place(100), place(200)],
        apercu_ferme: true,
        session,
        ..Etat::default()
    }
}

fn dossiers(session: &Session) -> Vec<Vec<PathBuf>> {
    let de = |f: &FenetreRetenue| {
        let onglets = f.rangees.iter().flat_map(|r| &r.onglets);
        onglets.filter_map(OngletRetenu::dossier).collect()
    };
    session.fenetres.iter().map(de).collect()
}

#[test]
fn la_session_fait_l_aller_retour() {
    // Une moitié de paire isolée : Windows la permet dans un nom.
    let mut unites: Vec<u16> = r"C:\Essai\nom ".encode_utf16().collect();
    unites.push(0xD83D);
    let hors_unicode = PathBuf::from(OsString::from_wide(&unites));
    let chemins = [
        PathBuf::from(r"E:\Été 2026"),
        PathBuf::from(r"\\serveur\partage"),
        hors_unicode,
    ];
    let session = Session {
        fenetres: vec![
            FenetreRetenue {
                place: Some(place(300)),
                double: true,
                second_actif: true,
                force: Some(Arrangement::Empiles),
                rangees: vec![
                    RangeeRetenue {
                        onglets: chemins.iter().map(|c| c.as_path().into()).collect(),
                        actif: 2,
                    },
                    rangee(&[r"C:\"], 0),
                ],
            },
            fenetre(&[r"D:\"]),
        ],
    };
    let etat = etat(Some(session.clone()));
    let texte = serde_json::to_string_pretty(&etat).unwrap();
    assert!(texte.contains(r#""\\\\serveur\\partage""#), "{texte}");
    let lu: Etat = serde_json::from_str(&texte).unwrap();
    assert_eq!(lu, etat);
    let premiere = &lu.session.unwrap().fenetres[0].rangees[0];
    let relus = premiere.onglets.iter().filter_map(OngletRetenu::dossier);
    assert!(relus.eq(chemins), "un nom hors de l'Unicode revient intact");
}

/// L'onglet d'une page fait l'aller-retour à côté des autres, n'est pas un chemin relatif à écarter, et ne
/// suit aucun déplacement ; une session d'avant les pages se lit et se récrit au caractère près.
#[test]
fn une_page_a_son_onglet_dans_la_session() {
    let page = |id: IdPage| OngletRetenu::Page { page: id };
    let avec = |onglets: Vec<OngletRetenu>| Session {
        fenetres: vec![FenetreRetenue {
            rangees: vec![RangeeRetenue { onglets, actif: 1 }],
            ..FenetreRetenue::default()
        }],
    };
    let mut session = avec(vec![Path::new(r"C:\").into(), page(IdPage::jeux())]);
    let texte = serde_json::to_string(&session).unwrap();
    assert!(
        texte.contains(r#""onglets":["C:\\",{"page":"jeux"}]"#),
        "{texte}"
    );
    let champ = |texte: &str| lire(serde_json::from_str(texte).unwrap()).unwrap();
    assert_eq!(champ(&texte).as_ref(), Some(&session));
    let tout = Deplacements::de(vec![(PathBuf::new(), r"D:\z".into())]);
    assert!(!session.chemins_deplaces(&tout));

    let seules = [IdPage::jeux(), IdPage::projets(), IdPage::jeux()];
    let mut fenetres = Session::default();
    for id in seules {
        let une = avec(vec![Path::new(r"C:\").into(), page(id)]);
        fenetres.fenetres.extend(une.fenetres);
    }
    let gardees = fenetres.clone().nettoyer().fenetres;
    assert_eq!(
        gardees,
        fenetres.fenetres[1..],
        "une même page est un double"
    );

    let avant = r#"{"fenetres":[{"place":null,"double":false,"second_actif":false,"force":null,"rangees":[{"onglets":["C:\\",[68,58,92,55357]],"actif":1}]}]}"#;
    assert_eq!(serde_json::to_string(&champ(avant)).unwrap(), avant);
}

/// Un onglet distant fait l'aller-retour, à côté des autres ; aucun déplacement sur ce PC ne le touche, et le même lieu
/// dans deux fenêtres est un double.
#[test]
fn la_session_garde_un_onglet_distant() {
    let distant = |chemin: &str| OngletRetenu::Ailleurs {
        ailleurs: serde_json::from_value(serde_json::json!({
            "serveur": "alpha", "chemin": chemin
        }))
        .unwrap(),
    };
    let avec = |onglets: Vec<OngletRetenu>| FenetreRetenue {
        rangees: vec![RangeeRetenue { onglets, actif: 1 }],
        ..FenetreRetenue::default()
    };
    let mut session = Session {
        fenetres: vec![
            avec(vec![Path::new(r"C:\").into(), distant("/srv/A")]),
            avec(vec![Path::new(r"C:\").into(), distant("/srv/a")]),
        ],
    };
    let texte = serde_json::to_string(&session).unwrap();
    let ecrit = r#""onglets":["C:\\",{"ailleurs":{"serveur":"alpha","chemin":"/srv/A"}}]"#;
    assert!(texte.contains(ecrit), "{texte}");
    let lu = lire(serde_json::from_str(&texte).unwrap()).unwrap();
    assert!(lu.as_ref() == Some(&session), "gardé, et la casse compte");
    let tout = Deplacements::de(vec![
        (PathBuf::new(), r"D:\z".into()),
        (r"\srv".into(), r"D:\z".into()),
    ]);
    assert!(!session.chemins_deplaces(&tout));

    let doubles = Session {
        fenetres: vec![session.fenetres[0].clone(); 2],
    };
    assert_eq!(doubles.nettoyer().fenetres.len(), 1);
}

/// Ce qu'un Récif d'avant les lieux distants a écrit se lit et se récrit au caractère près.
#[test]
fn une_session_d_avant_se_relit() {
    let avant = r#"{"fenetres":[{"place":null,"double":false,"second_actif":false,"force":null,"rangees":[{"onglets":["C:\\",{"page":"jeux"},"\\\\serveur\\partage",[68,58,92,55357]],"actif":2}]}]}"#;
    let lue = lire(serde_json::from_str(avant).unwrap()).unwrap().unwrap();
    assert_eq!(serde_json::to_string(&lue).unwrap(), avant);
    let onglets = &lue.fenetres[0].rangees[0].onglets;
    let distants = |onglet: &&OngletRetenu| matches!(onglet, OngletRetenu::Ailleurs { .. });
    assert_eq!(onglets.iter().filter(distants).count(), 0);
}

/// La corbeille s'écrit dans la forme du plan 7, celle d'une page : ce Récif-là lit la session entière, et y
/// voit une page qu'il ne connaît pas.
#[test]
fn la_corbeille_garde_la_forme_du_plan_7() {
    /// Les types du plan 7, figés : son identifiant de page est un texte quelconque.
    #[derive(Debug, PartialEq, Deserialize)]
    #[serde(untagged)]
    enum Onglet {
        Page { page: String },
        Dossier(String),
    }
    #[derive(Debug, Deserialize)]
    struct Rangee {
        onglets: Vec<Onglet>,
        actif: usize,
    }
    #[derive(Debug, Deserialize)]
    struct Fenetre {
        rangees: Vec<Rangee>,
    }
    #[derive(Debug, Deserialize)]
    struct DuPlan7 {
        fenetres: Vec<Fenetre>,
    }
    let mut ecrite = fenetre(&[r"C:\", r"D:\a"]);
    let page = IdPage::corbeille();
    (ecrite.rangees[0].onglets).insert(1, OngletRetenu::Page { page });
    ecrite.rangees[0].actif = 1;
    let session = Session {
        fenetres: vec![ecrite],
    };
    let texte = serde_json::to_string(&session).unwrap();
    let lue: DuPlan7 = serde_json::from_str(&texte).unwrap();
    let rangee = &lue.fenetres[0].rangees[0];
    let dossier = |nom: &str| Onglet::Dossier(nom.to_owned());
    let page = "corbeille".to_owned();
    let attendus = [dossier(r"C:\"), Onglet::Page { page }, dossier(r"D:\a")];
    assert_eq!((&rangee.onglets[..], rangee.actif), (&attendus[..], 1));
}

/// Ce que le Récif du plan 3 écrit, au caractère près.
const ETAT_DU_PLAN_3: &str = r#"{
  "places": [
    {
      "ecran": "\\\\.\\DISPLAY4",
      "largeur_ecran": 1920,
      "hauteur_ecran": 1080,
      "x": 240,
      "y": 160,
      "largeur": 1440,
      "hauteur": 780,
      "agrandie": true
    }
  ],
  "apercu_ferme": true
}"#;

#[test]
fn un_etat_du_plan_3_se_lit() {
    let lu: Etat = serde_json::from_str(ETAT_DU_PLAN_3).unwrap();
    let attendue = PlaceRetenue {
        ecran: r"\\.\DISPLAY4".into(),
        largeur_ecran: 1920,
        hauteur_ecran: 1080,
        x: 240,
        y: 160,
        largeur: 1440,
        hauteur: 780,
        agrandie: true,
        dpi: 0,
    };
    assert_eq!(lu.places, [attendue]);
    assert!(lu.apercu_ferme);
    assert_eq!(lu.session, None);
}

/// L'état tel que le plan 3 le connaît (commit 078c894).
mod plan_3 {
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(default)]
    pub struct Etat {
        pub places: Vec<PlaceRetenue>,
        pub apercu_ferme: bool,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    pub struct PlaceRetenue {
        pub ecran: String,
        pub largeur_ecran: i32,
        pub hauteur_ecran: i32,
        pub x: i32,
        pub y: i32,
        pub largeur: i32,
        pub hauteur: i32,
        pub agrandie: bool,
    }
}

#[test]
fn le_plan_3_lit_notre_etat() {
    let session = Session {
        fenetres: vec![fenetre(&[r"D:\"])],
    };
    let texte = serde_json::to_string_pretty(&etat(Some(session))).unwrap();
    let lu: plan_3::Etat = serde_json::from_str(&texte).unwrap();
    assert!(lu.apercu_ferme);
    let places: Vec<_> = lu
        .places
        .iter()
        .map(|p| (p.ecran.as_str(), p.x, p.largeur, p.agrandie))
        .collect();
    let ecran = r"\\.\DISPLAY1";
    assert_eq!(
        places,
        [(ecran, 100, 1200, false), (ecran, 200, 1200, false)]
    );
    // Et ce qu'il récrit se relit ici : seules la session et l'échelle y ont disparu.
    let recrit = serde_json::to_string_pretty(&lu).unwrap();
    let relu: Etat = serde_json::from_str(&recrit).unwrap();
    assert_eq!(relu.session, None);
    let xs: Vec<_> = relu.places.iter().map(|p| (p.x, p.dpi)).collect();
    assert_eq!(xs, [(100, 0), (200, 0)]);
}

/// Un onglet d'une forme venue d'une version suivante se perd seul, et celui qui se montrait se montre encore (R3118).
#[test]
fn un_onglet_inconnu_ne_perd_que_lui() {
    let inconnu = r#"{ "demain": { "a": [1] } }"#;
    let ailleurs = r#"{ "ailleurs": { "nuage": "x", "chemin": "/" } }"#;
    let onglets = format!(r#"[{inconnu}, "C:\\", {ailleurs}, 3, "D:\\", {inconnu}]"#);
    // Le rang de celui qui se montre, puis celui de l'onglet qui se montre à la relecture.
    for (actif, relu) in [(0, 0), (1, 0), (3, 1), (4, 1), (5, 1)] {
        let texte = format!(
            r#"{{ "fenetres": [{{ "rangees": [{{ "onglets": {onglets}, "actif": {actif} }}] }}] }}"#
        );
        let lue = lire(serde_json::from_str(&texte).unwrap()).unwrap();
        let attendue = Session {
            fenetres: vec![FenetreRetenue {
                rangees: vec![rangee(&[r"C:\", r"D:\"], relu)],
                ..FenetreRetenue::default()
            }],
        };
        assert_eq!(lue, Some(attendue), "{actif}");
    }
    let seul = format!(r#"{{ "fenetres": [{{ "rangees": [{{ "onglets": [{inconnu}] }}] }}] }}"#);
    assert_eq!(lire(serde_json::from_str(&seul).unwrap()).unwrap(), None);
}

#[test]
fn une_session_illisible_ne_perd_que_la_session() {
    let bonne = serde_json::to_value(etat(None)).unwrap();
    for session in [
        "12",
        r#""texte""#,
        "[1, 2]",
        "null",
        r#"{ "fenetres": 3 }"#,
        r#"{ "fenetres": [{ "rangees": [{ "onglets": 7 }] }] }"#,
        r#"{ "fenetres": [{ "rangees": [{ "onglets": ["C:\\"], "actif": -1 }] }] }"#,
        r#"{ "fenetres": [{ "place": { "x": 1 }, "rangees": [{ "onglets": ["C:\\"] }] }] }"#,
        r#"{ "fenetres": [{ "force": "EnBiais", "rangees": [{ "onglets": ["C:\\"] }] }] }"#,
    ] {
        let mut valeur = bonne.clone();
        valeur["session"] = serde_json::from_str(session).unwrap();
        let lu = serde_json::from_str::<Etat>(&valeur.to_string());
        let attendu = Etat {
            session_illisible: session != "null",
            ..etat(None)
        };
        assert_eq!(lu.ok(), Some(attendu), "{session}");
    }
    // Un champ qu'un Récif plus récent y ajouterait ne la perd pas.
    let mut valeur = bonne;
    valeur["session"] = serde_json::from_str(
        r#"{ "neuf": 1, "fenetres": [{ "neuf": 2, "rangees": [{ "onglets": ["C:\\"] }] }] }"#,
    )
    .unwrap();
    let lu: Etat = serde_json::from_str(&valeur.to_string()).unwrap();
    let attendue = Session {
        fenetres: vec![fenetre(&[r"C:\"])],
    };
    assert_eq!(lu, etat(Some(attendue)));
}

#[test]
fn nettoyer_ramene_l_actif_et_retire_le_vide() {
    let nettoyee = |fenetre: FenetreRetenue| {
        let session = Session {
            fenetres: vec![fenetre],
        };
        session.nettoyer().fenetres
    };
    let double = |rangees: Vec<RangeeRetenue>| FenetreRetenue {
        double: true,
        second_actif: true,
        rangees,
        ..FenetreRetenue::default()
    };
    // Un actif trop grand revient au dernier ; un chemin relatif s'en va, l'actif suit son onglet.
    let lue = nettoyee(double(vec![
        rangee(&[r"C:\", r"D:\"], 9),
        rangee(&["relatif", r"C:sans racine", r"E:\", "", r"F:\"], 4),
        rangee(&[r"G:\"], 0),
    ]));
    let attendue = double(vec![
        rangee(&[r"C:\", r"D:\"], 1),
        rangee(&[r"E:\", r"F:\"], 1),
    ]);
    assert_eq!(lue, [attendue], "et deux rangées au plus");
    // Le montré était relatif : un onglet reste montré.
    let lue = nettoyee(fenetre_montrant(&[r"C:\", "relatif"], 1));
    assert_eq!(lue, [fenetre(&[r"C:\"])]);
    // Une rangée vide n'est plus là : l'autre est seule, donc active.
    for rangees in [
        vec![rangee(&["relatif"], 0), rangee(&[r"C:\"], 0)],
        vec![rangee(&[r"C:\"], 0), rangee(&[], 0)],
    ] {
        assert_eq!(nettoyee(double(rangees)), [fenetre(&[r"C:\"])]);
    }
    // Un second panneau refermé garde ses onglets, et n'est pas l'actif.
    let referme = FenetreRetenue {
        second_actif: true,
        rangees: vec![rangee(&[r"C:\"], 0), rangee(&[r"D:\"], 0)],
        ..FenetreRetenue::default()
    };
    let attendue = FenetreRetenue {
        second_actif: false,
        ..referme.clone()
    };
    assert_eq!(nettoyee(referme), [attendue]);
    // Rien n'y reste : la fenêtre s'en va.
    assert!(nettoyee(double(vec![rangee(&[], 0), rangee(&["x"], 0)])).is_empty());
    assert!(nettoyee(FenetreRetenue::default()).is_empty());
}

#[test]
fn les_onglets_suivent_les_deplacements() {
    let lot = |paires: &[(&str, &str)]| -> Vec<(PathBuf, PathBuf)> {
        paires.iter().map(|(a, n)| (a.into(), n.into())).collect()
    };
    let depart = Session {
        fenetres: vec![
            FenetreRetenue {
                double: true,
                rangees: vec![
                    rangee(&[r"D:\a", r"d:\A\b", r"D:\ab"], 1),
                    rangee(&[r"D:\", r"\\?\D:\a\c"], 1),
                ],
                ..FenetreRetenue::default()
            },
            fenetre(&[r"E:\a"]),
        ],
    };
    let mut session = depart.clone();
    assert!(session.chemins_deplaces(&Deplacements::de(lot(&[
        (r"D:\a", r"E:\a"),
        (r"E:\A", r"D:\a")
    ]))));
    // Échangés ensemble : chacun suit une fois.
    let attendus: [&[&str]; 2] = [
        &[r"E:\a", r"E:\a\b", r"D:\ab", r"D:\", r"E:\a\c"],
        &[r"D:\a"],
    ];
    let attendus = attendus.map(|f| f.iter().map(PathBuf::from).collect::<Vec<_>>());
    assert_eq!(dossiers(&session), attendus);
    let montres = |s: &Session| -> Vec<usize> {
        let rangees = s.fenetres.iter().flat_map(|f| &f.rangees);
        rangees.map(|r| r.actif).collect()
    };
    assert_eq!(montres(&session), montres(&depart));

    // Rien de tout cela n'est à elle ; la casse seule d'un nom, si.
    let mut session = depart.clone();
    assert!(!session.chemins_deplaces(&Deplacements::de(lot(&[
        (r"D:\a\x", r"D:\z"),
        (r"E:\a", r"E:\a")
    ]))));
    assert_eq!(session, depart);
    assert!(session.chemins_deplaces(&Deplacements::de(lot(&[(r"E:\a", r"E:\A")]))));
    assert_eq!(dossiers(&session)[1], [PathBuf::from(r"E:\A")]);
}

fn fenetre_montrant(onglets: &[&str], actif: usize) -> FenetreRetenue {
    FenetreRetenue {
        rangees: vec![rangee(onglets, actif)],
        ..FenetreRetenue::default()
    }
}

#[test]
fn l_attente_perd_ses_doubles_et_garde_les_huit_dernieres() {
    let en_a = |x: i32, onglets: &[&str]| FenetreRetenue {
        place: Some(place(x)),
        ..fenetre(onglets)
    };
    // Le double le plus récent reste, à sa place dans l'ordre, où que soient les deux fenêtres ;
    // la casse ne compte pas.
    let session = Session {
        fenetres: vec![
            en_a(1, &[r"C:\Images"]),
            en_a(2, &[r"D:\"]),
            en_a(3, &[r"c:\images"]),
        ],
    };
    let attendue = [en_a(2, &[r"D:\"]), en_a(3, &[r"c:\images"])];
    assert_eq!(session.nettoyer().fenetres, attendue);
    // Ni l'ordre des onglets, ni leur côté, ni un panneau de plus ne sont des doubles.
    let double = |double, rangees| FenetreRetenue {
        double,
        rangees,
        ..FenetreRetenue::default()
    };
    let deux = || vec![rangee(&[r"C:\"], 0), rangee(&[r"D:\"], 0)];
    let differentes = Session {
        fenetres: vec![
            fenetre(&[r"C:\"]),
            fenetre(&[r"C:\", r"D:\"]),
            fenetre(&[r"D:\", r"C:\"]),
            double(true, deux()),
            double(false, deux()),
        ],
    };
    assert_eq!(differentes.clone().nettoyer(), differentes);
    // Au-delà de huit, les plus anciennes partent.
    let noms: Vec<String> = (0..11).map(|i| format!(r"C:\{i}")).collect();
    let session = Session {
        fenetres: noms.iter().map(|n| fenetre(&[n])).collect(),
    };
    let gardees = dossiers(&session.nettoyer());
    let attendues: Vec<Vec<PathBuf>> = noms[3..].iter().map(|n| vec![n.into()]).collect();
    assert_eq!(gardees, attendues);
    assert_eq!(gardees.len(), FENETRES_EN_ATTENTE);
}

#[test]
fn une_rangee_demesuree_garde_l_onglet_montre() {
    let noms: Vec<String> = (0..1000).map(|i| format!(r"C:\{i}")).collect();
    let noms: Vec<&str> = noms.iter().map(String::as_str).collect();
    for (montre, premier, actif) in [(3, 3, 0), (500, 500, 0), (999, 800, 199)] {
        let session = Session {
            fenetres: vec![fenetre_montrant(&noms, montre)],
        };
        let rangee = session.nettoyer().fenetres.remove(0).rangees.remove(0);
        assert_eq!(rangee.onglets.len(), ONGLETS_MAX);
        assert_eq!(rangee.onglets[0], Path::new(noms[premier]).into());
        assert_eq!(rangee.actif, actif);
    }
}
