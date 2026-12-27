//! Les essais de la lecture des scénarios.

use std::path::Path;

use recif_core::entree::attr;
use recif_core::extraction::Mot;
use recif_core::magasins::releve::Releve;
use recif_core::magasins::{Magasin, Presence};
use recif_core::pages::Pages;
use slint::platform::Key;

use super::touches::texte_de_touche;
use super::*;
use crate::exterieur::{Corbeille, FausseCorbeille};
use crate::maj::{Etat, Vue};
use crate::navigation::decrit::Depart;
use recif_core::depot::Touches;

fn gestes(toml: &str) -> Result<Vec<Geste>, String> {
    Scenario::lire(&format!("largeur = 640\nhauteur = 400\ngestes = [{toml}]")).map(|s| s.gestes)
}

fn geste(toml: &str) -> Geste {
    let mut lus = gestes(toml).unwrap_or_else(|e| panic!("{toml} : {e}"));
    assert_eq!(lus.len(), 1);
    lus.remove(0)
}

#[test]
fn la_mise_a_jour_se_pose_sans_rien_chercher() {
    let lire = |mise_a_jour: &str| {
        Scenario::lire(&format!(
            "largeur = 640\nhauteur = 400\nmise_a_jour = {mise_a_jour}"
        ))
    };
    let vue = |texte: &str| Vue::from(&lire(texte).unwrap().mise_a_jour.unwrap());
    let prete = vue(r#"{ etat = "prete", version = "1.2.3" }"#);
    assert_eq!(prete.etat, Etat::Prete("1.2.3".parse().unwrap()));
    assert_eq!(prete.derniere, None);
    let [tard, tot] = [5, 65].map(|minutes| {
        let vue = vue(&format!("{{ etat = \"a_jour\", minutes = {minutes} }}"));
        vue.derniere.unwrap()
    });
    assert_eq!(tard.duration_since(tot).unwrap(), Duration::from_secs(3600));
    for faux in [
        "{}",
        r#"{ etat = "perdue" }"#,
        r#"{ etat = "prete", version = "1.2" }"#,
    ] {
        assert!(lire(faux).is_err(), "{faux}");
    }
}

#[test]
fn une_fenetre_de_la_session_s_ouvre_dans_le_dossier_d_essai() {
    let lire = |session: &str| {
        Scenario::lire(&format!(
            "largeur = 640\nhauteur = 400\nsession = [{session}]"
        ))
    };
    let essai = Path::new(r"C:\essai");
    let depart = |session: &str| lire(session).unwrap().depart(essai);
    assert_eq!(depart(""), Depart::Dossier(essai.into()));
    let lue = depart(
        "{ double = true, rangees = [{ onglets = [\".\", \"Photos/2026\"], actif = 1 }, \
         { onglets = [\"Absent\"] }] }",
    );
    let Depart::Fenetre(decrite) = lue else {
        panic!("une fenêtre décrite");
    };
    assert!(decrite.double);
    let onglets = decrite.rangees.iter().flat_map(|r| &r.onglets);
    let dossiers: Vec<_> = onglets.map(|o| o.pas[0].chemin.to_str().unwrap()).collect();
    let attendus = [r"C:\essai", r"C:\essai\Photos\2026", r"C:\essai\Absent"];
    assert_eq!(dossiers, attendus);
    for refusee in [
        "{}",
        "{ rangees = [{}] }",
        "{ rangees = [{ onglets = [\"a\"], actif = 1 }] }",
        "{ rangees = [{ onglets = [\"\"] }] }",
        "{ rangees = [{ onglets = [\"a\"] }] }, { rangees = [{ onglets = [\"b\"] }] }",
    ] {
        assert!(lire(refusee).is_err(), "{refusee}");
    }
}

/// Les hôtes d'un rendu sont faux, et ce qui n'en décrit pas un se refuse à la lecture.
#[test]
fn les_hotes_sont_en_memoire() {
    let lire =
        |hotes: &str| Scenario::lire(&format!("largeur = 640\nhauteur = 400\nhotes = [{hotes}]"));
    let lu = lire(
        r#"{ nom = "alpha", aussi = ["atelier"], fichiers = ["srv/", "srv/a b.txt:12"], contenus = [["srv/c.txt", "b.txt"]], liens = [["srv/vers", "/etc"]] },
        { nom = "Téléphone d'essai", serie = "SERIE-1", panne = "NonAutorise", muet = true, coupe = 2, libre = 3 }"#
            .replace('\n', " ")
            .as_str(),
    );
    let faux = recif_distant::Faux::default();
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("b.txt"), "vrai").unwrap();
    lu.unwrap().poser_les_hotes(&faux, tmp.path()).unwrap();
    use recif_distant::Annuaire;
    let serveurs = faux.serveurs();
    assert_eq!(serveurs.len(), 1);
    assert_eq!(serveurs[0].autres.len(), 1);
    let alpha = recif_core::distant::Hote::Serveur(serveurs[0].alias.clone());
    assert_eq!(faux.voir(&alpha, "/srv/a b.txt").unwrap().taille, 12);
    assert_eq!(faux.voir(&alpha, "/srv/c.txt").unwrap().taille, 4);
    assert!(faux.tout(&alpha).contains(&"/srv/vers".to_owned()));
    for refuse in [
        r#"{ nom = "-o" }"#,
        r#"{ nom = "alpha", aussi = ["a b"] }"#,
        r#"{ nom = "alpha", panne = "Inconnue" }"#,
        r#"{ nom = "alpha", fichiers = ["../a:1"] }"#,
        r#"{ nom = "alpha", autre = 1 }"#,
    ] {
        assert!(lire(refuse).is_err(), "{refuse}");
    }
}

