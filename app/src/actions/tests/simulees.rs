//! Les opérations simulées : rien ne touche au disque.

use super::*;

#[test]
fn rien_a_coller() {
    let mut b = simule();
    b.fictif.texte.replace(Some("x".into()));
    let _ = b.chantier.coller(FENETRE, PathBuf::from(r"C:\d"));
    let suites = b.au_repos();
    assert_eq!(
        avis(&suites),
        ["Rien à coller : le presse-papiers ne contient pas de fichiers."]
    );
    assert!(b.fictif.demandes.borrow().is_empty());
}

#[test]
fn presse_papiers_occupe() {
    let mut b = simule();
    b.fictif.presse_papiers.replace(Some(Fichiers {
        chemins: vec![PathBuf::from(r"C:\a\x.txt")],
        coupes: false,
        d_ailleurs: true,
    }));
    b.fictif.panne.replace(Some(ErreurPressePapiers::Occupe));
    let _ = b.chantier.coller(FENETRE, PathBuf::from(r"C:\d"));
    let suites = b.au_repos();
    assert_eq!(
        avis(&suites),
        ["Le presse-papiers est occupé par une autre appli. Réessayer dans un instant."]
    );
    assert!(b.fictif.demandes.borrow().is_empty());
}

#[test]
fn presse_papiers_injoignable() {
    let mut b = simule();
    b.fictif
        .panne
        .replace(Some(ErreurPressePapiers::Injoignable));
    let _ = b.chantier.coller(FENETRE, PathBuf::from(r"C:\d"));
    let suites = b.au_repos();
    assert_eq!(
        avis(&suites),
        [
            "Les fichiers copiés ne sont plus disponibles : l'appli qui les a copiés a été \
             fermée."
        ]
    );
    assert!(b.fictif.demandes.borrow().is_empty());
}

/// Un autre programme lirait « a » : rien n'est posé, ni coupé.
#[test]
fn un_nom_que_windows_change_ne_va_pas_au_presse_papiers() {
    let mut b = simule();
    let (x, change) = (
        PathBuf::from(r"C:\a\x.txt"),
        PathBuf::from(r"C:\a\d.\y.txt"),
    );
    let refus = |geste: &str| {
        let (d, y) = (citer("d."), citer("y.txt"));
        let raison = format!("Windows ne sait pas nommer {d}, un dossier au-dessus de {y}");
        [format!("Rien n'a été {geste} : {raison}.")]
    };
    let deux = || vec![x.clone(), change.clone()];
    let copie = b.chantier.copier(FENETRE, deux());
    assert_eq!(avis(&copie), refus("copié"));
    let coupe = b.chantier.couper(FENETRE, deux());
    assert_eq!(avis(&coupe), refus("coupé"));
    assert!(b.fictif.presse_papiers.borrow().is_none());
    assert!(!b.chantier.est_coupe(&x));
}

#[test]
fn copier_avec_presse_papiers_occupe() {
    let mut b = simule();
    b.fictif.panne.replace(Some(ErreurPressePapiers::Occupe));
    let x = PathBuf::from(r"C:\a\x.txt");
    let occupe = "Le presse-papiers est occupé par une autre appli. Réessayer dans un instant.";
    assert_eq!(avis(&b.chantier.copier(FENETRE, vec![x.clone()])), [occupe]);
    let coupe = b.chantier.couper(FENETRE, vec![x.clone()]);
    assert_eq!(
        coupe,
        [Suite::Avis {
            fenetre: FENETRE,
            texte: occupe.into()
        }]
    );
    assert!(!b.chantier.est_coupe(&x), "rien n'est marqué coupé");
    assert_eq!(avis(&b.chantier.copier_chemin(FENETRE, vec![x])), [occupe]);
}

