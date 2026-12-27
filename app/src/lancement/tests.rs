use recif_core::place::Rect;
use recif_core::vues::{GenreVue, Vue};

use super::*;
use crate::vie::nom::NOM;

fn lire(arguments: &[&str]) -> Lancement {
    lire_lancement(arguments.iter().map(OsString::from)).0
}

#[test]
fn avertissements_rendus_pour_le_journal() {
    let (lancement, avertissements) = lire_lancement(["--essai-defilement"].map(OsString::from));
    assert_eq!(lancement, Lancement::Ouvrir(None));
    assert_eq!(avertissements, ["--essai-defilement sans dossier : ignoré"]);
}

#[test]
fn les_essais_et_le_rendu_ont_leur_propre_journal() {
    assert_eq!(
        lire(&["--essai-defilement", r"D:\essai"]).nom_du_journal(NOM),
        "recif-essai.log"
    );
    let fenetre = match lire(&["--essai-fenetre", "--place", "0,0,800,600"]) {
        Lancement::EssaiFenetre(demande) => demande,
        autre => panic!("{autre:?}"),
    };
    for essai in [
        Lancement::EssaiFenetre(fenetre),
        Lancement::EssaiFenetreImpossible("--place manque".into()),
    ] {
        assert_eq!(essai.nom_du_journal(NOM), "recif-essai-fenetre.log");
    }
    let rendu = Lancement::Rendu {
        scenario: r"D:\s.toml".into(),
        sortie: r"D:\s.png".into(),
        echelle: None,
        theme: None,
    };
    assert_eq!(rendu.nom_du_journal(NOM), "recif-rendu.log");
    assert_eq!(
        Lancement::RenduImpossible("--sortie sans fichier".into()).nom_du_journal(NOM),
        "recif-rendu.log"
    );
    for autre in [Lancement::Fond, Lancement::Quitter, Lancement::Ouvrir(None)] {
        assert_eq!(autre.nom_du_journal(NOM), "recif.log");
        assert_eq!(autre.nom_du_journal("autre"), "recif-instance-autre.log");
    }
}

#[test]
fn rendu_avec_ses_options() {
    assert_eq!(
        lire(&[
            "--rendu",
            r"D:\rendus\simple.toml",
            "--sortie",
            r"D:\images\simple.png",
            "--echelle",
            "1.5",
            "--theme",
            "clair"
        ]),
        Lancement::Rendu {
            scenario: r"D:\rendus\simple.toml".into(),
            sortie: r"D:\images\simple.png".into(),
            echelle: Some(1.5),
            theme: Some(Theme::Clair),
        }
    );
    // Échelle et thème facultatifs ; l'échelle s'écrit aussi à la française.
    assert_eq!(
        lire(&["--sortie", r"D:\b.png", "--rendu", r"D:\a.toml"]),
        Lancement::Rendu {
            scenario: r"D:\a.toml".into(),
            sortie: r"D:\b.png".into(),
            echelle: None,
            theme: None,
        }
    );
    let (lancement, _) = lire_lancement(
        [
            "--rendu",
            r"D:\a.toml",
            "--sortie",
            r"D:\b.png",
            "--echelle",
            "1,5",
        ]
        .map(OsString::from),
    );
    assert!(matches!(lancement, Lancement::Rendu { echelle: Some(e), .. } if e == 1.5));
}

#[test]
fn rendu_avec_des_chemins_relatifs_rendus_absolus() {
    let ici = std::env::current_dir().unwrap();
    assert_eq!(
        lire(&["--rendu", "s.toml", "--sortie", "sous/s.png"]),
        Lancement::Rendu {
            scenario: ici.join("s.toml"),
            sortie: ici.join(r"sous\s.png"),
            echelle: None,
            theme: None,
        }
    );
}

