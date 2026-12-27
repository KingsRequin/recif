//! Ce que laisse une opération arrêtée : un Ctrl+Z à reprendre, un déplacement à refaire, un ancien
//! fichier perdu.

use super::*;

const PAS_FINI: &str = "Déplacement arrêté.";

fn p(chemin: &str) -> PathBuf {
    PathBuf::from(chemin)
}

/// Le bilan d'un déplacement arrêté après avoir ramené `paires` ; `restes` ne sont pas partis.
fn arrete_apres(paires: Vec<(PathBuf, PathBuf)>, restes: &[&str]) -> Bilan {
    Bilan {
        annulee: true,
        restes: restes.iter().map(|chemin| p(chemin)).collect(),
        en_deux: (paires.iter())
            .filter(|(de, _)| {
                let mut restes = restes.iter().map(|reste| CleDeChemin::de(p(reste)));
                restes.any(|reste| reste == CleDeChemin::de(de))
            })
            .cloned()
            .collect(),
        crees: paires.iter().map(|(_, vers)| vers.clone()).collect(),
        faite: (!paires.is_empty()).then_some(Faite::Deplacement { paires }),
        ..Bilan::default()
    }
}

/// `x` et `y` déplacés de `a` vers `b`.
fn deplaces() -> Banc {
    let mut b = simule();
    let sources = vec![p(r"C:\a\x"), p(r"C:\a\y")];
    let envoi = depot(sources, p(r"C:\b"), EffetsDepot::DEPLACEMENT);
    let _ = b.chantier.deposer(envoi);
    b.au_repos();
    b
}

#[test]
fn un_ctrl_z_arrete_se_reprend_la_ou_il_en_etait() {
    let mut b = deplaces();
    // Windows rend les chemins sous sa propre casse.
    let revenu = (p(r"C:\B\X"), p(r"C:\a\x"));
    let bilan = arrete_apres(vec![revenu], &[r"C:\B\Y"]);
    b.fictif.bilans.borrow_mut().push_back(bilan);
    let _ = b.chantier.annuler(FENETRE);
    assert_eq!(avis(&b.au_repos()), [PAS_FINI]);
    assert_eq!(
        b.chantier.annulable().as_deref(),
        Some("le déplacement de 1 élément")
    );
    let _ = b.chantier.annuler(FENETRE);
    b.au_repos();
    let reste = Inverse::Deplacer(vec![(p(r"C:\b\y"), p(r"C:\a\y"))]);
    assert_eq!(
        b.fictif.demandes.borrow().last(),
        Some(&Demande::Inverse(reste))
    );
    assert_eq!(b.chantier.annulable(), None);
}

#[test]
fn un_ctrl_z_arrete_avant_tout_reste_entier() {
    let mut b = deplaces();
    b.fictif.retenir.set(true);
    let _ = b.chantier.annuler(FENETRE);
    b.chantier.arreter(2);
    b.fictif.finir();
    b.au_repos();
    assert_eq!(
        b.chantier.annulable().as_deref(),
        Some("le déplacement de 2 éléments")
    );
}

#[test]
fn un_ctrl_z_arrete_apres_son_dernier_element_quitte_le_journal() {
    let mut b = deplaces();
    let tous = ["x", "y"].map(|n| (p(r"C:\b").join(n), p(r"C:\a").join(n)));
    let bilan = arrete_apres(tous.to_vec(), &[]);
    b.fictif.bilans.borrow_mut().push_back(bilan);
    let _ = b.chantier.annuler(FENETRE);
    b.au_repos();
    assert_eq!(b.chantier.annulable(), None);
}

/// `d` déplacé de `a` vers `b` ; son retour finit avant son contenu, comme `fin` le dit.
fn dossier_annonce_avant_son_contenu(fin: Bilan) -> (Banc, Vec<Suite>) {
    let mut b = simule();
    let envoi = depot(vec![p(r"C:\a\d")], p(r"C:\b"), EffetsDepot::DEPLACEMENT);
    let _ = b.chantier.deposer(envoi);
    b.au_repos();
    let annonce = arrete_apres(vec![(p(r"C:\b\d"), p(r"C:\a\d"))], &[r"C:\b\d"]);
    b.fictif.bilans.borrow_mut().push_back(Bilan {
        faite: annonce.faite,
        crees: annonce.crees,
        restes: annonce.restes,
        ..fin
    });
    let _ = b.chantier.annuler(FENETRE);
    let suites = b.au_repos();
    (b, suites)
}