#[test]
fn annuler_pendant_une_operation_est_refuse() {
    let mut b = simule();
    let refus = "Une opération est en cours : Ctrl+Z après sa fin.";
    assert_eq!(avis(&b.chantier.annuler(FENETRE)), ["Rien à annuler."]);
    let _ = b
        .chantier
        .supprimer(FENETRE, vec![PathBuf::from(r"C:\d\v.txt")], false);
    b.au_repos();
    let avant = Some("la suppression de 1 élément".to_owned());
    assert_eq!(b.chantier.annulable(), avant);

    // Pendant la lecture d'un collage, déjà.
    let _ = b
        .chantier
        .copier(FENETRE, vec![PathBuf::from(r"C:\a\x.txt")]);
    b.fictif.retenir.set(true);
    let _ = b.chantier.coller(FENETRE, PathBuf::from(r"C:\b"));
    assert_eq!(avis(&b.chantier.annuler(FENETRE)), [refus]);

    // Puis pendant la copie elle-même.
    b.deja_la();
    let en_cours = b.chantier.en_cours(FENETRE).expect("une copie en cours");
    assert_eq!(en_cours.genre, GenreOperation::Copie);
    assert_eq!(en_cours.libelle, "Copie de 1 élément");
    assert_eq!(en_cours.autres, 0);
    assert_eq!(b.chantier.en_cours(FENETRE + 1), None, "une autre fenêtre");
    assert_eq!(avis(&b.chantier.annuler(FENETRE)), [refus]);
    assert_eq!(b.chantier.annulable(), avant, "journal inchangé");

    b.fictif.finir();
    let suites = b.au_repos();
    assert_eq!(b.chantier.en_cours(FENETRE), None);
    assert!(suites.contains(&Suite::Progression { fenetre: FENETRE }));
    assert_eq!(
        b.chantier.annulable().as_deref(),
        Some("la copie de 1 élément")
    );
}

#[test]
fn arreter_une_operation() {
    let mut b = simule();
    b.fictif.retenir.set(true);
    let _ = b.chantier.deposer(depot(
        vec![PathBuf::from(r"C:\a\x.txt")],
        PathBuf::from(r"C:\b"),
        EffetsDepot::COPIE,
    ));
    let _ = b
        .chantier
        .supprimer(FENETRE, vec![PathBuf::from(r"C:\a\y.txt")], false);
    b.deja_la();
    let premiere = b.chantier.en_cours(FENETRE).unwrap();
    assert_eq!(premiere.autres, 1, "la plus ancienne, et une autre");
    b.chantier.arreter(premiere.id);
    b.fictif.finir();
    let suites = b.au_repos();
    assert_eq!(
        avis(&suites),
        [
            "Copie arrêtée.",
            "1 élément mis à la corbeille. Ctrl+Z pour annuler."
        ]
    );
}

#[test]
fn corbeille_partielle() {
    let mut b = simule();
    let (x, y) = (PathBuf::from(r"C:\d\x.txt"), PathBuf::from(r"C:\d\y.txt"));
    let element_y = ALaCorbeille {
        origine: y.clone(),
        dans_la_corbeille: r"C:\$Recycle.Bin\S\$Ry.txt".into(),
    };
    b.fictif.bilans.borrow_mut().push_back(Bilan {
        faite: Some(Faite::Corbeille {
            elements: vec![element_y],
        }),
        effaces: vec![x.clone()],
        ..Bilan::default()
    });
    let _ = b.chantier.supprimer(FENETRE, vec![x.clone(), y], false);
    let suites = b.au_repos();
    assert_eq!(
        avis(&suites),
        [
            "1 élément mis à la corbeille. Ctrl+Z pour annuler. 1 élément supprimé \
             définitivement : Windows ne pouvait pas le mettre à la corbeille."
        ]
    );
    assert_eq!(
        b.chantier.annulable().as_deref(),
        Some("la suppression de 1 élément")
    );

    // Tout effacé pour de bon : rien n'entre au journal.
    let z = PathBuf::from(r"C:\d\z.txt");
    b.fictif.bilans.borrow_mut().push_back(Bilan {
        effaces: vec![x.clone(), z.clone()],
        ..Bilan::default()
    });
    let _ = b.chantier.supprimer(FENETRE, vec![x, z], false);
    let suites = b.au_repos();
    assert_eq!(
        avis(&suites),
        [
            "2 éléments supprimés définitivement : Windows ne pouvait pas les mettre à la \
             corbeille."
        ]
    );
    assert_eq!(
        b.chantier.annulable().as_deref(),
        Some("la suppression de 1 élément")
    );
}

#[test]
fn supprimer_definitivement_ne_s_annule_pas() {
    let mut b = simule();
    let cibles: Vec<PathBuf> = ["x", "y", "z"]
        .iter()
        .map(|n| PathBuf::from(format!(r"C:\d\{n}.txt")))
        .collect();
    let _ = b.chantier.supprimer(FENETRE, cibles.clone(), true);
    let suites = b.au_repos();
    assert_eq!(avis(&suites), ["3 éléments supprimés définitivement."]);
    assert_eq!(*b.fictif.demandes.borrow(), [Demande::Supprimer { cibles }]);
    assert_eq!(b.chantier.annulable(), None);
}

