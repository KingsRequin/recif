//! Les opérations réelles, dans un dossier temporaire.

use super::*;

#[test]
fn copier_coller_puis_annuler() {
    let mut t = sur_disque();
    let x = t.fichier(r"a\x.txt", "x");
    let y = t.fichier(r"a\y.txt", "y");
    let b = t.dossier("b");

    let copie = t.chantier().copier(FENETRE, vec![x.clone(), y.clone()]);
    assert_eq!(avis(&copie), ["2 éléments copiés."]);
    let avant = Instant::now();
    let _ = t.chantier().coller(FENETRE, b.clone());
    let ctrl_v = Instant::now();
    let suites = t.banc.au_repos();
    assert_eq!(noms(&b), ensemble(["x.txt", "y.txt"]));
    assert_eq!(
        choix(&suites),
        [(chemins([&b.join("x.txt"), &b.join("y.txt")]), false)]
    );
    // Le choix de fin date du Ctrl+V, pas de la copie lancée après la lecture : un clic fait
    // pendant la lecture tient aussi (R132).
    let lancee = suites.iter().find_map(|s| match s {
        Suite::Choisir { lancee, .. } => Some(*lancee),
        _ => None,
    });
    assert!(
        lancee.is_some_and(|l| avant <= l && l <= ctrl_v),
        "{lancee:?}"
    );
    assert_eq!(avis(&suites), ["2 éléments copiés ici."]);
    assert_eq!(
        t.chantier().annulable().as_deref(),
        Some("la copie de 2 éléments")
    );

    let lance = t.chantier().annuler(FENETRE);
    assert_eq!(lance, [Suite::Occupation], "lancé, sans avis");
    assert!(t.chantier().occupe());
    let suites = t.banc.au_repos();
    assert!(noms(&b).is_empty(), "les copies sont parties");
    assert_eq!(avis(&suites), ["Annulé : la copie de 2 éléments."]);
    assert_eq!(t.chantier().annulable(), None, "retirée du journal");
    assert_eq!(noms(&t.chemin("a")), ensemble(["x.txt", "y.txt"]));
    // Ce que l'inverse a mis à la corbeille est rangé : le ramasseur l'en retire.
    assert_eq!(
        t.dans_la_corbeille(),
        chemins([&b.join("x.txt"), &b.join("y.txt")])
    );
}

#[test]
fn couper_coller_deplace_et_oublie_les_coupes() {
    let mut t = sur_disque();
    let x = t.fichier(r"a\x.txt", "x");
    let b = t.dossier("b");

    let coupe = t.chantier().couper(FENETRE, vec![x.clone()]);
    assert_eq!(avis(&coupe), ["1 élément coupé. Ctrl+V pour le coller."]);
    assert!(coupe.contains(&Suite::Coupes), "les listes se redessinent");
    assert!(t.chantier().est_coupe(&x));
    let autrement_ecrit = t.chemin(r"A\X.TXT");
    assert!(t.chantier().est_coupe(&autrement_ecrit), "sans casse");

    let _ = t.chantier().coller(FENETRE, b.clone());
    let suites = t.banc.au_repos();
    assert!(b.join("x.txt").exists());
    assert!(!x.exists());
    assert_eq!(avis(&suites), ["1 élément déplacé ici."]);
    assert_eq!(deplaces(&suites), [(x.clone(), b.join("x.txt"))]);
    assert!(
        t.banc.fictif.presse_papiers.borrow().is_none(),
        "vidé après le couper-coller"
    );
    assert!(!t.chantier().est_coupe(&x));
    assert!(suites.contains(&Suite::Coupes));
    assert_eq!(
        t.chantier().annulable().as_deref(),
        Some("le déplacement de 1 élément")
    );
}

#[test]
fn couper_coller_au_meme_endroit_ne_fait_rien() {
    let mut t = sur_disque();
    let x = t.fichier(r"a\x.txt", "x");
    let a = t.chemin("a");
    let _ = t.chantier().couper(FENETRE, vec![x.clone()]);
    let _ = t.chantier().coller(FENETRE, a.clone());
    let suites = t.banc.au_repos();
    assert_eq!(avis(&suites), ["Ces éléments sont déjà ici."]);
    assert_eq!(noms(&a), ensemble(["x.txt"]));
    assert_eq!(fs::read_to_string(&x).unwrap(), "x");
    assert!(
        t.chantier().est_coupe(&x),
        "toujours coupé : rien n'a bougé"
    );
    assert_eq!(t.chantier().annulable(), None);
}