#[test]
fn rang_des_options_quit_puis_rendu_puis_essais_puis_fond() {
    let rendu = ["--rendu", r"D:\a.toml", "--sortie", r"D:\b.png"];
    let avec = |autres: &[&str]| {
        let mut arguments = autres.to_vec();
        arguments.extend(rendu);
        lire(&arguments)
    };
    assert_eq!(avec(&["--quit"]), Lancement::Quitter);
    for autres in [
        &["--essai-fenetre", "--place", "0,0,800,600"][..],
        &["--essai-defilement", r"D:\essai"],
        &["--fond"],
        &[r"E:\Visuels"],
    ] {
        assert!(
            matches!(avec(autres), Lancement::Rendu { .. }),
            "{autres:?}"
        );
    }
    // La fenêtre d'essai passe avant l'essai de défilement, --fond et un chemin.
    let fenetre = ["--essai-fenetre", "--place", "0,0,800,600"];
    let avec = |autres: &[&str]| {
        let mut arguments = autres.to_vec();
        arguments.extend(fenetre);
        lire(&arguments)
    };
    assert_eq!(avec(&["--quit"]), Lancement::Quitter);
    for autres in [
        &["--essai-defilement", r"D:\essai"][..],
        &["--fond"],
        &[r"E:\Visuels"],
    ] {
        assert!(
            matches!(avec(autres), Lancement::EssaiFenetre(_)),
            "{autres:?}"
        );
    }
}

#[test]
fn fenetre_d_essai_avec_ses_options() {
    assert_eq!(
        lire(&[
            "--essai-fenetre",
            "--place",
            "100,50,1200,800",
            "--dossier",
            r"d:/ATELIER/medias/",
            "--choisir",
            "photo.jpg",
            "--apercu",
            "oui",
        ]),
        Lancement::EssaiFenetre(EssaiFenetre {
            place: Rect {
                gauche: 100,
                haut: 50,
                droite: 1300,
                bas: 850,
            },
            dossier: Some(r"D:\ATELIER\medias".into()),
            second: None,
            choisir: Some("photo.jpg".into()),
            apercu: Some(true),
            instance: None,
            rafale: None,
            regle: None,
        })
    );
    // Seule la place est obligatoire ; elle peut être à gauche de l'écran principal (négative),
    // avec des espaces ; « non » ferme l'aperçu, sans souci de la casse.
    assert_eq!(
        lire(&[
            "--apercu",
            "NON",
            "--essai-fenetre",
            "--place",
            "-1920, -40,800,600"
        ]),
        Lancement::EssaiFenetre(EssaiFenetre {
            place: Rect {
                gauche: -1920,
                haut: -40,
                droite: -1120,
                bas: 560,
            },
            dossier: None,
            second: None,
            choisir: None,
            apercu: Some(false),
            instance: None,
            rafale: None,
            regle: None,
        })
    );
    // Un dossier relatif part du dossier du lancement.
    let Lancement::EssaiFenetre(demande) =
        lire(&["--essai-fenetre", "--place", "0,0,8,6", "--dossier", "sous"])
    else {
        panic!("dossier relatif");
    };
    assert_eq!(
        demande.dossier,
        Some(std::env::current_dir().unwrap().join("sous"))
    );
}

#[test]
fn second_dossier_lu_de_la_ligne_de_commande() {
    let essai = |autres: &[&str]| {
        let mut tous = vec!["--essai-fenetre", "--place", "0,0,800,600"];
        tous.extend(autres);
        match lire(&tous) {
            Lancement::EssaiFenetre(essai) => (essai.dossier, essai.second),
            autre => panic!("{autres:?} : {autre:?}"),
        }
    };
    let (a, b) = (PathBuf::from(r"D:\a"), PathBuf::from(r"D:\b"));
    assert_eq!(
        essai(&["--dossier", r"D:\a", "--second", "d:/b/"]),
        (Some(a), Some(b.clone()))
    );
    // Le premier panneau est alors sur le dossier de démarrage.
    assert_eq!(essai(&["--second", r"D:\b"]), (None, Some(b)));
    // Un dossier relatif part du dossier du lancement.
    let ici = std::env::current_dir().unwrap();
    assert_eq!(essai(&["--second", "sous"]).1, Some(ici.join("sous")));
}