/// L'avis de la suppression de `x`, `y` et `z` qui finit sur `bilan` ; `restes` y sont encore.
fn avis_de_la_suppression(definitif: bool, restes: &[&str], bilan: Bilan) -> Vec<String> {
    let mut b = simule();
    let en_chemins = |noms: &[&str]| -> Vec<PathBuf> {
        (noms.iter().map(|n| Path::new(r"C:\d").join(n))).collect()
    };
    b.fictif.bilans.borrow_mut().push_back(Bilan {
        restes: en_chemins(restes),
        ..bilan
    });
    let cibles = en_chemins(&["x", "y", "z"]);
    let _ = b.chantier.supprimer(FENETRE, cibles, definitif);
    avis(&b.au_repos())
}

#[test]
fn une_suppression_n_annonce_que_ce_qui_est_supprime() {
    // « Ignorer » dans la boîte de Windows : ni erreur ni arrêt.
    let sautes = |sautes, avance| Bilan {
        sautes,
        avance,
        ..Bilan::default()
    };
    let dit = |restes: &[&str], bilan| avis_de_la_suppression(true, restes, bilan);
    assert_eq!(
        dit(&["y"], sautes(1, true)),
        ["2 éléments supprimés définitivement, 1 encore là."]
    );
    assert_eq!(
        dit(&["x", "y", "z"], sautes(3, false)),
        ["Rien n'a été supprimé."]
    );
    // Des dossiers vidés en partie.
    assert_eq!(
        dit(&["x", "y", "z"], sautes(3, true)),
        ["Suppression incomplète : 3 éléments encore là."]
    );
}

#[test]
fn une_suppression_dont_windows_n_a_pas_tout_dit_l_avoue() {
    let tus = |tus| Bilan {
        tus,
        avance: true,
        ..Bilan::default()
    };
    assert_eq!(
        avis_de_la_suppression(true, &["y"], tus(1)),
        ["2 éléments supprimés définitivement, 1 encore là. Récif n'a pas pu tout vérifier."]
    );
    assert_eq!(
        avis_de_la_suppression(true, &[], tus(1)),
        ["3 éléments supprimés définitivement. Récif n'a pas pu tout vérifier."]
    );
    assert_eq!(
        avis_de_la_suppression(false, &["x", "y", "z"], tus(3)),
        ["Récif n'a pas pu tout vérifier."]
    );
}

/// `cargo test --release -p recif --bin recif envoi_de_cinquante -- --ignored --nocapture`.
#[test]
#[ignore = "mesure, à lancer à la main"]
fn envoi_de_cinquante_mille_doublons_mesure() {
    let ou = |i: usize| {
        format!(
            r"C:\Photos\Sauvegarde du téléphone\{}\IMG_{i:08}.jpg",
            i % 300
        )
    };
    let cibles: Vec<PathBuf> = (0..50_000).map(|i| ou(i).into()).collect();
    // Le fil d'opération refusé d'abord : le fictif écrirait sinon chaque chemin au journal.
    for refuser in [true, false] {
        let mut b = simule();
        b.fictif.refuser.set(refuser);
        let debut = Instant::now();
        let cibles = cibles.clone();
        let ms = debut.elapsed().as_secs_f64() * 1000.0;
        // Refusée, l'opération copie les chemins une fois de plus, pour les rendre.
        println!("MESURE copier les chemins : {ms:.2} ms");
        let debut = Instant::now();
        let _ = b
            .chantier
            .jeter_des_doublons(FENETRE.into(), cibles, Garants::default(), 1);
        let ms = debut.elapsed().as_secs_f64() * 1000.0;
        println!("MESURE demander, refusé {refuser} : {ms:.2} ms");
        while b.chantier.occupe() {
            let nouvelle = b.reception.recv_timeout(GARDE_FOU).unwrap();
            let debut = Instant::now();
            let suites = b.chantier.recevoir(nouvelle);
            let ms = debut.elapsed().as_secs_f64() * 1000.0;
            println!("MESURE recevoir : {ms:.2} ms, {} suites", suites.len());
        }
    }
}