#[test]
fn copier_coller_au_meme_endroit_fait_des_copies() {
    let mut t = sur_disque();
    // Comme la vraie appli : aucun renommage d'essai ne fait la copie à la place de Récif.
    t.banc.fictif.remplacer.set(true);
    let x = t.fichier(r"a\x.txt", "contenu de x");
    let a = t.chemin("a");
    let _ = t.chantier().copier(FENETRE, vec![x.clone()]);
    let _ = t.chantier().coller(FENETRE, a.clone());
    let suites = t.banc.au_repos();
    assert_eq!(noms(&a), ensemble(["x.txt", "x - Copie.txt"]));
    let copie = a.join("x - Copie.txt");
    assert_eq!(fs::read_to_string(&copie).unwrap(), "contenu de x");
    assert_eq!(choix(&suites), [(chemins([&copie]), false)]);
    assert_eq!(avis(&suites), ["1 élément copié ici."]);

    let _ = t.chantier().annuler(FENETRE);
    t.banc.au_repos();
    assert_eq!(noms(&a), ensemble(["x.txt"]));
    assert_eq!(fs::read_to_string(&x).unwrap(), "contenu de x");
}

#[test]
fn coller_un_dossier_dans_lui_meme_est_refuse() {
    let mut t = sur_disque();
    t.fichier(r"a\dedans.txt", "d");
    let a = t.chemin("a");
    let sous = t.dossier(r"a\sous");
    let _ = t.chantier().copier(FENETRE, vec![a.clone()]);
    for cible in [a.clone(), sous.clone()] {
        let _ = t.chantier().coller(FENETRE, cible);
        let suites = t.banc.au_repos();
        assert_eq!(
            avis(&suites),
            ["Un dossier ne peut pas être collé dans lui-même."]
        );
    }
    assert_eq!(noms(&a), ensemble(["dedans.txt", "sous"]));
    assert!(noms(&sous).is_empty());
}

#[test]
fn annuler_apres_changement() {
    let mut t = sur_disque();
    let x = t.fichier(r"a\x.txt", "x");
    let y = t.fichier(r"a\y.txt", "y");
    let b = t.dossier("b");
    let _ = t.chantier().copier(FENETRE, vec![x, y]);
    let _ = t.chantier().coller(FENETRE, b.clone());
    t.banc.au_repos();
    fs::remove_file(b.join("x.txt")).unwrap();

    let _ = t.chantier().annuler(FENETRE);
    let suites = t.banc.au_repos();
    assert_eq!(
        avis(&suites),
        [format!(
            "1 élément n'a pas pu être annulé : {} n'existe plus.",
            citer("x.txt")
        )]
    );
    assert!(noms(&b).is_empty(), "y est parti à la corbeille");
    assert_eq!(t.dans_la_corbeille(), chemins([&b.join("y.txt")]));
    assert_eq!(noms(&t.chemin("a")), ensemble(["x.txt", "y.txt"]));
    assert_eq!(t.chantier().annulable(), None);
}

#[test]
fn annuler_une_copie_renommee_depuis() {
    let mut t = sur_disque();
    let x = t.fichier(r"a\x.txt", "x");
    let b = t.dossier("b");
    let _ = t.chantier().copier(FENETRE, vec![x]);
    let _ = t.chantier().coller(FENETRE, b.clone());
    t.banc.au_repos();
    fs::rename(b.join("x.txt"), b.join("w.txt")).unwrap();

    let _ = t.chantier().annuler(FENETRE);
    let suites = t.banc.au_repos();
    assert_eq!(
        avis(&suites),
        [format!(
            "1 élément n'a pas pu être annulé : {} n'existe plus.",
            citer("x.txt")
        )]
    );
    assert_eq!(noms(&b), ensemble(["w.txt"]));
    assert_eq!(fs::read_to_string(b.join("w.txt")).unwrap(), "x");
    assert!(t.dans_la_corbeille().is_empty());
    assert_eq!(t.chantier().annulable(), None, "journal vide");
}

#[test]
fn corbeille_puis_annuler() {
    let mut t = sur_disque();
    let x = t.fichier(r"a\x.txt", "contenu de x");
    let _ = t.chantier().supprimer(FENETRE, vec![x.clone()], false);
    let suites = t.banc.au_repos();
    assert_eq!(
        avis(&suites),
        ["1 élément mis à la corbeille. Ctrl+Z pour annuler."]
    );
    assert!(!x.exists());
    assert_eq!(
        t.chantier().annulable().as_deref(),
        Some("la suppression de 1 élément")
    );

    let _ = t.chantier().annuler(FENETRE);
    let suites = t.banc.au_repos();
    assert_eq!(avis(&suites), ["Annulé : la suppression de 1 élément."]);
    assert_eq!(fs::read_to_string(&x).unwrap(), "contenu de x");
    assert_eq!(choix(&suites), [(chemins([&x]), false)]);
}

