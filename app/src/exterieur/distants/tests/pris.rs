//! Une arrivée dont le nom est déjà pris.

use super::*;

#[test]
fn garder_les_deux_n_ecrase_rien() {
    let banc = Banc::new();
    banc.fichier("a.txt", "neuf");
    banc.fichier("d/x", "neuf");
    banc.poser("A.txt", "ancien");
    fs::create_dir(banc.arrivee().join("d")).unwrap();
    banc.rapporter(&["a.txt", "d"]);
    let attendu = [
        ("A.txt", Some("ancien")),
        ("a - Copie.txt", Some("neuf")),
        ("d", None),
        ("d - Copie", None),
        (r"d - Copie\x", Some("neuf")),
    ];
    assert_eq!(banc.arrives(), arbre(&attendu));
}

#[test]
fn ignorer_ne_lit_pas_ce_qu_il_laisse() {
    let mut banc = Banc::new();
    banc.si_pris = SiPris::Ignorer;
    banc.pour_deplacer = true;
    banc.fichier("a.txt", "neuf");
    banc.fichier("b.txt", "neuf");
    banc.poser("a.txt", "ancien");
    let bilan = banc.rapporter(&["a.txt", "b.txt"]);
    let attendu = [("a.txt", Some("ancien")), ("b.txt", Some("neuf"))];
    assert_eq!(banc.arrives(), arbre(&attendu));
    assert_eq!(banc.faux.octets_lus(), 4);
    let dit = distant(&bilan);
    assert_eq!((dit.ignores, dit.originaux.len()), (1, 1));
}

/// Le nom se prend pendant la copie : l'original resté là-bas n'est pas à effacer.
#[test]
fn ignorer_vaut_aussi_pour_un_nom_pris_en_route() {
    let mut banc = Banc::new();
    banc.si_pris = SiPris::Ignorer;
    banc.pour_deplacer = true;
    banc.fichier("a.txt", "neuf");
    let voulu = banc.arrivee().join("a.txt");
    banc.faux.pendant(&banc.hote, Geste::Lire, move |_| {
        fs::write(voulu, "ancien").unwrap();
    });
    let bilan = banc.rapporter(&["a.txt"]);
    assert_eq!(banc.arrives(), arbre(&[("a.txt", Some("ancien"))]));
    let dit = distant(&bilan);
    assert_eq!((dit.ignores, dit.rates), (1, 0));
    assert!(dit.originaux.is_empty() && dit.vus.is_empty() && bilan.faite.is_none());
}

#[test]
fn remplacer_garde_l_ancien_a_la_corbeille() {
    let mut banc = Banc::new();
    banc.si_pris = SiPris::Remplacer;
    banc.fichier("a.txt", "neuf");
    banc.fichier("d/x", "neuf");
    banc.fichier("e", "neuf");
    banc.poser("a.txt", "ancien");
    // Ni un dossier par un dossier, ni un dossier par un fichier.
    for dossier in ["d", "e"] {
        fs::create_dir(banc.arrivee().join(dossier)).unwrap();
    }
    let bilan = banc.rapporter(&["a.txt", "d", "e"]);
    let attendu = [
        ("a.txt", Some("neuf")),
        ("d", None),
        ("d - Copie", None),
        (r"d - Copie\x", Some("neuf")),
        ("e", None),
        ("e - Copie", Some("neuf")),
    ];
    assert_eq!(banc.arrives(), arbre(&attendu));
    let jetes = banc.jetes.borrow();
    assert_eq!(jetes.len(), 1);
    assert_eq!(fs::read_to_string(&jetes[0]).unwrap(), "ancien");
    let dit = distant(&bilan);
    assert_eq!((dit.remplaces, dit.non_remplaces), (1, 0));
}