/// Une suppression dont la boîte est ouverte ailleurs passe après ce que les doublons jettent avant elle.
#[test]
fn les_doublons_se_rangent_parmi_les_autres() {
    let mut b = simule();
    b.fictif.retenir.set(true);
    let cible = PathBuf::from(r"C:\a\x.txt");
    let reservee = b
        .chantier
        .reserver_la_suppression(FENETRE, vec![cible.clone()]);
    let _ =
        b.chantier
            .jeter_des_doublons(FENETRE.into(), vec![cible.clone()], Garants::default(), 1);
    let _ = b.chantier.confirmer_la_reserve(reservee);
    let _ = b.deja_la();
    let corbeille = Demande::Corbeille {
        cibles: vec![cible],
    };
    assert_eq!(
        *b.fictif.demandes.borrow(),
        std::slice::from_ref(&corbeille)
    );
    // Eux seuls n'effacent jamais rien pour de bon : une suppression ordinaire garde la question de Windows.
    let _ = b
        .chantier
        .supprimer(FENETRE, vec![r"C:\b\y.txt".into()], false);
    let _ = b.deja_la();
    assert_eq!(b.fictif.demandes.borrow().len(), 2);
    assert_eq!(*b.fictif.corbeille_ou_rien.borrow(), [corbeille]);
}

#[test]
fn une_mise_a_la_corbeille_toute_ignoree_le_dit() {
    let ignores = Bilan {
        sautes: 3,
        ..Bilan::default()
    };
    assert_eq!(
        avis_de_la_suppression(false, &["x", "y", "z"], ignores),
        ["Rien n'a été mis à la corbeille."]
    );
}

#[test]
fn une_operation_qui_ne_peut_pas_commencer() {
    let mut b = simule();
    b.fictif.refuser.set(true);
    let cibles: Vec<PathBuf> = ["x", "y", "z"]
        .iter()
        .map(|n| PathBuf::from(format!(r"C:\d\{n}.txt")))
        .collect();
    let _ = b.chantier.supprimer(FENETRE, cibles, false);
    let suites = b.au_repos();
    assert_eq!(
        avis(&suites),
        ["L'opération n'a pas pu commencer (fil d'opération refusé (essai))."]
    );
    assert!(suites.ends_with(&[Suite::Progression { fenetre: FENETRE }, Suite::Occupation]));
    assert_eq!(b.chantier.en_cours(FENETRE), None);
    assert!(!b.chantier.occupe());
    assert_eq!(b.chantier.annulable(), None);
}

#[test]
fn un_inverse_qui_ne_peut_pas_commencer_reste_a_faire() {
    let mut b = simule();
    let _ = b
        .chantier
        .supprimer(FENETRE, vec![PathBuf::from(r"C:\d\x.txt")], false);
    b.au_repos();
    assert_eq!(
        b.chantier.annulable().as_deref(),
        Some("la suppression de 1 élément")
    );
    b.fictif.refuser.set(true);
    let _ = b.chantier.annuler(FENETRE);
    let suites = b.au_repos();
    assert_eq!(
        avis(&suites),
        ["L'opération n'a pas pu commencer (fil d'opération refusé (essai))."]
    );
    // Rien n'a été défait : Ctrl+Z le défera encore.
    assert_eq!(
        b.chantier.annulable().as_deref(),
        Some("la suppression de 1 élément")
    );
    b.fictif.refuser.set(false);
    let _ = b.chantier.annuler(FENETRE);
    let suites = b.au_repos();
    assert_eq!(avis(&suites), ["Annulé : la suppression de 1 élément."]);
    assert_eq!(b.chantier.annulable(), None);
}

#[test]
fn la_ligne_d_une_annulation_contracte_l_article() {
    // « Annulation du déplacement… », et non « de le déplacement » ; l'avis de fin et le menu
    // gardent l'article seul (`annulation::Libelle`).
    let mut b = simule();
    let _ = b.chantier.deposer(depot(
        vec![PathBuf::from(r"C:\a\x.txt")],
        PathBuf::from(r"C:\b"),
        EffetsDepot::DEPLACEMENT,
    ));
    b.au_repos();
    assert_eq!(
        b.chantier.annulable().as_deref(),
        Some("le déplacement de 1 élément")
    );
    b.fictif.retenir.set(true);
    let _ = b.chantier.annuler(FENETRE);
    b.deja_la();
    let en_cours = b.chantier.en_cours(FENETRE).expect("l'annulation en cours");
    assert_eq!(en_cours.libelle, "Annulation du déplacement de 1 élément");
    b.fictif.finir();
    let suites = b.au_repos();
    assert_eq!(avis(&suites), ["Annulé : le déplacement de 1 élément."]);
}