/// Ce qui est jeté va dans la fausse corbeille, sous le dossier d'essai : jamais celle de Windows.
#[test]
fn une_corbeille_se_range_dans_le_dossier_d_essai() {
    let lire = |corbeille: &str| {
        Scenario::lire(&format!(
            "largeur = 640\nhauteur = 400\ncorbeille = [{corbeille}]"
        ))
    };
    let tmp = tempfile::tempdir().unwrap();
    let fausse = std::sync::Arc::<FausseCorbeille>::default();
    let lu = lire(
        r#"{ origine = "C:/a/b.txt", octets = 3 }, { origine = "D:/c/" }, { origine = "C:/d", minutes = 2 }"#,
    );
    (lu.unwrap().remplir_la_corbeille(tmp.path(), &fausse)).unwrap();
    let racines = Corbeille::Fausse(fausse).possibles().unwrap();
    let vues = racines.iter().map(|racine| {
        assert!(racine.dossier.starts_with(tmp.path()));
        let contenus = std::fs::read_dir(&racine.dossier).unwrap().count() / 2;
        (racine.volume.to_str().unwrap().to_owned(), contenus)
    });
    let attendues = [(r"C:\".to_owned(), 2), (r"D:\".to_owned(), 1)];
    assert_eq!(vues.collect::<Vec<_>>(), attendues);
    for refuse in [
        r#"{ origine = "a/b.txt" }"#,
        r#"{ origine = "C:" }"#,
        r#"{ octets = 3 }"#,
        r#"{ origine = "C:/a", inconnu = 1 }"#,
    ] {
        assert!(lire(refuse).is_err(), "{refuse}");
    }
}

#[test]
fn des_recents_inventes_remplacent_l_historique() {
    let lire = |recents: &str| {
        Scenario::lire(&format!(
            "largeur = 640\nhauteur = 400\nrecents = [{recents}]"
        ))
    };
    let lu = lire(
        r#"{ chemin = "C:/a/b.txt", minutes = 3 }, { chemin = "//nas/c/d/", non_verifie = true }"#,
    );
    let presents = lu.unwrap().poser_les_recents();
    assert_eq!(presents.len(), 1);
    assert_eq!(presents[0].0, Path::new(r"C:\a\b.txt"));
    crate::recents::avec(|recents| {
        let vus = recents.elements().iter();
        let vus: Vec<_> = vus.map(|r| (r.chemin.as_path(), r.est_dossier)).collect();
        let attendus = [
            (Path::new(r"\\nas\c\d"), true),
            (Path::new(r"C:\a\b.txt"), false),
        ];
        assert_eq!(vus, attendus);
    });
    assert!(lire(r#"{ chemin = "a/b" }"#).is_err());
}

#[test]
fn des_jeux_se_trouvent_dans_le_dossier_d_essai() {
    let lire = |jeux: &str| {
        Scenario::lire(&format!(
            "largeur = 640\nhauteur = 400\njeux_trouves = [{jeux}]"
        ))
    };
    let lus = lire(
        r#"{ nom = "Phare", dossier = "Jeux/Phare/", jaquette = "phare.png", magasin = "epic" },
        { nom = "Muet", dossier = '\\nas\jeux\Muet/', masque = true }"#,
    );
    let (lus, essai) = (lus.unwrap(), Path::new(r"C:\essai"));
    let trouves = lus.trouvaille(essai).unwrap().jeux;
    assert_eq!(trouves[0].jeu.source, Magasin::Epic);
    assert_eq!(trouves[0].jeu.dossier, Path::new(r"C:\essai\Jeux\Phare"));
    assert_eq!(trouves[0].presence, Presence::Presente);
    assert_eq!(trouves[1].presence, Presence::Retenue);
    let mut pages = Pages::default();
    lus.remplir_les_pages(essai, &mut pages).unwrap();
    let releve = Releve::default().suivi_de(lus.trouvaille(essai).unwrap());
    let masques = pages.jeux(&releve).into_iter();
    let masques: Vec<_> = masques.map(|jeu| (jeu.nom, jeu.reglages.masque)).collect();
    let attendus = [("Muet".to_owned(), true), ("Phare".to_owned(), false)];
    assert_eq!(masques, attendus);
    assert!(lire(r#"{ nom = "Phare", dossier = "Phare/", magasin = "autre" }"#).is_err());
}

#[test]
fn scenario_complet_et_valeurs_par_defaut() {
    let s = Scenario::lire(
        "largeur = 1920\nhauteur = 1030\ntheme = \"clair\"\nechelle = 1.5\n\
         fichiers = [\"Photos/\", \"photo.jpg:1153434@-30\", \"Photos/vacances.jpg:52000\", \"vide.txt\"]",
    )
    .unwrap();
    assert_eq!((s.largeur, s.hauteur, s.echelle), (1920.0, 1030.0, 1.5));
    assert_eq!(s.theme, Theme::Clair);
    assert_eq!(s.taille_image(), (2880, 1545));
    assert!(s.gestes.is_empty());
    assert_eq!(
        s.elements().unwrap(),
        [
            Element {
                chemin: "Photos".into(),
                taille: None,
                mesure: None,
                decalage: 0,
                attributs: 0,
            },
            Element {
                chemin: "photo.jpg".into(),
                taille: Some(1_153_434),
                mesure: None,
                decalage: -30,
                attributs: 0,
            },
            Element {
                chemin: "Photos/vacances.jpg".into(),
                taille: Some(52_000),
                mesure: None,
                decalage: 0,
                attributs: 0,
            },
            Element {
                chemin: "vide.txt".into(),
                taille: Some(0),
                mesure: None,
                decalage: 0,
                attributs: 0,
            },
        ]
    );
    let d = Scenario::lire("largeur = 640\nhauteur = 400").unwrap();
    assert!(d.animations, "les effets d'animation de Windows");
    assert_eq!((d.echelle, d.theme), (1.0, Theme::Sombre));
    assert_eq!(d.taille_image(), (640, 400));
}

#[test]
fn chaque_geste_se_lit() {
    assert_eq!(
        geste("{ doublons_en_cours = 0.4 }"),
        Geste::DoublonsEnCours(0.4)
    );
    assert_eq!(
        geste("{ comparaison_en_cours = 0.4 }"),
        Geste::ComparaisonEnCours(0.4)
    );
    assert_eq!(
        geste(r#"{ choisir = "photo.jpg" }"#),
        Geste::Choisir {
            nom: "photo.jpg".into(),
            aussitot: false
        }
    );
    assert_eq!(
        geste(r#"{ ajouter = "notes.txt" }"#),
        Geste::Ajouter {
            nom: "notes.txt".into(),
            aussitot: false
        }
    );
    let ajoute = geste(r#"{ ajouter = "Photos", aussitot = true }"#);
    assert_eq!(
        ajoute,
        Geste::Ajouter {
            nom: "Photos".into(),
            aussitot: true
        }
    );
    assert!(ajoute.aussitot());
    assert!(geste(r#"{ choisir = "Photos", aussitot = true }"#).aussitot());
    assert!(!geste(r#"{ choisir = "Photos" }"#).aussitot());
    assert!(geste(r#"{ touche = "Tab", aussitot = true }"#).aussitot());
    assert_eq!(
        geste(r#"{ touche = "F2", ctrl = false, maj = true, alt = false }"#),
        Geste::Touche {
            texte: Key::F2.into(),
            ctrl: false,
            maj: true,
            alt: false,
            repetitions: 0,
            aussitot: false,
        }
    );
    // Modificateurs absents : relâchés.
    assert_eq!(
        geste(r#"{ touche = "a", ctrl = true }"#),
        Geste::Touche {
            texte: 'a',
            ctrl: true,
            maj: false,
            alt: false,
            repetitions: 0,
            aussitot: false,
        }
    );
    // Tenue : la touche se répète avant d'être relâchée.
    assert_eq!(
        geste(r#"{ touche = "Bas", repetitions = 3 }"#),
        Geste::Touche {
            texte: Key::DownArrow.into(),
            ctrl: false,
            maj: false,
            alt: false,
            repetitions: 3,
            aussitot: false,
        }
    );
    assert_eq!(
        geste(r#"{ saisie = "nouveau nom" }"#),
        Geste::Saisie {
            texte: "nouveau nom".into(),
            aussitot: false
        }
    );
    assert_eq!(
        geste(r#"{ clic = [420.0, 210.0], bouton = "droit" }"#),
        Geste::Clic {
            x: 420.0,
            y: 210.0,
            bouton: PointerEventButton::Right,
            maj: false
        }
    );
    assert_eq!(
        geste(r#"{ clic = [420.0, 210.0], bouton = "droit", maj = true }"#),
        Geste::Clic {
            x: 420.0,
            y: 210.0,
            bouton: PointerEventButton::Right,
            maj: true
        }
    );
    // Des entiers vont aussi ; sans bouton, le gauche.
    assert_eq!(
        geste(r#"{ clic = [10, 20] }"#),
        Geste::Clic {
            x: 10.0,
            y: 20.0,
            bouton: PointerEventButton::Left,
            maj: false
        }
    );
    assert_eq!(
        geste(r#"{ clic = [1, 2], bouton = "milieu" }"#),
        Geste::Clic {
            x: 1.0,
            y: 2.0,
            bouton: PointerEventButton::Middle,
            maj: false
        }
    );
    assert_eq!(
        geste(r#"{ survol = [420.0, 240.0] }"#),
        Geste::Survol {
            x: 420.0,
            y: 240.0,
            ctrl: false,
        }
    );
    assert_eq!(
        geste(r#"{ appui = [420.0, 240.0] }"#),
        Geste::Appui(Appui {
            x: 420.0,
            y: 240.0,
            bouton: PointerEventButton::Left,
            maj: false,
            ctrl: false,
        })
    );
    assert_eq!(
        geste(r#"{ appui = [420.0, 240.0], bouton = "droit" }"#),
        Geste::Appui(Appui {
            x: 420.0,
            y: 240.0,
            bouton: PointerEventButton::Right,
            maj: false,
            ctrl: false,
        })
    );
    assert_eq!(
        geste(r#"{ saisie = "rapport", aussitot = true }"#),
        Geste::Saisie {
            texte: "rapport".into(),
            aussitot: true
        }
    );
    assert_eq!(
        geste(r#"{ molette = [420.0, 240.0, -120.0] }"#),
        Geste::Molette {
            x: 420.0,
            y: 240.0,
            pas: -120.0,
            maj: false,
            ctrl: false,
        }
    );
    assert_eq!(
        geste(r#"{ molette = [420.0, 240.0, -120.0], maj = true }"#),
        Geste::Molette {
            x: 420.0,
            y: 240.0,
            pas: -120.0,
            maj: true,
            ctrl: false,
        }
    );
    assert_eq!(
        geste(r#"{ molette = [420.0, 240.0, 60.0], ctrl = true }"#),
        Geste::Molette {
            x: 420.0,
            y: 240.0,
            pas: 60.0,
            maj: false,
            ctrl: true,
        }
    );
    assert_eq!(
        geste(r#"{ taille = [800.0, 300.0] }"#),
        Geste::Taille {
            largeur: 800.0,
            hauteur: 300.0
        }
    );
    assert_eq!(
        geste(r#"{ attendre = 300 }"#),
        Geste::Attendre(Duration::from_millis(300))
    );
    assert_eq!(
        geste(r#"{ presse_papiers = ["a.txt", "Photos/b.jpg"], coupes = true }"#),
        Geste::PressePapiers {
            chemins: vec!["a.txt".into(), "Photos/b.jpg".into()],
            coupes: true
        }
    );
    // Sans « coupes » : copiés.
    assert_eq!(
        geste(r#"{ presse_papiers = ["a.txt"] }"#),
        Geste::PressePapiers {
            chemins: vec!["a.txt".into()],
            coupes: false
        }
    );
    assert_eq!(
        geste(r#"{ operation = "Copie de 120 éléments", genre = "copie", part = 0.45 }"#),
        Geste::Operation {
            libelle: "Copie de 120 éléments".into(),
            genre: GenreOperation::Copie,
            part: 0.45,
            autres: 0
        }
    );
    assert_eq!(
        geste(
            r#"{ operation = "Suppression de 3 éléments", genre = "suppression", part = 1, autres = 2 }"#
        ),
        Geste::Operation {
            libelle: "Suppression de 3 éléments".into(),
            genre: GenreOperation::Suppression,
            part: 1.0,
            autres: 2
        }
    );
    assert_eq!(
        geste(r#"{ operation = "Déplacement de 2 éléments", genre = "deplacement", part = 0 }"#),
        Geste::Operation {
            libelle: "Déplacement de 2 éléments".into(),
            genre: GenreOperation::Deplacement,
            part: 0.0,
            autres: 0
        }
    );
    assert_eq!(
        geste(r#"{ apparait = "Nouveau dossier/" }"#),
        Geste::Apparait(Element {
            chemin: "Nouveau dossier".into(),
            taille: None,
            mesure: None,
            decalage: 0,
            attributs: 0,
        })
    );
    assert_eq!(
        geste(r#"{ apparait = "Nouveau document texte.txt" }"#),
        Geste::Apparait(Element {
            chemin: "Nouveau document texte.txt".into(),
            taille: Some(0),
            mesure: None,
            decalage: 0,
            attributs: 0,
        })
    );
}

#[test]
fn une_photo_porte_le_nom_d_une_image_a_cote_du_rendu() {
    assert_eq!(
        geste(r#"{ photo = "640.png" }"#),
        Geste::Photo("640.png".into())
    );
    for nom in ["", "640", "../640.png", r"a\\640.png", "C:640.png"] {
        let erreur = gestes(&format!(r#"{{ photo = "{nom}" }}"#)).unwrap_err();
        assert!(erreur.contains("photo :"), "{nom} : {erreur}");
    }
}

#[test]
fn aussitot_et_taille_mal_ecrits_refuses() {
    for (faux, attendu) in [
        (
            r#"{ survol = [1.0, 2.0], aussitot = true }"#,
            "aussitot ne va qu'avec « touche », « saisie », « choisir », « ajouter » ou « suspendre »",
        ),
        (r#"{ taille = [0.0, 300.0] }"#, "taille :"),
        (r#"{ taille = [800.0, -1.0] }"#, "taille :"),
        (r#"{ molette = [1.0, 2.0] }"#, "molette"),
    ] {
        let e = gestes(faux).unwrap_err();
        assert!(e.contains(attendu), "{faux} : {e}");
    }
}

#[test]
fn disparait_lu_et_mal_ecrit_refuse() {
    assert_eq!(
        geste(r#"{ disparait = "notes.txt" }"#),
        Geste::Disparait("notes.txt".into())
    );
    for faux in ["", "..", "Photos/a.jpg", "C:\\x", "a\\b"] {
        let e = gestes(&format!("{{ disparait = {faux:?} }}")).unwrap_err();
        assert!(e.contains("disparait :"), "{faux} : {e}");
    }
}

#[test]
fn remplace_lu_et_mal_ecrit_refuse() {
    assert_eq!(
        geste(r#"{ remplace = ["notes.txt", "suite.txt"] }"#),
        Geste::Remplace {
            nom: "notes.txt".into(),
            par: "suite.txt".into(),
        }
    );
    for faux in [r#"["notes.txt", "../suite.txt"]"#, r#"["", "suite.txt"]"#] {
        let e = gestes(&format!("{{ remplace = {faux} }}")).unwrap_err();
        assert!(e.contains("remplace :"), "{faux} : {e}");
    }
}

#[test]
fn renomme_et_montre_lus_et_mal_ecrits_refuses() {
    assert_eq!(
        geste(r#"{ renomme = ["Captures", "Captures 2026"] }"#),
        Geste::Renomme {
            nom: "Captures".into(),
            en: "Captures 2026".into()
        }
    );
    assert_eq!(
        geste(r#"{ montre = "Captures 2026" }"#),
        Geste::Montre("Captures 2026".into())
    );
    for faux in [
        r#"["", "b"]"#,
        r#"["a", ".."]"#,
        r#"["a/b", "c"]"#,
        r#"["a", "C:\\x"]"#,
    ] {
        let e = gestes(&format!("{{ renomme = {faux} }}")).unwrap_err();
        assert!(e.contains("renomme :"), "{faux} : {e}");
    }
    for faux in ["", ".", "a\\b"] {
        let e = gestes(&format!("{{ montre = {faux:?} }}")).unwrap_err();
        assert!(e.contains("montre :"), "{faux} : {e}");
    }
}

#[test]
fn jonction_lue_et_mal_ecrite_refusee() {
    assert_eq!(
        geste(r#"{ jonction = ["Lien", "Captures"] }"#),
        Geste::Jonction {
            nom: "Lien".into(),
            cible: "Captures".into()
        }
    );
    let dedans = geste(r#"{ jonction = ["Captures/lien", "Photos"] }"#);
    assert!(matches!(dedans, Geste::Jonction { nom, .. } if nom == "Captures/lien"));
    for faux in [
        r#"["", "b"]"#,
        r#"["../a", "b"]"#,
        r#"["a", ".."]"#,
        r#"["a", "C:\\x"]"#,
    ] {
        let e = gestes(&format!("{{ jonction = {faux} }}")).unwrap_err();
        assert!(e.contains("jonction :"), "{faux} : {e}");
    }
    assert!(gestes(r#"{ jonction = ["Lien"] }"#).is_err());
}

#[test]
fn avis_lu_et_vide_refuse() {
    assert_eq!(
        geste(r#"{ avis = "« \u2068a\u2069 » n'existe plus." }"#),
        Geste::Avis("« \u{2068}a\u{2069} » n'existe plus.".into())
    );
    assert!(
        gestes(r#"{ avis = "" }"#)
            .unwrap_err()
            .contains("avis : texte vide")
    );
}

#[test]
fn cible_depot_lue() {
    assert_eq!(
        geste("{ cible_depot = [400.0, 165.0] }"),
        Geste::CibleDepot { x: 400.0, y: 165.0 }
    );
    assert!(gestes(r#"{ cible_depot = "Photos" }"#).is_err());
    assert_eq!(
        geste("{ depot = [400.0, 165.0] }"),
        Geste::Depot {
            x: 400.0,
            y: 165.0,
            droit: false
        }
    );
    assert_eq!(
        geste("{ depot_droit = [1.0, 2.0] }"),
        Geste::Depot {
            x: 1.0,
            y: 2.0,
            droit: true
        }
    );
    assert_eq!(
        geste("{ lache = [1.0, 2.0], maj = true }"),
        Geste::Lache(Lache {
            x: 1.0,
            y: 2.0,
            touches: Touches {
                maj: true,
                ..Touches::default()
            }
        })
    );
    assert!(
        gestes("{ cible_depot = [400.0, 165.0], maj = true }")
            .unwrap_err()
            .contains("maj ne va")
    );
}

#[test]
fn lancements_en_panne_lu() {
    assert_eq!(
        geste("{ lancements_en_panne = true }"),
        Geste::LancementsEnPanne(true)
    );
    assert_eq!(
        geste("{ lancements_en_panne = false }"),
        Geste::LancementsEnPanne(false)
    );
    assert!(gestes(r#"{ lancements_en_panne = "oui" }"#).is_err());
}

#[test]
fn menu_de_windows_lu_et_mal_ecrit_refuse() {
    let verbe = |verbe: &str, maj| {
        Geste::MenuDeWindows(Choix::Verbe {
            verbe: verbe.into(),
            maj,
        })
    };
    assert_eq!(
        geste(r#"{ menu_de_windows = "paste" }"#),
        verbe("paste", false)
    );
    assert_eq!(
        geste(r#"{ menu_de_windows = "delete", maj = true }"#),
        verbe("delete", true)
    );
    assert_eq!(
        geste(r#"{ menu_de_windows = "rien" }"#),
        Geste::MenuDeWindows(Choix::Rien)
    );
    assert_eq!(
        geste(r#"{ menu_de_windows = "fait" }"#),
        Geste::MenuDeWindows(Choix::Fait)
    );
    assert_eq!(
        geste(r#"{ menu_de_windows = "rate" }"#),
        Geste::MenuDeWindows(Choix::Rate {
            entree: Some("Entrée d'essai".into()),
            erreur: "panne simulée".into(),
        })
    );
    for (faux, attendu) in [
        (
            r#"{ menu_de_windows = "properties" }"#,
            "menu_de_windows : « properties » inconnu",
        ),
        (
            r#"{ menu_de_windows = "rien", maj = true }"#,
            "maj ne va qu'avec un verbe",
        ),
    ] {
        let e = gestes(faux).unwrap_err();
        assert!(e.contains(attendu), "{faux} : {e}");
    }
}

#[test]
fn active_lu() {
    assert_eq!(geste("{ active = false }"), Geste::Active(false));
    assert_eq!(geste("{ active = true }"), Geste::Active(true));
    assert!(gestes(r#"{ active = "non" }"#).is_err());
}

#[test]
fn apparait_mal_ecrit_refuse() {
    for faux in ["../dehors/", "C:/absolu.txt", ""] {
        let e = gestes(&format!("{{ apparait = {faux:?} }}")).unwrap_err();
        assert!(e.contains("apparait :"), "{faux} : {e}");
    }
}

#[test]
fn operation_mal_ecrite_refusee() {
    for (faux, attendu) in [
        (r#"{ genre = "copie" }"#, "ne vont qu'avec « operation »"),
        (r#"{ part = 0.5 }"#, "ne vont qu'avec « operation »"),
        (r#"{ autres = 1 }"#, "ne vont qu'avec « operation »"),
        (r#"{ operation = "Copie", part = 0.5 }"#, "genre manquant"),
        (
            r#"{ operation = "Copie", genre = "copie" }"#,
            "part manquante",
        ),
        (
            r#"{ operation = "Copie", genre = "copier", part = 0.5 }"#,
            "genre inconnu « copier »",
        ),
        (
            r#"{ operation = "Copie", genre = "copie", part = 1.5 }"#,
            "part = 1.5",
        ),
        (
            r#"{ operation = "Copie", genre = "copie", part = -0.1 }"#,
            "part = -0.1",
        ),
        (
            r#"{ operation = "", genre = "copie", part = 0.5 }"#,
            "libellé vide",
        ),
    ] {
        let e = gestes(faux).unwrap_err();
        assert!(e.contains(attendu), "{faux} : {e}");
    }
}

#[test]
fn presse_papiers_mal_ecrit_refuse() {
    let e = gestes(r#"{ coupes = true }"#).unwrap_err();
    assert!(e.contains("ne va qu'avec « presse_papiers »"), "{e}");
    for faux in [r#"["../dehors.txt"]"#, r#"["C:/absolu.txt"]"#, r#"[""]"#] {
        let e = gestes(&format!("{{ presse_papiers = {faux} }}")).unwrap_err();
        assert!(e.contains("chemins relatifs"), "{faux} : {e}");
    }
}

#[test]
fn chaque_nom_de_touche_donne_le_texte_de_slint() {
    let attendus = [
        ("a", 'a'),
        ("N", 'N'),
        ("7", '7'),
        (",", ','),
        ("F1", Key::F1.into()),
        ("F12", Key::F12.into()),
        ("Entree", Key::Return.into()),
        ("Echap", Key::Escape.into()),
        ("Tab", Key::Tab.into()),
        ("Espace", ' '),
        ("Retour", Key::Backspace.into()),
        ("Suppr", '\u{7f}'),
        ("Haut", Key::UpArrow.into()),
        ("Bas", Key::DownArrow.into()),
        ("Gauche", Key::LeftArrow.into()),
        ("Droite", Key::RightArrow.into()),
        ("Debut", Key::Home.into()),
        ("Fin", Key::End.into()),
        ("PagePrec", Key::PageUp.into()),
        ("PageSuiv", Key::PageDown.into()),
        ("Menu", '\u{f735}'),
    ];
    for (nom, texte) in attendus {
        assert_eq!(texte_de_touche(nom), Some(texte), "{nom}");
    }
    for inconnu in ["", "F0", "F13", "F02", "f2", "Entrée", "ab", "-", "Ctrl"] {
        assert_eq!(texte_de_touche(inconnu), None, "{inconnu:?}");
    }
}

#[test]
fn cle_touche_ou_bouton_inconnus_refuses() {
    let e = Scenario::lire("largeur = 640\nhauteur = 400\ncouleur = \"rouge\"").unwrap_err();
    assert!(e.contains("couleur"), "{e}");
    let e = gestes(r#"{ choisir = "a", vite = true }"#).unwrap_err();
    assert!(e.contains("vite"), "{e}");
    let e = gestes(r#"{ touche = "Entrée" }"#).unwrap_err();
    assert!(e.contains("touche inconnue « Entrée »"), "{e}");
    let e = gestes(r#"{ clic = [1, 2], bouton = "gauchee" }"#).unwrap_err();
    assert!(e.contains("bouton inconnu « gauchee »"), "{e}");
}

#[test]
fn les_gestes_des_archives_se_lisent() {
    let lus = gestes(r#"{ archive = "mot_de_passe_faux" }, { action = "extraire" }"#).unwrap();
    let [Geste::Archive(bilan), Geste::Action(action)] = &lus[..] else {
        panic!("deux gestes");
    };
    let faux = recif_sys::operations::Manque::MotDePasse(Mot::Faux);
    assert_eq!(bilan.manque, Some(faux));
    assert_eq!(*action, recif_ui::ActionUi::ExtraireIci);
    let lus = gestes(r#"{ action = "arreter" }"#).unwrap();
    assert_eq!(lus, [Geste::Action(recif_ui::ActionUi::Arreter)]);
    for inconnu in [r#"{ archive = "x" }"#, r#"{ action = "x" }"#] {
        assert!(gestes(inconnu).is_err_and(|e| e.contains("« x » inconnu")));
    }
}

#[test]
fn geste_vide_double_ou_mal_accompagne_refuse() {
    for geste in ["doublons_en_cours", "comparaison_en_cours"] {
        let e = gestes(&format!("{{ {geste} = 1.5 }}")).unwrap_err();
        assert!(e.contains("de 0 à 1"), "{e}");
    }
    assert!(gestes("{}").unwrap_err().contains("geste vide"));
    let e = gestes(r#"{ choisir = "a", saisie = "b" }"#).unwrap_err();
    assert!(e.contains("un seul geste"), "{e}");
    let e = gestes(r#"{ saisie = "b", ctrl = true }"#).unwrap_err();
    assert!(
        e.contains(
            "ctrl ne va qu'avec « touche », « molette », « appui », « survol » ou « lache »"
        ),
        "{e}"
    );
    let e = gestes(r#"{ saisie = "b", repetitions = 2 }"#).unwrap_err();
    assert!(e.contains("ne vont qu'avec « touche »"), "{e}");
    let e = gestes(r#"{ clic = [1, 2], ctrl = true }"#).unwrap_err();
    assert!(
        e.contains(
            "ctrl ne va qu'avec « touche », « molette », « appui », « survol » ou « lache »"
        ),
        "{e}"
    );
    let e = gestes(r#"{ survol = [1, 2], maj = true }"#).unwrap_err();
    assert!(
        e.contains("maj ne va qu'avec « touche », « clic », « appui », « molette »"),
        "{e}"
    );
    let e = gestes(r#"{ survol = [1, 2], bouton = "droit" }"#).unwrap_err();
    assert!(
        e.contains("ne va qu'avec « clic », « appui » ou « relache »"),
        "{e}"
    );
    let e = gestes(r#"{ appui = [1, 2], bouton = "pouce" }"#).unwrap_err();
    assert!(e.contains("bouton inconnu « pouce »"), "{e}");
}

#[test]
fn taille_echelle_et_fichiers_verifies() {
    for faux in [
        "largeur = 0\nhauteur = 400",
        "largeur = 640\nhauteur = -1",
        "largeur = 640\nhauteur = 400\nechelle = 0",
        "largeur = 640\nhauteur = nan",
    ] {
        assert!(Scenario::lire(faux).is_err(), "{faux}");
    }
    for fichier in [
        "a.txt:douze",
        "/absolu.txt",
        r"C:\absolu.txt:3",
        "../dehors.txt",
        "Photos/../../x/",
        "/",
        ":3",
    ] {
        let toml = format!("largeur = 640\nhauteur = 400\nfichiers = [{fichier:?}]");
        assert!(Scenario::lire(&toml).is_err(), "{fichier}");
    }
}

#[test]
fn une_serie_numerote_ses_fichiers() {
    let toml = "largeur = 640\nhauteur = 400\nfichiers = [\"a/\"]\n\
                series = [{ nom = \"img#.jpg:3\", combien = 12 }]";
    let elements = Scenario::lire(toml).unwrap().elements().unwrap();
    let vus: Vec<_> = (elements.iter())
        .map(|e| (e.chemin.to_str().unwrap(), e.taille))
        .collect();
    assert_eq!(vus.len(), 13);
    assert_eq!(vus[1], ("img01.jpg", Some(3)));
    assert_eq!(vus[12], ("img12.jpg", Some(3)));
}

#[test]
fn caches_lus_et_absents_de_fichiers_refuses() {
    let debut = "largeur = 640\nhauteur = 400\nfichiers = [\"vu.txt\", \"Notes/\", \"a.txt:3\"]\n";
    let s = Scenario::lire(&format!("{debut}caches = [\"Notes\", \"a.txt\"]")).expect("lu");
    let caches: Vec<bool> = (s.elements().expect("éléments").iter())
        .map(|e| e.attributs == attr::CACHE)
        .collect();
    assert_eq!(caches, [false, true, true]);
    let refus = Scenario::lire(&format!("{debut}caches = [\"b.txt\"]")).expect_err("refusé");
    assert!(refus.contains("b.txt"), "{refus}");
}

#[test]
fn tailles_des_dossiers() {
    let debut = "largeur = 640\nhauteur = 400\nfichiers = [\"a/\", \"a/b/\", \"c.txt:3\"]\n";
    let s = Scenario::lire(&format!("{debut}tailles = {{ \"a/b\" = 5 }}")).expect("lu");
    let mesures: Vec<_> = (s.elements().unwrap().iter().map(|e| e.mesure)).collect();
    assert_eq!(mesures, [None, Some(5), None]);
    for faux in ["c.txt", "d"] {
        let texte = format!("{debut}tailles = {{ \"{faux}\" = 5 }}");
        let refus = Scenario::lire(&texte).expect_err("refusé");
        assert!(refus.contains(faux), "{refus}");
    }
}

#[test]
fn etiquettes_des_elements() {
    let lire = |suite: &str| Scenario::lire(&format!("largeur = 640\nhauteur = 400\n{suite}"));
    let s = lire("etiquettes = { \"a/b\" = \"vert\" }").expect("lu");
    let vert = recif_core::etiquettes::Couleur::Vert;
    assert_eq!(s.etiquetes(), Ok(vec![("a/b".into(), vert)]));
    let refus = lire("etiquettes = { \"a\" = \"mauve\" }").expect_err("refusé");
    assert!(refus.contains("mauve"), "{refus}");
    assert!(lire("etiquettes = { \"../a\" = \"vert\" }").is_err());
}

#[test]
fn lien_avec_windows() {
    let debut = "largeur = 640\nhauteur = 400\n";
    let lu = |suite: &str| {
        let s = Scenario::lire(&format!("{debut}{suite}")).expect("lu");
        (s.lien, s.lien_en_panne)
    };
    assert_eq!(lu(""), (None, false));
    let suite = "lien = \"en_partie\"\nlien_en_panne = true";
    assert_eq!(lu(suite), (Some(Lien::EnPartie), true));
}

#[test]
fn assistants_allumes_et_installes() {
    let debut = "largeur = 640\nhauteur = 400\n";
    let lu = |suite: &str| {
        let s = Scenario::lire(&format!("{debut}{suite}")).expect("lu");
        [s.assistants, s.installes].map(|nommes| {
            let lus = assistants(nommes.as_deref());
            (lus.claude_code, lus.codex)
        })
    };
    assert_eq!(lu(""), [(true, true); 2]);
    let suite = "assistants = []\ninstalles = [\"codex\"]";
    assert_eq!(lu(suite), [(false, false), (false, true)]);
}

#[test]
fn recherche_partout() {
    let debut = "largeur = 640\nhauteur = 400\n";
    let s = Scenario::lire(debut).expect("lu");
    assert!(!s.everything, "sans lui, rien ne se trouve hors du dossier");
    assert_eq!(s.sans_everything, None);
    let gestes = "everything = true\nsans_everything = \"hors_index\"\ntrouves_au_plus = 2\nrecherches_retenues = true\nrelectures_retenues = true\ngestes = [{ partout = \"note\" }, { relus = false }, { everything_lance = true }, { theme = 'clair' }]";
    let s = Scenario::lire(&format!("{debut}{gestes}")).expect("lu");
    assert!(s.everything);
    assert_eq!(s.trouves_au_plus, Some(2));
    assert!(s.recherches_retenues);
    assert!(s.relectures_retenues);
    assert_eq!(s.sans_everything, Some(SansEverything::HorsIndex));
    assert_eq!(
        s.gestes,
        [
            Geste::Partout("note".into()),
            Geste::Relus(false),
            Geste::EverythingLance(true),
            Geste::Theme(Theme::Clair)
        ]
    );
}

#[test]
fn theme_nomme() {
    assert_eq!(Theme::nomme("sombre"), Some(Theme::Sombre));
    assert_eq!(Theme::nomme("clair"), Some(Theme::Clair));
    assert_eq!(Theme::nomme("Clair"), None);
    assert_eq!(Theme::Clair.nom(), "clair");
}

#[test]
fn apercu_ferme_par_le_scenario() {
    let ouvert = Scenario::lire("largeur = 640\nhauteur = 400").unwrap();
    assert!(ouvert.apercu, "ouvert par défaut, comme `Etat::default()`");
    let ferme = Scenario::lire("largeur = 640\nhauteur = 400\napercu = false").unwrap();
    assert!(!ferme.apercu);
}

#[test]
fn nouvelle_d_office_lue() {
    use recif_apercu::office::EvenementOffice;
    assert_eq!(
        geste(r#"{ office = "echec" }"#),
        Geste::Office(EvenementOffice::Echec)
    );
    assert!(gestes(r#"{ office = "libere" }"#).is_err());
}

#[test]
fn nouvelle_du_lecteur_lue() {
    use recif_apercu::video::EvenementLecteur;
    assert_eq!(
        geste(r#"{ lecteur = "rien_a_lire" }"#),
        Geste::Lecteur(EvenementLecteur::RienALire)
    );
    assert!(gestes(r#"{ lecteur = "fini" }"#).is_err());
    let position = EvenementLecteur::Position {
        secondes: 2.0,
        duree: 4.0,
    };
    assert_eq!(geste("{ position = [2.0, 4.0] }"), Geste::Lecteur(position));
}

#[test]
fn souris_et_suspendre_lus() {
    assert_eq!(
        geste(r#"{ souris = "precedent" }"#),
        Geste::Souris(Sens::Precedent)
    );
    assert_eq!(
        geste(r#"{ souris = "suivant" }"#),
        Geste::Souris(Sens::Suivant)
    );
    assert_eq!(
        geste("{ suspendre = true }"),
        Geste::Suspendre { aussitot: false }
    );
    assert!(geste("{ suspendre = true, aussitot = true }").aussitot());
    assert!(gestes(r#"{ souris = "milieu" }"#).is_err());
    assert!(gestes("{ suspendre = false }").is_err());
}