#[test]
fn fenetre_d_essai_mal_ecrite_ne_retombe_jamais_sur_une_fenetre_ordinaire() {
    // Retombée sur `Ouvrir`, elle passerait sa demande à l'instance installée.
    let raison = |arguments: &[&str]| {
        let mut tous = vec!["--essai-fenetre"];
        tous.extend(arguments);
        match lire(&tous) {
            Lancement::EssaiFenetreImpossible(raison) => raison,
            autre => panic!("{arguments:?} : {autre:?}"),
        }
    };
    assert_eq!(
        raison(&[]),
        "--essai-fenetre sans --place x,y,largeur,hauteur"
    );
    assert_eq!(raison(&["--place"]), "--place sans valeur");
    assert_eq!(
        raison(&["--place", "--dossier", r"D:\a"]),
        "--place sans valeur"
    );
    for fausse in [
        "1,2,3",
        "1,2,3,4,5",
        "0,0,0,600",
        "0,0,800,-1",
        "a,0,800,600",
        "2147483000,0,1000,10",
    ] {
        assert_eq!(
            raison(&["--place", fausse]),
            format!(
                "--place {fausse} : x,y,largeur,hauteur attendus, en pixels physiques, \
                 largeur et hauteur positives"
            )
        );
    }
    let place = ["--place", "0,0,800,600"];
    let avec = |autres: &[&str]| {
        let mut arguments = place.to_vec();
        arguments.extend(autres);
        raison(&arguments)
    };
    assert_eq!(avec(&["--dossier"]), "--dossier sans dossier");
    assert_eq!(avec(&["--dossier", ""]), "--dossier sans dossier");
    assert_eq!(avec(&["--second"]), "--second sans dossier");
    assert_eq!(avec(&["--second", ""]), "--second sans dossier");
    assert_eq!(avec(&["--choisir"]), "--choisir sans nom");
    assert_eq!(
        avec(&["--choisir", "photo.jpg"]),
        "--choisir va avec --dossier"
    );
    for chemin in [
        r"sous\photo.jpg",
        "sous/photo.jpg",
        "..",
        r"C:\photo.jpg",
        "",
    ] {
        assert_eq!(
            avec(&["--dossier", r"D:\a", "--choisir", chemin]),
            format!("--choisir {chemin} : un nom du dossier est attendu, sans chemin")
        );
    }
    assert_eq!(avec(&["--apercu"]), "--apercu sans valeur");
    assert_eq!(avec(&["--instance"]), "--instance sans valeur");
    // Jamais le nom de l'instance installée : `--quit` l'arrêterait.
    for nom in ["", " ", "recif", "Recif"] {
        assert_eq!(
            avec(&["--instance", nom]),
            format!("--instance {nom} : un nom à elle est attendu")
        );
    }
    assert_eq!(
        avec(&["--rafale", "0"]),
        "--rafale 0 : un nombre positif est attendu"
    );
    assert_eq!(avec(&["--rafale", "3"]), "--rafale va avec --choisir");
    assert_eq!(avec(&["--cadence", "3"]), "--cadence va avec --rafale");
    assert_eq!(
        avec(&["--apercu", "peut-être"]),
        "--apercu peut-être : oui ou non est attendu"
    );
}

#[test]
fn la_rafale_a_sa_cadence_ou_celle_d_une_fleche_tenue() {
    let rafale = |autres: &[&str]| {
        let mut tous = vec!["--essai-fenetre", "--place", "0,0,800,600"];
        tous.extend(["--dossier", r"D:\a", "--choisir", "b", "--rafale", "3"]);
        tous.extend(autres);
        let Lancement::EssaiFenetre(essai) = lire(&tous) else {
            panic!("{autres:?}");
        };
        essai.rafale.map(|r| (r.nombre, r.cadence.as_millis()))
    };
    assert_eq!(rafale(&[]), Some((3, 30)));
    assert_eq!(rafale(&["--cadence", "4000"]), Some((3, 4000)));
}