#[test]
fn deplacement_et_suppression_arretes() {
    let mut b = simule();
    b.fictif.retenir.set(true);
    let _ = b.chantier.deposer(depot(
        vec![PathBuf::from(r"C:\a\x.txt")],
        PathBuf::from(r"C:\b"),
        EffetsDepot::DEPLACEMENT,
    ));
    let _ = b
        .chantier
        .supprimer(FENETRE, vec![PathBuf::from(r"C:\a\y.txt")], true);
    b.deja_la();
    let deplacement = b.chantier.en_cours(FENETRE).unwrap();
    assert_eq!(deplacement.genre, GenreOperation::Deplacement);
    b.chantier.arreter(deplacement.id);
    b.fictif.finir();
    let suites = b.au_repos();
    assert_eq!(
        avis(&suites),
        ["Déplacement arrêté.", "1 élément supprimé définitivement."],
        "seule l'opération arrêtée l'est"
    );
    let _ = b
        .chantier
        .supprimer(FENETRE, vec![PathBuf::from(r"C:\a\z.txt")], true);
    b.deja_la();
    let suppression = b.chantier.en_cours(FENETRE).unwrap();
    assert_eq!(suppression.genre, GenreOperation::Suppression);
    b.chantier.arreter(suppression.id);
    b.fictif.finir();
    let suites = b.au_repos();
    assert_eq!(
        avis(&suites),
        ["Suppression arrêtée : rien n'a été supprimé."]
    );
    assert_eq!(b.chantier.annulable(), None, "rien ne s'inscrit");
}

#[test]
fn deux_fenetres_chacune_ses_avis_et_ses_choix() {
    let mut b = simule();
    let autre = FENETRE + 1;
    b.fictif.retenir.set(true);
    let _ = b.chantier.deposer(depot(
        vec![PathBuf::from(r"C:\a\x.txt")],
        PathBuf::from(r"C:\b"),
        EffetsDepot::COPIE,
    ));
    let _ = b.chantier.creer(
        autre,
        PathBuf::from(r"C:\c"),
        Genre::Dossier,
        OsString::from("Nouveau dossier"),
    );
    let _ = b
        .chantier
        .supprimer(autre, vec![PathBuf::from(r"C:\c\y.txt")], false);
    b.deja_la();
    assert_eq!(
        b.chantier.en_cours(FENETRE).map(|o| o.autres),
        Some(0),
        "chacune ses opérations"
    );
    assert_eq!(b.chantier.en_cours(autre).map(|o| o.autres), Some(1));
    b.fictif.finir();
    let suites = b.au_repos();
    let mut avis_par_fenetre = Vec::new();
    let mut choix_par_fenetre = Vec::new();
    for suite in &suites {
        match suite {
            Suite::Avis { fenetre, texte } => avis_par_fenetre.push((*fenetre, texte.clone())),
            Suite::Arrivee { fenetre, avis, .. } => avis_par_fenetre.push((*fenetre, arrive(avis))),
            Suite::Choisir {
                fenetre,
                chemins,
                renommer,
                ..
            } => choix_par_fenetre.push((*fenetre, chemins.clone(), *renommer)),
            _ => {}
        }
    }
    assert_eq!(
        avis_par_fenetre,
        [
            (FENETRE, "1 élément copié ici.".to_owned()),
            (
                autre,
                "1 élément mis à la corbeille. Ctrl+Z pour annuler.".to_owned()
            ),
        ]
    );
    assert_eq!(
        choix_par_fenetre,
        [
            (FENETRE, vec![PathBuf::from(r"C:\b\x.txt")], false),
            (autre, vec![PathBuf::from(r"C:\c\Nouveau dossier")], true),
        ]
    );
}