#[test]
fn annuler_une_suppression_sortie_de_la_corbeille() {
    let mut t = sur_disque();
    let x = t.fichier(r"a\x.txt", "x");
    let _ = t.chantier().supprimer(FENETRE, vec![x], false);
    t.banc.au_repos();
    let mis: Vec<ALaCorbeille> = t
        .banc
        .fictif
        .corbeille
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    assert_eq!(mis.len(), 1);
    retirer_de_la_corbeille(&mis).unwrap();

    let _ = t.chantier().annuler(FENETRE);
    let suites = t.banc.au_repos();
    assert_eq!(
        avis(&suites),
        [format!(
            "1 élément n'a pas pu être annulé : {} n'est plus dans la corbeille.",
            citer("x.txt")
        )]
    );
    assert_eq!(t.chantier().annulable(), None, "journal vide");
    assert!(noms(&t.chemin("a")).is_empty(), "rien n'est revenu");
    assert_eq!(noms(&t.racine), ensemble(["a"]));
}

#[test]
fn renommer_un_dossier_donne_deplace() {
    let mut t = sur_disque();
    let a = t.dossier("a");
    let z = t.chemin("z");
    let _ = t.chantier().renommer(FENETRE, a.clone(), "z".into());
    let suites = t.banc.au_repos();
    assert_eq!(deplaces(&suites), [(a.clone(), z.clone())]);
    assert!(z.is_dir());
    assert_eq!(
        t.chantier().annulable(),
        Some(format!("le renommage de {}", citer("a")))
    );

    let _ = t.chantier().annuler(FENETRE);
    let suites = t.banc.au_repos();
    assert_eq!(deplaces(&suites), [(z, a.clone())]);
    assert!(a.is_dir());
    assert_eq!(
        avis(&suites),
        [format!("Annulé : le renommage de {}.", citer("a"))]
    );
}

#[test]
fn creer_choisit_et_renomme() {
    let mut t = sur_disque();
    let racine = t.racine.clone();
    let _ = t.chantier().creer(
        FENETRE,
        racine.clone(),
        Genre::Dossier,
        "Nouveau dossier".into(),
    );
    let suites = t.banc.au_repos();
    let nouveau = racine.join("Nouveau dossier");
    assert!(nouveau.is_dir());
    assert_eq!(choix(&suites), [(chemins([&nouveau]), true)]);
    assert!(avis(&suites).is_empty(), "une création se voit");
    assert_eq!(
        t.chantier().annulable(),
        Some(format!("la création de {}", citer("Nouveau dossier")))
    );
}

#[test]
fn une_operation_attend_que_les_apercus_lachent() {
    let mut t = sur_disque();
    let envoi = {
        let (envoi, reception) = mpsc::channel();
        t.banc.reception = reception;
        envoi
    };
    let retour = Arc::new(move |nouvelle| {
        let _ = envoi.send(nouvelle);
    });
    let demandes = Rc::new(RefCell::new(Vec::new()));
    let lacher = {
        let demandes = Rc::clone(&demandes);
        Box::new(move |id: u64, touches: &[PathBuf]| {
            demandes.borrow_mut().push((id, touches.to_vec()));
            true
        })
    };
    t.banc.chantier = Chantier::avec_apercus(retour, lacher);
    let a = t.fichier("a.txt", "a");
    let _ = t.chantier().renommer(FENETRE, a.clone(), "b.txt".into());
    assert_eq!(*demandes.borrow(), [(1, vec![a.clone()])]);
    let _ = t.banc.deja_la();
    assert!(a.exists() && t.chantier().occupe(), "elle attend");
    t.chantier().partir(1);
    // Le délai passe après la confirmation : elle ne part qu'une fois.
    t.chantier().partir(1);
    let suites = t.banc.au_repos();
    assert!(suites.contains(&Suite::Reprise { operation: 1 }));
    assert_eq!(noms(&t.racine), ensemble(["b.txt"]));

    // Arrêtée pendant qu'elle attend : rien ne se fait.
    let b = t.chemin("b.txt");
    let _ = t.chantier().renommer(FENETRE, b, "c.txt".into());
    t.chantier().arreter(2);
    t.chantier().partir(2);
    t.banc.au_repos();
    assert_eq!(noms(&t.racine), ensemble(["b.txt"]));
}