/// Une copie qui échoue ne jette pas l'ancien ; une corbeille qui refuse laisse les deux.
#[test]
fn l_ancien_reste_si_le_nouveau_ne_vient_pas() {
    let mut banc = Banc::new();
    banc.si_pris = SiPris::Remplacer;
    banc.fichier("a.txt", "neuf");
    banc.poser("a.txt", "ancien");
    banc.faux.couper_apres(&banc.hote, 2);
    banc.rapporter(&["a.txt"]);
    assert_eq!(banc.arrives(), arbre(&[("a.txt", Some("ancien"))]));
    assert!(banc.jetes.borrow().is_empty());

    banc.corbeille = Corbeille::Refuse;
    let bilan = banc.rapporter(&["a.txt"]);
    let attendu = [("a - Copie.txt", Some("neuf")), ("a.txt", Some("ancien"))];
    assert_eq!(banc.arrives(), arbre(&attendu));
    let dit = distant(&bilan);
    assert_eq!((dit.remplaces, dit.non_remplaces), (0, 1));
}

/// Ce que le lot vient de poser n'est jamais « l'ancien » : `x` ne remplace pas un dossier, et prend le nom du suivant.
#[test]
fn remplacer_ne_jette_pas_ce_que_le_lot_a_pose() {
    let mut banc = Banc::new();
    banc.si_pris = SiPris::Remplacer;
    fs::create_dir(banc.arrivee().join("x")).unwrap();
    banc.poser("z", "ancien");
    for (nom, contenu) in [("x", "un"), ("x - Copie", "deux"), ("z", "neuf")] {
        banc.fichier(nom, contenu);
    }
    let bilan = banc.rapporter(&["x", "x - Copie", "z"]);
    let arrives = banc.arrives();
    let mut contenus: Vec<_> = arrives.values().flatten().cloned().collect();
    contenus.sort();
    assert_eq!(contenus, ["deux", "neuf", "un"], "{arrives:?}");
    assert_eq!(banc.jetes.borrow().len(), 1);
    let dit = distant(&bilan);
    assert_eq!(
        (bilan.crees.len(), dit.remplaces, dit.non_remplaces),
        (3, 1, 1)
    );
}

/// La question ne l'avait pas cité : personne n'a accepté qu'il parte.
#[test]
fn un_nom_pris_pendant_la_copie_ne_se_remplace_pas() {
    let mut banc = Banc::new();
    banc.si_pris = SiPris::Remplacer;
    banc.fichier("a.txt", "neuf");
    let voulu = banc.arrivee().join("a.txt");
    banc.faux.pendant(&banc.hote, Geste::Lire, move |_| {
        fs::write(voulu, "venu entre-temps").unwrap();
    });
    let bilan = banc.rapporter(&["a.txt"]);
    let attendu = [
        ("a - Copie.txt", Some("neuf")),
        ("a.txt", Some("venu entre-temps")),
    ];
    assert_eq!(banc.arrives(), arbre(&attendu));
    assert!(banc.jetes.borrow().is_empty());
    // Il croit avoir remplacé : les deux sont là, et cela se dit.
    let dit = distant(&bilan);
    assert_eq!(dit.non_remplaces, 1);
    let raison = &dit.manquants[0].raison;
    assert!(
        raison.contains("a - Copie.txt") && raison.contains("pendant la copie"),
        "{raison}"
    );
}

/// `PHOTOS~1.JPG` venu d'ailleurs n'est pas « Photos de vacances.jpg », dont c'est le nom court.
#[test]
fn un_nom_court_ne_designe_pas_l_ancien() {
    let mut banc = Banc::new();
    banc.si_pris = SiPris::Remplacer;
    banc.poser("Photos de vacances.jpg", "ancien");
    if !banc.arrivee().join("PHOTOS~1.JPG").exists() {
        println!("Ce volume ne donne pas de nom court : rien à essayer.");
        return;
    }
    banc.fichier("PHOTOS~1.JPG", "neuf");
    let bilan = banc.rapporter(&["PHOTOS~1.JPG"]);
    assert!(banc.jetes.borrow().is_empty());
    let arrives = banc.arrives();
    assert_eq!(arrives["Photos de vacances.jpg"].as_deref(), Some("ancien"));
    assert_eq!((arrives.len(), bilan.crees.len()), (2, 1));
    assert_eq!(distant(&bilan).non_remplaces, 1);
}