#[test]
fn la_regle_des_5_minutes_ne_se_raccourcit_que_pour_l_essai() {
    let (essai, _) = lire_lancement(
        ["--essai-fenetre", "--place", "0,0,800,600", "--regle", "20"].map(OsString::from),
    );
    let Lancement::EssaiFenetre(essai) = essai else {
        panic!("{essai:?}");
    };
    assert_eq!(essai.regle, Some(std::time::Duration::from_secs(20)));
    let (lancement, avertissements) =
        lire_lancement(["--fond", "--regle", "20"].map(OsString::from));
    assert_eq!(lancement, Lancement::Fond);
    assert_eq!(avertissements, ["--regle sans --essai-fenetre : ignorée"]);
}

#[test]
fn fenetre_d_essai_et_un_chemin_seul_averti() {
    let (lancement, avertissements) = lire_lancement(
        ["--essai-fenetre", "--place", "0,0,800,600", r"E:\Visuels"].map(OsString::from),
    );
    assert!(
        matches!(&lancement, Lancement::EssaiFenetre(d) if d.dossier.is_none()),
        "{lancement:?}"
    );
    assert_eq!(
        avertissements,
        ["Chemin ignoré avec --essai-fenetre : le dossier se donne par --dossier"]
    );
}

#[test]
fn options_de_la_fenetre_d_essai_sans_elle_ignorees() {
    let (lancement, avertissements) = lire_lancement(
        [
            "--place",
            "0,0,800,600",
            "--dossier",
            r"D:\a",
            "--second",
            r"D:\b",
            "--choisir",
            "b",
            "--apercu",
            "oui",
            "--instance",
            "essai",
            "--rafale",
            "3",
            r"E:\Visuels",
        ]
        .map(OsString::from),
    );
    assert_eq!(lancement, Lancement::Ouvrir(Some(r"E:\Visuels".into())));
    assert_eq!(
        avertissements,
        [
            "--place sans --essai-fenetre : ignorée",
            "--dossier sans --essai-fenetre : ignorée",
            "--second sans --essai-fenetre : ignorée",
            "--choisir sans --essai-fenetre : ignorée",
            "--apercu sans --essai-fenetre : ignorée",
            "--instance sans --essai-fenetre : ignorée",
            "--rafale sans --essai-fenetre : ignorée"
        ]
    );
}

#[test]
fn fenetre_d_essai_verifiee_sur_le_disque_avant_toute_fenetre() {
    let dossier = tempfile::tempdir().unwrap();
    std::fs::write(dossier.path().join("photo.jpg"), b"x").unwrap();
    let demande = |dossier: Option<PathBuf>, choisir: Option<&str>| EssaiFenetre {
        place: Rect {
            gauche: 0,
            haut: 0,
            droite: 800,
            bas: 600,
        },
        dossier,
        second: None,
        choisir: choisir.map(OsString::from),
        apercu: None,
        instance: None,
        rafale: None,
        regle: None,
    };
    let ici = dossier.path().to_path_buf();
    assert_eq!(demande(None, None).verifier(), Ok(()));
    assert_eq!(demande(Some(ici.clone()), None).verifier(), Ok(()));
    assert_eq!(
        demande(Some(ici.clone()), Some("photo.jpg")).verifier(),
        Ok(())
    );
    let absent = demande(Some(ici.clone()), Some("absente.jpg"))
        .verifier()
        .unwrap_err();
    assert!(
        absent.starts_with("--choisir absente.jpg : absent de "),
        "{absent}"
    );
    let sans_dossier = demande(Some(ici.join("n'existe pas")), None)
        .verifier()
        .unwrap_err();
    assert!(sans_dossier.starts_with("--dossier "), "{sans_dossier}");
    // Un fichier n'est pas un dossier.
    let fichier = demande(Some(ici.join("photo.jpg")), None)
        .verifier()
        .unwrap_err();
    assert!(fichier.starts_with("--dossier "), "{fichier}");
}