#[test]
fn copier_le_chemin_oublie_les_coupes() {
    let mut b = simule();
    let x = PathBuf::from(r"C:\d\x.txt");
    let _ = b.chantier.couper(FENETRE, vec![x.clone()]);
    assert!(b.chantier.est_coupe(&x));
    let suites = b.chantier.copier_chemin(FENETRE, vec![x.clone()]);
    assert!(suites.contains(&Suite::Coupes), "les listes se redessinent");
    assert!(!b.chantier.est_coupe(&x), "le texte a pris leur place");
}

/// Ctrl+A puis Ctrl+X sur 20 000 fichiers : chaque ligne montrée demande `est_coupe`, sur le
/// fil de l'interface. Le temps d'un écran de 40 lignes s'écrit (`-- --nocapture`) pour être
/// comparé ; l'assertion ne porte que sur les réponses, pas sur un seuil de temps.
#[test]
fn est_coupe_sur_un_ecran_parmi_vingt_mille_coupes() {
    let mut b = simule();
    let dossier = PathBuf::from(r"C:\Grand dossier");
    let coupes: Vec<PathBuf> = (0..20_000)
        .map(|i| dossier.join(format!("Fichier {i:05}.txt")))
        .collect();
    let _ = b.chantier.couper(FENETRE, coupes);
    // Une ligne sur deux est coupée (écrite dans une autre casse), l'autre non : celles-là
    // parcourent tout.
    let lignes: Vec<PathBuf> = (0..40)
        .map(|i| {
            if i % 2 == 0 {
                dossier.join(format!("FICHIER {:05}.TXT", i * 400))
            } else {
                dossier.join(format!("Fichier {i:05}.md"))
            }
        })
        .collect();
    let debut = Instant::now();
    let reponses: Vec<bool> = lignes.iter().map(|l| b.chantier.est_coupe(l)).collect();
    let duree = debut.elapsed();
    eprintln!("est_coupe, 40 lignes parmi 20 000 coupés : {duree:?}");
    let attendu: Vec<bool> = (0..40).map(|i| i % 2 == 0).collect();
    assert_eq!(reponses, attendu);
}

#[test]
fn copier_un_chemin_hors_unicode_tel_quel() {
    let mut b = simule();
    let nom = OsString::from_wide(&[0x61, 0xD800, 0x62]);
    let chemin = Path::new(r"C:\d").join(&nom);
    let suites = b.chantier.copier_chemin(FENETRE, vec![chemin.clone()]);
    assert_eq!(avis(&suites), ["Chemin copié."]);
    let mut attendu = OsString::from("\"");
    attendu.push(&chemin);
    attendu.push("\"");
    assert_eq!(
        b.fictif.texte.borrow().as_deref(),
        Some(attendu.as_os_str()),
        "la moitié de paire isolée passe telle quelle"
    );
}

#[test]
fn le_chantier_dit_quand_il_travaille() {
    let mut b = simule();
    b.fictif.retenir.set(true);
    let x = || vec![PathBuf::from(r"C:\d\x.txt")];
    assert_eq!(
        b.chantier.supprimer(FENETRE, x(), false),
        [Suite::Occupation]
    );
    assert!(b.chantier.occupe(), "au travail");
    // Déjà au travail : rien de nouveau à dire.
    assert_eq!(b.chantier.supprimer(FENETRE, x(), false), []);
    b.deja_la();
    b.fictif.retenir.set(false); // La seconde, liée à la première, part à sa fin (R668).
    b.fictif.finir();
    let suites = b.au_repos();
    let occupations = suites
        .iter()
        .filter(|s| matches!(s, Suite::Occupation))
        .count();
    assert_eq!(occupations, 1, "une seule nouvelle, après la dernière");
    assert!(!b.chantier.occupe(), "au repos");
    // Une lecture du presse-papiers compte aussi.
    assert_eq!(
        b.chantier.coller(FENETRE, PathBuf::from(r"C:\d")),
        [Suite::Occupation]
    );
    assert!(b.chantier.occupe(), "la lecture au travail");
    assert!(b.au_repos().contains(&Suite::Occupation));
    assert!(!b.chantier.occupe());
}