/// Windows l'a effacé pour de bon, ou l'a mis Récif ne sait où : il n'est pas resté à côté, et son nom est libre.
#[test]
fn un_ancien_parti_n_est_pas_dit_reste() {
    for corbeille in [Corbeille::Efface, Corbeille::Egare] {
        let mut banc = Banc::new();
        banc.si_pris = SiPris::Remplacer;
        banc.corbeille = corbeille;
        banc.fichier("a.txt", "neuf");
        banc.poser("a.txt", "ancien");
        let bilan = banc.rapporter(&["a.txt"]);
        assert_eq!(banc.arrives(), arbre(&[("a.txt", Some("neuf"))]));
        let dit = distant(&bilan);
        assert_eq!((dit.remplaces, dit.non_remplaces), (0, 0), "{corbeille:?}");
        let effaces = usize::from(corbeille == Corbeille::Efface);
        assert_eq!(bilan.effaces.len(), effaces);
    }
}

/// Un élément qui ne se pose pas se compte ; les suivants arrivent.
#[test]
fn un_element_qui_ne_se_pose_pas_n_arrete_pas_les_suivants() {
    let mut banc = Banc::new();
    banc.si_pris = SiPris::Remplacer;
    for nom in ["a", "b", "c"] {
        banc.fichier(nom, "neuf");
    }
    banc.poser("b", "ancien");
    let bilan = banc.mener_avec(&["a", "b", "c"], &|demande| {
        // Retiré pendant que l'ancien part à la corbeille.
        if matches!(demande, Demande::Corbeille { .. }) {
            let ici = manques::en_cours(&banc).unwrap();
            fs::remove_file(ici.join("b")).unwrap();
        }
        banc.jeter(demande)
    });
    let attendu = [
        ("a", Some("neuf")),
        ("b", Some("ancien")),
        ("c", Some("neuf")),
    ];
    assert_eq!(banc.arrives(), arbre(&attendu));
    let dit = distant(&bilan);
    assert_eq!((dit.rates, dit.remplaces), (1, 0), "{bilan:?}");
    assert!(bilan.erreurs[0].contains('b'), "{:?}", bilan.erreurs);
}

/// L'ancien ne revient pas de la corbeille : l'avis doit pouvoir dire qu'il y est.
#[test]
fn un_ancien_qui_ne_revient_pas_se_dit() {
    let mut banc = Banc::new();
    banc.si_pris = SiPris::Remplacer;
    banc.corbeille = Corbeille::Retient;
    banc.fichier("a.txt", "neuf");
    banc.poser("a.txt", "ancien");
    let bilan = banc.mener_avec(&["a.txt"], &|demande| {
        let bilan = banc.jeter(demande);
        banc.annulation.annuler();
        bilan
    });
    assert_eq!(banc.arrives(), BTreeMap::new());
    assert!(bilan.annulee);
    assert_eq!(distant(&bilan).remplaces, 1);
}

/// Arrêtée juste après la mise à la corbeille : l'ancien revient.
#[test]
fn l_ancien_revient_si_la_place_ne_se_prend_pas() {
    let mut banc = Banc::new();
    banc.si_pris = SiPris::Remplacer;
    banc.fichier("a.txt", "neuf");
    banc.poser("a.txt", "ancien");
    let bilan = banc.mener_avec(&["a.txt"], &|demande| {
        let bilan = banc.jeter(demande);
        banc.annulation.annuler();
        bilan
    });
    assert!(bilan.annulee);
    assert_eq!(distant(&bilan).remplaces, 0);
    assert_eq!(banc.arrives(), arbre(&[("a.txt", Some("ancien"))]));
}