#[test]
fn rendu_mal_ecrit_ne_retombe_jamais_sur_une_fenetre() {
    let raison = |arguments: &[&str]| match lire(arguments) {
        Lancement::RenduImpossible(raison) => raison,
        autre => panic!("{arguments:?} : {autre:?}"),
    };
    assert_eq!(raison(&["--rendu"]), "--rendu sans fichier");
    assert_eq!(raison(&["--rendu", r"D:\a.toml"]), "--sortie sans fichier");
    assert_eq!(
        raison(&["--rendu", r"D:\a.toml", "--sortie"]),
        "--sortie sans fichier"
    );
    let base = ["--rendu", r"D:\a.toml", "--sortie", r"D:\b.png"];
    let avec = |autres: &[&str]| {
        let mut arguments = base.to_vec();
        arguments.extend(autres);
        raison(&arguments)
    };
    assert_eq!(avec(&["--echelle"]), "--echelle sans valeur");
    assert_eq!(
        avec(&["--echelle", "0"]),
        "--echelle 0 : un nombre positif est attendu"
    );
    assert_eq!(
        avec(&["--echelle", "grand"]),
        "--echelle grand : un nombre positif est attendu"
    );
    assert_eq!(avec(&["--theme"]), "--theme sans valeur");
    assert_eq!(
        avec(&["--theme", "rose"]),
        "--theme rose : sombre ou clair est attendu"
    );
}

#[test]
fn une_option_n_est_jamais_prise_pour_la_valeur_de_la_precedente() {
    let raison = |arguments: &[&str]| match lire(arguments) {
        Lancement::RenduImpossible(raison) => raison,
        autre => panic!("{arguments:?} : {autre:?}"),
    };
    // `--sortie` reste une option : c'est le scénario qui manque.
    assert_eq!(
        raison(&["--rendu", "--sortie", r"D:\b.png"]),
        "--rendu sans fichier"
    );
    assert_eq!(
        raison(&["--rendu", r"D:\a.toml", "--sortie", "--theme", "clair"]),
        "--sortie sans fichier"
    );
    assert_eq!(
        raison(&[
            "--rendu",
            r"D:\a.toml",
            "--sortie",
            r"D:\b.png",
            "--echelle",
            "--theme",
            "clair"
        ]),
        "--echelle sans valeur"
    );
    // L'option qui suit est lue pour elle-même.
    let (lancement, avertissements) =
        lire_lancement(["--essai-defilement", "--fond"].map(OsString::from));
    assert_eq!(lancement, Lancement::Fond);
    assert_eq!(avertissements, ["--essai-defilement sans dossier : ignoré"]);
    // Un nom qui commence par « -- » s'écrit avec son dossier.
    assert_eq!(
        lire(&["--rendu", r".\--a.toml", "--sortie", r"D:\b.png"]),
        Lancement::Rendu {
            scenario: std::env::current_dir().unwrap().join("--a.toml"),
            sortie: r"D:\b.png".into(),
            echelle: None,
            theme: None,
        }
    );
}

#[test]
fn options_du_rendu_sans_rendu_ignorees() {
    let (lancement, avertissements) = lire_lancement(
        ["--theme", "clair", "--sortie", r"D:\b.png", r"E:\Visuels"].map(OsString::from),
    );
    assert_eq!(lancement, Lancement::Ouvrir(Some(r"E:\Visuels".into())));
    assert_eq!(
        avertissements,
        [
            "--sortie sans --rendu : ignorée",
            "--theme sans --rendu : ignorée"
        ]
    );
}

#[test]
fn sans_argument_le_dossier_de_demarrage() {
    assert_eq!(lire(&[]), Lancement::Ouvrir(None));
    assert_eq!(lire(&[""]), Lancement::Ouvrir(None));
}

#[test]
fn fond_et_quit() {
    assert_eq!(lire(&["--fond"]), Lancement::Fond);
    assert_eq!(lire(&["--quit"]), Lancement::Quitter);
    // --quit l'emporte, puis --fond.
    assert_eq!(lire(&["--fond", "--quit"]), Lancement::Quitter);
    assert_eq!(lire(&[r"E:\Visuels", "--fond"]), Lancement::Fond);
}