#[test]
fn un_dossier_annonce_avant_son_contenu_n_est_pas_revenu() {
    let arrete = Bilan {
        annulee: true,
        ..Bilan::default()
    };
    let rate = Bilan {
        erreurs: vec!["z.txt : occupé".to_owned()],
        ..Bilan::default()
    };
    let saute = Bilan {
        sautes: 1,
        ..Bilan::default()
    };
    for (fin, dit) in [
        (arrete, PAS_FINI),
        (rate, "1 élément n'a pas pu être annulé : z.txt : occupé"),
        (saute, "Tout n'est pas annulé : Ctrl+Z reprend le reste."),
    ] {
        let (b, suites) = dossier_annonce_avant_son_contenu(fin);
        assert_eq!(avis(&suites), [dit]);
        // Un onglet sur ce dossier y reste : il est encore là.
        let suivi = suites.iter().any(|s| matches!(s, Suite::Deplace { .. }));
        assert!(!suivi, "{dit}");
        assert_eq!(
            b.chantier.annulable().as_deref(),
            Some("le déplacement de 1 élément"),
            "{dit}"
        );
    }
}

#[test]
fn l_avis_ne_compte_pas_un_dossier_laisse_en_partie() {
    let deplacer = |noms: &[&str], restes: &[&str], avance| {
        let mut b = simule();
        let paires = noms
            .iter()
            .map(|n| (p(r"C:\a").join(n), p(r"C:\b").join(n)));
        b.fictif.bilans.borrow_mut().push_back(Bilan {
            annulee: false,
            sautes: 1,
            avance,
            ..arrete_apres(paires.collect(), restes)
        });
        let sources = noms.iter().map(|n| p(r"C:\a").join(n)).collect();
        let envoi = depot(sources, p(r"C:\b"), EffetsDepot::DEPLACEMENT);
        let _ = b.chantier.deposer(envoi);
        let dit = avis(&b.au_repos());
        (b, dit)
    };
    // Un seul dossier, dont un fichier est ignoré.
    let (_, dit) = deplacer(&["d"], &[r"C:\a\d"], true);
    assert_eq!(dit, ["1 élément déplacé en partie ici."]);
    let (_, dit) = deplacer(&["d", "e"], &[r"C:\a\d", r"C:\a\e"], true);
    assert_eq!(dit, ["2 éléments déplacés en partie ici."]);
    // Tout ce qu'il contient est ignoré : seul un dossier vide est arrivé.
    let (_, dit) = deplacer(&["d"], &[r"C:\a\d"], false);
    assert_eq!(dit, ["Rien n'a été déplacé."]);
    let (b, dit) = deplacer(&["d", "x"], &[r"C:\a\d"], true);
    assert_eq!(dit, ["1 élément déplacé ici, 1 en partie."]);
    // Ctrl+Z ramène quand même ce qui est arrivé des deux.
    assert_eq!(
        b.chantier.annulable().as_deref(),
        Some("le déplacement de 2 éléments")
    );
}

#[test]
fn les_fichiers_d_un_ctrl_z_arrete_reviennent_au_suivant() {
    let mut t = sur_disque();
    let sources = vec![t.fichier(r"a\x.txt", "x"), t.fichier(r"a\y.txt", "y")];
    let envoi = depot(sources, t.dossier("b"), EffetsDepot::DEPLACEMENT);
    let _ = t.chantier().deposer(envoi);
    t.banc.au_repos();
    t.banc.fictif.retenir.set(true);
    let _ = t.chantier().annuler(FENETRE);
    t.chantier().arreter(2);
    t.banc.fictif.retenir.set(false);
    t.banc.fictif.finir();
    t.banc.au_repos();
    assert_eq!(noms(&t.chemin("b")), ensemble(["x.txt", "y.txt"]));
    let _ = t.chantier().annuler(FENETRE);
    t.banc.au_repos();
    assert_eq!(noms(&t.chemin("a")), ensemble(["x.txt", "y.txt"]));
}

/// Deux F8 identiques de suite, le premier finissant sur `bilan` ; ce que le second a demandé.
fn deux_deplacements(bilan: Option<Bilan>) -> Vec<Demande> {
    let mut b = simule();
    b.fictif.retenir.set(true);
    b.fictif.bilans.borrow_mut().extend(bilan);
    for _ in 0..2 {
        let envoi = depot(vec![p(r"C:\a\d")], p(r"C:\b"), EffetsDepot::DEPLACEMENT);
        let _ = b.chantier.deposer(envoi);
    }
    b.fictif.retenir.set(false);
    b.fictif.finir();
    b.au_repos();
    let demandes = b.fictif.demandes.borrow();
    demandes[1..].to_vec()
}

#[test]
fn le_second_deplacement_part_si_le_premier_n_a_pas_tout_fait() {
    // Le dossier est arrivé, mais pas tout ce qu'il contient.
    let paires = || vec![(p(r"C:\a\d"), p(r"C:\b\d"))];
    let arrete = arrete_apres(paires(), &[r"C:\a\d"]);
    let rate = Bilan {
        annulee: false,
        erreurs: vec!["z.txt : occupé".to_owned()],
        ..arrete.clone()
    };
    let saute = Bilan {
        annulee: false,
        sautes: 1,
        ..arrete.clone()
    };
    for bilan in [arrete, rate, saute] {
        assert_eq!(deux_deplacements(Some(bilan.clone())).len(), 1, "{bilan:?}");
    }
    assert_eq!(deux_deplacements(None), [], "déjà fait");
}