#[test]
fn les_travaux_en_cours_se_disent_et_rien_ne_se_note() {
    let mut b = simule();
    assert!(b.chantier.libelles_en_cours().is_empty(), "au repos");
    b.fictif.retenir.set(true);
    let _ = b.chantier.deposer(depot(
        vec![PathBuf::from(r"C:\a\x.txt")],
        PathBuf::from(r"C:\b"),
        EffetsDepot::DEPLACEMENT,
    ));
    b.deja_la();
    // Une opération lancée ensuite compte aussi : --quit attend toutes (R126).
    let _ = b
        .chantier
        .supprimer(FENETRE, vec![PathBuf::from(r"C:\a\y.txt")], false);
    b.deja_la();
    assert_eq!(
        b.chantier.libelles_en_cours(),
        [
            "Déplacement de 1 élément".to_owned(),
            "Mise à la corbeille de 1 élément".to_owned()
        ]
    );
    // Les deux finissent : le chantier dit seulement qu'il est au repos. Aucun arrêt n'a été
    // noté, aucun ne part tout seul (R136).
    b.fictif.finir();
    let suites = b.au_repos();
    assert!(suites.ends_with(&[Suite::Occupation]));
    assert!(!b.chantier.occupe());
    assert!(b.chantier.libelles_en_cours().is_empty());
}

#[test]
fn echecs_d_un_collage() {
    let mut b = simule();
    let _ = b.chantier.copier(
        FENETRE,
        vec![PathBuf::from(r"C:\a\x.txt"), PathBuf::from(r"C:\a\y.txt")],
    );
    b.fictif.bilans.borrow_mut().push_back(Bilan {
        erreurs: vec!["« x.txt » : refusé.".into(), "« y.txt » : refusé.".into()],
        ..Bilan::default()
    });
    let _ = b.chantier.coller(FENETRE, PathBuf::from(r"C:\b"));
    let suites = b.au_repos();
    assert_eq!(
        avis(&suites),
        ["2 éléments n'ont pas pu être copiés : « x.txt » : refusé."]
    );
    assert_eq!(b.chantier.annulable(), None);
}

#[test]
fn couper_coller_avec_un_element_saute_rend_la_liste_lue() {
    // Un conflit ignoré : seul x est déplacé. Le presse-papiers est vidé quand même, car il
    // reçoit la liste lue au collage (R107), et non ce qui a été fait.
    let mut b = simule();
    let (x, y) = (PathBuf::from(r"C:\a\x.txt"), PathBuf::from(r"C:\a\y.txt"));
    let _ = b.chantier.couper(FENETRE, vec![x.clone(), y.clone()]);
    b.fictif.bilans.borrow_mut().push_back(Bilan {
        faite: Some(Faite::Deplacement {
            paires: vec![(x.clone(), PathBuf::from(r"C:\b\x.txt"))],
        }),
        crees: vec![PathBuf::from(r"C:\b\x.txt")],
        ..Bilan::default()
    });
    let _ = b.chantier.coller(FENETRE, PathBuf::from(r"C:\b"));
    let suites = b.au_repos();
    assert_eq!(avis(&suites), ["1 élément déplacé ici."]);
    assert!(b.fictif.presse_papiers.borrow().is_none());
    assert!(!b.chantier.est_coupe(&y));
    assert_eq!(
        *b.fictif.demandes.borrow(),
        [Demande::Deplacer {
            sources: vec![x, y],
            dossier: PathBuf::from(r"C:\b")
        }]
    );
}

#[test]
fn le_presse_papiers_d_une_autre_appli_oublie_les_coupes() {
    let mut b = simule();
    let x = PathBuf::from(r"C:\a\x.txt");
    let _ = b.chantier.couper(FENETRE, vec![x.clone()]);
    // Notre propre pose ne change rien.
    assert!(b.chantier.presse_papiers_change().is_empty());
    assert!(b.chantier.est_coupe(&x));
    // Une autre appli y pose ses fichiers.
    b.fictif.presse_papiers.replace(Some(Fichiers {
        chemins: vec![PathBuf::from(r"D:\autre.txt")],
        coupes: false,
        d_ailleurs: true,
    }));
    assert_eq!(b.chantier.presse_papiers_change(), [Suite::Coupes]);
    assert!(!b.chantier.est_coupe(&x));
    assert!(b.chantier.presse_papiers_change().is_empty());

    // Copier après couper : les coupés d'avant ne le sont plus.
    let _ = b.chantier.couper(FENETRE, vec![x.clone()]);
    let copie = b.chantier.copier(FENETRE, vec![x.clone()]);
    assert_eq!(
        copie,
        [
            Suite::Avis {
                fenetre: FENETRE,
                texte: "1 élément copié.".into()
            },
            Suite::Coupes
        ]
    );
    assert!(!b.chantier.est_coupe(&x));
}