/// Prise pour rien, ou pour un chemin, elle ouvrirait une fenêtre dans l'instance installée.
#[test]
fn une_option_inconnue_n_ouvre_rien() {
    let refus = |option: &str| Lancement::OptionInconnue(format!("option inconnue : {option}"));
    for option in [
        "--help",
        "--inconnue",
        "--version",
        "-h",
        "-?",
        "/?",
        "--FOND",
    ] {
        assert_eq!(lire(&[option]), refus(option));
        assert_eq!(lire(&[option, r"E:\Visuels"]), refus(option));
        assert_eq!(lire(&[r"E:\Visuels", option]), refus(option));
        assert_eq!(lire(&["--fond", option]), refus(option));
    }
    // Un vrai nom qui commence ainsi s'écrit avec son dossier.
    assert!(matches!(lire(&[r".\--nom"]), Lancement::Ouvrir(Some(_))));
}

/// Tout ce que Windows, la porte et les scripts passent à Récif : un dossier, l'instance en fond, son arrêt, un rendu.
#[test]
fn ce_qu_envoient_la_porte_et_les_scripts_se_lit() {
    for (arguments, attendu) in [
        (&[][..], Lancement::Ouvrir(None)),
        (&["--fond"], Lancement::Fond),
        (&["--quit"], Lancement::Quitter),
        (&[r"C:\a b"], Lancement::Ouvrir(Some(r"C:\a b".into()))),
        (&["D:\\"], Lancement::Ouvrir(Some("D:\\".into()))),
        (
            &[r"\\serveur\partage"],
            Lancement::Ouvrir(Some(r"\\serveur\partage".into())),
        ),
        (
            &[r"C:\- dossier\--fond"],
            Lancement::Ouvrir(Some(r"C:\- dossier\--fond".into())),
        ),
    ] {
        assert_eq!(lire(arguments), attendu, "{arguments:?}");
    }
}

fn defilement(dossier: &str, place: Option<Rect>) -> Lancement {
    Lancement::EssaiDefilement {
        dossier: dossier.into(),
        place,
        vue: None,
    }
}

#[test]
fn essai_de_defilement_dans_une_vue() {
    let essai = |suite: &[&str]| lire(&[&["--essai-defilement", r"D:\essai"], suite].concat());
    let dans = |genre, mini| Lancement::EssaiDefilement {
        dossier: r"D:\essai".into(),
        place: None,
        vue: Some(Vue { genre, mini }),
    };
    assert_eq!(
        essai(&["--vue", "miniatures", "--taille", "260"]),
        dans(GenreVue::Miniatures, 260)
    );
    assert_eq!(
        essai(&["--vue", "miniatures"]),
        dans(GenreVue::Miniatures, 132)
    );
    assert_eq!(essai(&["--vue", "compacte"]), dans(GenreVue::Compacte, 132));
    for (suite, raison) in [
        (&["--vue", "tuiles"][..], "--vue tuiles"),
        (&["--vue"], "--vue"),
        (&["--vue", "miniatures", "--taille", "95"], "--taille 95"),
        (&["--vue", "details", "--taille", "132"], "--taille va avec"),
        (&["--taille", "132"], "--taille va avec"),
    ] {
        assert!(
            matches!(essai(suite), Lancement::EssaiFenetreImpossible(r) if r.starts_with(raison)),
            "{suite:?}"
        );
    }
}

#[test]
fn essai_de_defilement_a_une_place() {
    let place = Rect {
        gauche: 16,
        haut: 2200,
        droite: 1936,
        bas: 3240,
    };
    let avec = |place| ["--essai-defilement", r"D:\essai", "--place", place];
    assert_eq!(
        lire(&avec("16,2200,1920,1040")),
        defilement(r"D:\essai", Some(place))
    );
    // Mal écrite, il n'ouvre rien : sa fenêtre s'activerait.
    assert!(matches!(
        lire(&avec("16,2200")),
        Lancement::EssaiFenetreImpossible(raison) if raison.starts_with("--place 16,2200")
    ));
}

#[test]
fn essai_de_defilement_avec_son_dossier() {
    assert_eq!(
        lire(&["--essai-defilement", r"D:/essai/dix mille"]),
        defilement(r"D:\essai\dix mille", None)
    );
    // Il l'emporte sur --fond et sur un chemin, mais pas sur --quit.
    assert_eq!(
        lire(&["--fond", "--essai-defilement", r"D:\essai", r"E:\Visuels"]),
        defilement(r"D:\essai", None)
    );
    assert_eq!(
        lire(&["--essai-defilement", r"D:\essai", "--quit"]),
        Lancement::Quitter
    );
    // Sans dossier, l'option est ignorée.
    assert_eq!(lire(&["--essai-defilement"]), Lancement::Ouvrir(None));
    assert_eq!(lire(&["--essai-defilement", ""]), Lancement::Ouvrir(None));
}