#[test]
fn l_avis_dit_l_ancien_fichier_perdu() {
    let perdu = |noms: &[&str], annulee| {
        let mut b = simule();
        b.fictif.bilans.borrow_mut().push_back(Bilan {
            annulee,
            erreurs: if annulee {
                vec![]
            } else {
                vec!["disque plein".to_owned()]
            },
            perdus: noms.iter().map(|n| p(r"C:\b").join(n)).collect(),
            ..Bilan::default()
        });
        let envoi = depot(vec![p(r"C:\a\x")], p(r"C:\b"), EffetsDepot::COPIE);
        let _ = b.chantier.deposer(envoi);
        avis(&b.au_repos()).concat()
    };
    let x = citer("x");
    assert_eq!(
        perdu(&["x"], true),
        format!("Copie arrêtée. L'ancien {x}, en cours de remplacement, n'est plus là.")
    );
    assert_eq!(
        perdu(&["x", "y"], true),
        "Copie arrêtée. 2 anciens fichiers, en cours de remplacement, ne sont plus là."
    );
    assert!(perdu(&["x"], false).ends_with(" n'est plus là."));
}

/// Un élément qu'un arrêt a laissé en deux finira de revenir en se fondant dans ce qui est déjà à sa place ; celui dont
/// un autre a pris la place, jamais, même au second essai.
#[test]
fn seul_ce_qui_a_commence_a_revenir_peut_se_fondre() {
    let mut b = simule();
    let envoi = depot(
        vec![p(r"C:\a\d"), p(r"C:\a\e")],
        p(r"C:\b"),
        EffetsDepot::DEPLACEMENT,
    );
    // Arrêté au milieu de « d » ; « e » n'est pas parti.
    let aller = arrete_apres(vec![(p(r"C:\a\d"), p(r"C:\b\d"))], &[r"C:\A\D", r"C:\a\e"]);
    b.fictif.bilans.borrow_mut().push_back(aller);
    let _ = b.chantier.deposer(envoi);
    b.au_repos();
    let refus = Bilan {
        erreurs: vec!["un autre « d » a pris sa place".to_owned()],
        restes: vec![p(r"C:\b\d")],
        ..Bilan::default()
    };
    b.fictif.bilans.borrow_mut().push_back(refus.clone());
    for _ in 0..2 {
        let _ = b.chantier.annuler(FENETRE);
        b.au_repos();
    }
    let d = HashSet::from([CleDeChemin::de(p(r"C:\a\d"))]);
    assert_eq!(*b.fictif.en_deux.borrow(), [d.clone(), d.clone()]);

    // Ce qui est au départ n'est pas ce qui en restait : un autre programme y a mis le sien.
    let mut b = simule();
    let envoi = depot(
        vec![p(r"C:\a\d"), p(r"C:\a\e")],
        p(r"C:\b"),
        EffetsDepot::DEPLACEMENT,
    );
    let aller = Bilan {
        en_deux: vec![],
        ..arrete_apres(vec![(p(r"C:\a\d"), p(r"C:\b\d"))], &[r"C:\a\d", r"C:\a\e"])
    };
    b.fictif.bilans.borrow_mut().push_back(aller);
    let _ = b.chantier.deposer(envoi);
    b.au_repos();
    let _ = b.chantier.annuler(FENETRE);
    b.au_repos();
    assert_eq!(*b.fictif.en_deux.borrow(), [HashSet::new()]);

    // Rien d'arrivé, qu'un dossier à demi fondu dans celui que Récif avait refait.
    let mut b = deplaces();
    let fondu = Bilan {
        en_deux: vec![(p(r"C:\b\x"), p(r"C:\a\x"))],
        avance: true,
        ..arrete_apres(vec![], &[r"C:\b\x"])
    };
    b.fictif.bilans.borrow_mut().push_back(fondu);
    for _ in 0..2 {
        let _ = b.chantier.annuler(FENETRE);
        b.au_repos();
    }
    let x = HashSet::from([CleDeChemin::de(p(r"C:\a\x"))]);
    assert_eq!(*b.fictif.en_deux.borrow(), [HashSet::new(), x]);

    let mut b = deplaces();
    let en_deux = arrete_apres(vec![(p(r"C:\b\x"), p(r"C:\a\x"))], &[r"C:\b\x", r"C:\b\y"]);
    b.fictif.bilans.borrow_mut().extend([refus, en_deux]);
    b.fictif.bilans.borrow_mut()[0].restes = vec![p(r"C:\b\x"), p(r"C:\b\y")];
    for _ in 0..3 {
        let _ = b.chantier.annuler(FENETRE);
        b.au_repos();
    }
    let x = HashSet::from([CleDeChemin::de(p(r"C:\a\x"))]);
    assert_eq!(
        *b.fictif.en_deux.borrow(),
        [HashSet::new(), HashSet::new(), x]
    );
}