#[test]
fn copier_le_chemin_entre_guillemets() {
    let mut b = simule();
    let suites = b.chantier.copier_chemin(
        FENETRE,
        vec![PathBuf::from(r"C:\d\x.txt"), PathBuf::from(r"C:\d\y.txt")],
    );
    assert_eq!(avis(&suites), ["2 chemins copiés."]);
    assert_eq!(
        b.fictif.texte.borrow().as_deref(),
        Some(OsStr::new("\"C:\\d\\x.txt\"\r\n\"C:\\d\\y.txt\""))
    );
    // Sans choix, l'appelant donne le dossier courant.
    let suites = b
        .chantier
        .copier_chemin(FENETRE, vec![PathBuf::from(r"C:\d")]);
    assert_eq!(avis(&suites), ["Chemin copié."]);
    assert_eq!(
        b.fictif.texte.borrow().as_deref(),
        Some(OsStr::new("\"C:\\d\""))
    );
}

#[test]
fn genre_et_progression() {
    let p = |s: &str| PathBuf::from(s);
    let element = ALaCorbeille {
        origine: p(r"C:\a\x"),
        dans_la_corbeille: r"C:\$Recycle.Bin\S\$Rx".into(),
    };
    let cas = [
        (
            Demande::Copier {
                sources: vec![p(r"C:\a\x")],
                dossier: p(r"C:\b"),
            },
            GenreOperation::Copie,
        ),
        (
            Demande::Creer {
                dossier: p(r"C:\b"),
                nom: "n".into(),
                genre: Genre::FichierTexte,
            },
            GenreOperation::Copie,
        ),
        (
            Demande::Deplacer {
                sources: vec![p(r"C:\a\x")],
                dossier: p(r"C:\b"),
            },
            GenreOperation::Deplacement,
        ),
        (
            Demande::Renommer {
                chemin: p(r"C:\a\x"),
                nom: "z".into(),
            },
            GenreOperation::Deplacement,
        ),
        (
            Demande::Inverse(Inverse::Deplacer(vec![(p(r"C:\b\x"), p(r"C:\a\x"))])),
            GenreOperation::Deplacement,
        ),
        (
            Demande::Inverse(Inverse::Restaurer(vec![element])),
            GenreOperation::Deplacement,
        ),
        (
            Demande::Corbeille {
                cibles: vec![p(r"C:\a\x")],
            },
            GenreOperation::Suppression,
        ),
        (
            Demande::Supprimer {
                cibles: vec![p(r"C:\a\x")],
            },
            GenreOperation::Suppression,
        ),
        (
            Demande::Inverse(Inverse::Corbeille(vec![p(r"C:\b\x")])),
            GenreOperation::Suppression,
        ),
    ];
    for (demande, genre) in cas {
        assert_eq!(GenreOperation::de(&demande), genre, "{demande:?}");
    }

    let t = Instant::now();
    assert!(!montrer_la_progression(t, t));
    assert!(!montrer_la_progression(t, t + Duration::from_millis(400)));
    assert!(montrer_la_progression(t, t + Duration::from_millis(401)));
}

#[test]
fn progression_d_une_operation() {
    let mut b = simule();
    b.fictif.retenir.set(true);
    let _ = b
        .chantier
        .supprimer(FENETRE, vec![PathBuf::from(r"C:\d\x.txt")], false);
    // Lancée : sa ligne se prépare aussitôt.
    assert_eq!(b.deja_la(), [Suite::Progression { fenetre: FENETRE }]);
    let en_cours = b.chantier.en_cours(FENETRE).unwrap();
    assert_eq!(en_cours.genre, GenreOperation::Suppression);
    assert_eq!(en_cours.libelle, "Mise à la corbeille de 1 élément");
    assert_eq!(en_cours.part, 0.0);
    let suites = b.chantier.recevoir(Nouvelle::Avancee {
        id: en_cours.id,
        fait: 3,
        total: 4,
    });
    assert_eq!(suites, [Suite::Progression { fenetre: FENETRE }]);
    assert_eq!(b.chantier.en_cours(FENETRE).unwrap().part, 0.75);
    b.fictif.finir();
    b.au_repos();
    assert_eq!(b.chantier.en_cours(FENETRE), None);
}