#[test]
fn essai_de_recherche() {
    let essai = |suite: &[&str]| lire(&[&["--essai-recherche"], suite].concat());
    let attendu = |place| Lancement::EssaiRecherche {
        dossier: r"D:\essai\dix mille".into(),
        texte: "plan 2026".into(),
        place,
    };
    let demande = essai(&["D:/essai/dix mille", "plan 2026"]);
    assert_eq!(demande, attendu(None));
    assert_eq!(demande.nom_du_journal(NOM), "recif-essai.log");
    let place = Rect {
        gauche: 16,
        haut: 2200,
        droite: 1936,
        bas: 3240,
    };
    let posee = [
        "D:/essai/dix mille",
        "plan 2026",
        "--place",
        "16,2200,1920,1040",
    ];
    assert_eq!(essai(&posee), attendu(Some(place)));
    // Mal écrit, il n'ouvre rien : ni fenêtre qui s'active, ni demande à l'instance installée.
    for suite in [
        &[][..],
        &[r"D:\essai"],
        &[r"D:\essai", "--place", "16,2200,1920,1040"],
        &[r"D:\essai", " "],
        &[r"D:\essai", "plan", "--place", "16,2200"],
    ] {
        assert!(
            matches!(essai(suite), Lancement::EssaiFenetreImpossible(_)),
            "{suite:?}"
        );
    }
    assert_eq!(essai(&[r"D:\essai", "plan", "--quit"]), Lancement::Quitter);
}

#[test]
fn essai_d_un_gros_lot() {
    let essai = |suite: &[&str]| lire(&[&["--essai-lot"], suite].concat());
    let attendu = |place, masquee| Lancement::EssaiLot {
        dossier: r"D:\essai".into(),
        place,
        masquee,
    };
    assert_eq!(essai(&["D:/essai"]), attendu(None, false));
    assert_eq!(essai(&["D:/essai"]).nom_du_journal(NOM), "recif-essai.log");
    let place = Rect {
        gauche: 16,
        haut: 2200,
        droite: 1936,
        bas: 3240,
    };
    assert_eq!(
        essai(&["D:/essai", "--place", "16,2200,1920,1040", "--masquee"]),
        attendu(Some(place), true)
    );
    for suite in [&[][..], &[r"D:\essai", "--place", "16,2200"]] {
        assert!(
            matches!(essai(suite), Lancement::EssaiFenetreImpossible(_)),
            "{suite:?}"
        );
    }
    assert_eq!(essai(&[r"D:\essai", "--quit"]), Lancement::Quitter);
}

#[test]
fn essai_d_une_page() {
    let essai = |suite: &[&str]| lire(&[&["--essai-page"], suite].concat());
    let attendu = |page, place| Lancement::EssaiPage { page, place };
    assert_eq!(essai(&["projets"]), attendu(IdPage::projets(), None));
    assert_eq!(essai(&["projets"]).nom_du_journal(NOM), "recif-essai.log");
    let place = Rect {
        gauche: 16,
        haut: 2200,
        droite: 1936,
        bas: 3240,
    };
    assert_eq!(
        essai(&["Jeux", "--place", "16,2200,1920,1040"]),
        attendu(IdPage::jeux(), Some(place))
    );
    // Mal écrit, il n'ouvre rien ; une page créée n'a pas d'objectif.
    for suite in [
        &[][..],
        &["musique"],
        &["--place", "16,2200,1920,1040"],
        &["jeux", "--place", "16,2200"],
    ] {
        assert!(
            matches!(essai(suite), Lancement::EssaiFenetreImpossible(_)),
            "{suite:?}"
        );
    }
    assert_eq!(essai(&["jeux", "--quit"]), Lancement::Quitter);
}

#[test]
fn essai_de_win_e() {
    assert_eq!(lire(&["--essai-win-e"]), Lancement::EssaiWinE);
    assert_eq!(Lancement::EssaiWinE.nom_du_journal(NOM), "recif-essai.log");
    assert_eq!(lire(&["--essai-win-e", "--fond"]), Lancement::EssaiWinE);
    assert_eq!(lire(&["--essai-win-e", "--quit"]), Lancement::Quitter);
}

#[test]
fn chemin_normalise_comme_une_saisie() {
    assert_eq!(
        lire(&[r"E:/Reçus/a b/"]),
        Lancement::Ouvrir(Some(r"E:\Reçus\a b".into()))
    );
    assert_eq!(
        lire(&["\"d:/ATELIER\""]),
        Lancement::Ouvrir(Some(r"D:\ATELIER".into()))
    );
    assert_eq!(lire(&["e:"]), Lancement::Ouvrir(Some(r"E:\".into())));
}

#[test]
fn un_pourcent_d_un_nom_reste_tel_quel() {
    // Le shell (cmd, l'Explorateur, un raccourci) a déjà développé les variables : un `%`
    // de la ligne de commande est celui d'un nom, ici un dossier nommé « %TEMP% ».
    let dossier = tempfile::tempdir().unwrap();
    let litteral = dossier.path().join("%TEMP%");
    std::fs::create_dir(&litteral).unwrap();
    let texte = litteral.to_string_lossy().into_owned();
    assert_eq!(lire(&[&texte]), Lancement::Ouvrir(Some(litteral)));
}

#[test]
fn chemin_relatif_rendu_absolu_depuis_le_dossier_du_lancement() {
    let ici = std::env::current_dir().unwrap();
    assert_eq!(lire(&["sous"]), Lancement::Ouvrir(Some(ici.join("sous"))));
    let parent = ici.parent().unwrap().to_path_buf();
    assert_eq!(lire(&[".."]), Lancement::Ouvrir(Some(parent)));
}

#[test]
fn chemin_de_lancement_hors_unicode() {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    // a, U+D800 seul, b : l'argument passe intact jusqu'à `Lancement::Ouvrir`, sans la
    // normalisation d'une saisie (la lettre de disque garde sa casse).
    let casse = OsString::from_wide(&[0x61, 0xD800, 0x62]);
    let mut brut = OsString::from("d:/Jeux/");
    brut.push(&casse);
    let (lancement, _) = lire_lancement([brut.clone()]);
    let Lancement::Ouvrir(Some(chemin)) = lancement else {
        panic!("{lancement:?}");
    };
    assert!(chemin.is_absolute());
    assert!(chemin.to_string_lossy().starts_with("d:"));
    assert!(
        chemin
            .as_os_str()
            .encode_wide()
            .eq(std::path::absolute(&brut)
                .unwrap()
                .as_os_str()
                .encode_wide())
    );
    assert_eq!(chemin.file_name(), Some(casse.as_os_str()));
    // Un nom relatif non Unicode reste lui aussi tel quel, sous le dossier du lancement.
    let (lancement, _) = lire_lancement([casse.clone()]);
    assert_eq!(
        lancement,
        Lancement::Ouvrir(Some(std::env::current_dir().unwrap().join(&casse)))
    );
}

#[test]
fn mesure_d_un_outil() {
    let attendus = [
        ("lot", Outil::Lot),
        ("archives", Outil::Archives),
        ("doublons", Outil::Doublons),
        ("etiquettes", Outil::Etiquettes),
    ];
    for (nom, outil) in attendus {
        let lancement = lire(&["--essai-outils", nom, "--fond", r"D:\a"]);
        assert_eq!(lancement, Lancement::EssaiOutils(outil));
        assert_eq!(lancement.nom_du_journal(NOM), "recif-essai.log");
    }
    // Jamais une fenêtre ordinaire : la demande partirait à l'instance installée.
    for mal_ecrit in [&["--essai-outils"][..], &["--essai-outils", "musique"]] {
        assert!(matches!(
            lire(mal_ecrit),
            Lancement::EssaiFenetreImpossible(_)
        ));
    }
}
