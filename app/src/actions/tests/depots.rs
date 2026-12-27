//! Les dépôts : copie, déplacement ou refus, l'attente d'un renommage, la fin dite à la source,
//! et le dépôt dans une fenêtre, de la cible sous le pointeur au chantier.

use super::*;

#[test]
fn deposer_copie_deplace_ou_refuse() {
    let mut b = simule();
    let (a, d) = (PathBuf::from(r"C:\a"), PathBuf::from(r"C:\d"));
    let x = a.join("x.txt");
    assert_eq!(
        avis(
            &b.chantier
                .deposer(depot(vec![x.clone()], a.clone(), EffetsDepot::DEPLACEMENT))
        ),
        ["Ces éléments sont déjà ici."]
    );
    assert!(
        b.chantier
            .deposer(depot(vec![x.clone()], d.clone(), EffetsDepot::AUCUN))
            .is_empty()
    );
    let _ = b
        .chantier
        .deposer(depot(vec![x.clone()], d.clone(), EffetsDepot::DEPLACEMENT));
    let suites = b.au_repos();
    assert_eq!(avis(&suites), ["1 élément déplacé ici."]);
    assert_eq!(choix(&suites), [(chemins([&d.join("x.txt")]), false)]);
    assert_eq!(
        *b.fictif.demandes.borrow(),
        [Demande::Deplacer {
            sources: vec![x],
            dossier: d
        }]
    );
}

/// Ce qu'une source asynchrone a appris de la fin de son dépôt : rien encore (`None`), ou ce
/// que [`FinDeDepot`] lui a dit.
type FinVue = Rc<std::cell::Cell<Option<Option<EffetsDepot>>>>;

/// Une fin de dépôt d'essai, et ce qu'elle apprend.
fn fin_d_essai() -> (FinDeDepot, FinVue) {
    let vue: FinVue = Rc::default();
    let note = Rc::clone(&vue);
    (FinDeDepot::new(move |effet| note.set(Some(effet))), vue)
}

/// Dit leur fin aux sources, comme `liaison::actions::appliquer`.
fn dire_les_fins(suites: &[Suite]) -> usize {
    let mut dites = 0;
    for suite in suites {
        if let Suite::FinDeDepot { fin, effet } = suite {
            fin.appeler(*effet);
            dites += 1;
        }
    }
    dites
}

#[test]
fn un_depot_attend_le_renommage_de_ce_qu_il_envoie() {
    // Le geste du dépôt a validé un nom : le renommage passe d'abord, même s'il traîne (R215).
    let mut b = simule();
    b.fictif.retenir.set(true);
    let (a, d) = (PathBuf::from(r"C:\a"), PathBuf::from(r"C:\d"));
    let _ = b
        .chantier
        .renommer(FENETRE, a.join("n.txt"), "nouveau.txt".into());
    let autre = depot(
        vec![PathBuf::from(r"C:\e\y.txt")],
        d.clone(),
        EffetsDepot::COPIE,
    );
    let _ = b.chantier.deposer(autre);
    let _ = b
        .chantier
        .deposer(depot(vec![a.join("n.txt")], d.clone(), EffetsDepot::COPIE));
    b.deja_la();
    // Un dépôt sans lien avec le renommage n'attend pas ; celui du même élément, si.
    assert_eq!(b.fictif.demandes.borrow().len(), 2);
    assert!(matches!(
        b.fictif.demandes.borrow()[1],
        Demande::Copier { .. }
    ));
    assert_eq!(
        b.chantier.libelles_en_cours(),
        [
            "Renommage de « \u{2068}n.txt\u{2069} »",
            "Copie de 1 élément",
            "En attente : copie de 1 élément",
        ]
    );
    // Le renommage fini, le dépôt part.
    b.fictif.finir();
    b.deja_la();
    assert_eq!(b.fictif.demandes.borrow().len(), 3);
    assert_eq!(
        b.fictif.demandes.borrow()[2],
        Demande::Copier {
            sources: vec![a.join("nouveau.txt")],
            dossier: d,
        }
    );
    b.fictif.retenir.set(false);
    b.fictif.finir();
    b.au_repos();
    assert!(!b.chantier.occupe());
}

#[test]
fn un_depot_en_attente_ne_se_fait_pas_si_tout_s_arrete() {
    let mut b = simule();
    b.fictif.retenir.set(true);
    let _ = b
        .chantier
        .renommer(FENETRE, PathBuf::from(r"C:\a\n.txt"), "m.txt".into());
    let _ = b.chantier.deposer(depot(
        vec![PathBuf::from(r"C:\a\n.txt")],
        PathBuf::from(r"C:\d"),
        EffetsDepot::COPIE,
    ));
    b.deja_la();
    assert_eq!(b.chantier.tout_arreter().len(), 2);
    b.fictif.finir();
    b.au_repos();
    assert_eq!(b.fictif.demandes.borrow().len(), 1, "le renommage seul");
}

#[test]
fn la_fin_d_un_depot_est_dite_a_sa_source() {
    let mut b = simule();
    let (a, d) = (PathBuf::from(r"C:\a"), PathBuf::from(r"C:\d"));
    let x = a.join("x.txt");

    // Fait : la source apprend l'effet, une fois.
    let (fin, vue) = fin_d_essai();
    let mut copie = depot(vec![x.clone()], d.clone(), EffetsDepot::COPIE);
    copie.fin = Some(fin);
    let _ = b.chantier.deposer(copie);
    let suites = b.au_repos();
    assert_eq!(vue.get(), None, "dite hors du chantier seulement");
    assert_eq!(dire_les_fins(&suites), 1);
    assert_eq!(vue.get(), Some(Some(EffetsDepot::COPIE)));

    // Déplacé, mais un dossier garde un fichier ignoré : raté, sinon la source effacerait le tout.
    b.fictif.bilans.borrow_mut().push_back(Bilan {
        faite: Some(Faite::Deplacement {
            paires: vec![(x.clone(), d.join("x.txt"))],
        }),
        restes: vec![x.clone()],
        sautes: 1,
        ..Bilan::default()
    });
    let (fin, vue) = fin_d_essai();
    let mut partiel = depot(vec![x.clone()], d.clone(), EffetsDepot::DEPLACEMENT);
    partiel.fin = Some(fin);
    let _ = b.chantier.deposer(partiel);
    dire_les_fins(&b.au_repos());
    assert_eq!(vue.get(), Some(None));

    // Refusé d'avance (déjà ici) : raté.
    let (fin, vue) = fin_d_essai();
    let mut ici = depot(vec![x.clone()], a.clone(), EffetsDepot::DEPLACEMENT);
    ici.fin = Some(fin);
    let suites = b.chantier.deposer(ici);
    assert_eq!(avis(&suites), ["Ces éléments sont déjà ici."]);
    dire_les_fins(&suites);
    assert_eq!(vue.get(), Some(None));

    // Sans effet (le menu annulé) : rien à faire.
    let (fin, vue) = fin_d_essai();
    let mut rien = depot(vec![x.clone()], d.clone(), EffetsDepot::AUCUN);
    rien.fin = Some(fin);
    dire_les_fins(&b.chantier.deposer(rien));
    assert_eq!(vue.get(), Some(Some(EffetsDepot::AUCUN)));

    // Pas commencé : raté.
    b.fictif.refuser.set(true);
    let (fin, vue) = fin_d_essai();
    let mut panne = depot(vec![x], d, EffetsDepot::DEPLACEMENT);
    panne.fin = Some(fin);
    let _ = b.chantier.deposer(panne);
    dire_les_fins(&b.au_repos());
    assert_eq!(vue.get(), Some(None));
}

#[test]
fn un_depot_du_menu_dont_la_source_a_repris_ses_fichiers_le_dit() {
    // Bouton droit, source qui n'attend pas : elle efface ses fichiers temporaires au retour du
    // glisser, avant le choix dans le menu ; la copie échoue, et l'avis dit pourquoi et quoi
    // faire (R217, R218). Sans le menu, l'échec garde l'avis de Windows.
    let mut b = simule();
    let (x, y) = (PathBuf::from(r"C:\t\x.jpg"), PathBuf::from(r"C:\t\y.jpg"));
    let d = PathBuf::from(r"C:\d");
    let disparues = |chemins: &[&PathBuf]| Bilan {
        erreurs: chemins
            .iter()
            .map(|c| format!("{} n'existe plus.", c.display()))
            .collect(),
        disparues: chemins.iter().map(|c| (*c).clone()).collect(),
        ..Bilan::default()
    };
    let du_menu = |sources: Vec<PathBuf>| Depot {
        apres_le_glisse: true,
        ..depot(sources, d.clone(), EffetsDepot::COPIE)
    };

    b.fictif.bilans.borrow_mut().push_back(disparues(&[&x]));
    let _ = b.chantier.deposer(du_menu(vec![x.clone()]));
    assert_eq!(
        avis(&b.au_repos()),
        [
            "1 élément n'a pas pu être copié : la source l'a repris à la fin du glisser. \
          Refaites le glisser du bouton gauche."
        ]
    );

    b.fictif.bilans.borrow_mut().push_back(disparues(&[&x, &y]));
    let _ = b.chantier.deposer(Depot {
        effet: EffetsDepot::DEPLACEMENT,
        ..du_menu(vec![x.clone(), y.clone()])
    });
    assert_eq!(
        avis(&b.au_repos()),
        [
            "2 éléments n'ont pas pu être déplacés : la source les a repris à la fin du glisser. \
          Refaites le glisser du bouton gauche."
        ]
    );

    // D'autres y étaient déjà : l'avis le dit aussi.
    b.fictif.bilans.borrow_mut().push_back(Bilan {
        deja_la: 1,
        ..disparues(&[&x])
    });
    let _ = b.chantier.deposer(du_menu(vec![x.clone(), y.clone()]));
    assert_eq!(
        avis(&b.au_repos()),
        [
            "1 élément n'a pas pu être copié : la source l'a repris à la fin du glisser. \
          Refaites le glisser du bouton gauche. 1 élément était déjà ici."
        ]
    );

    b.fictif.bilans.borrow_mut().push_back(disparues(&[&x]));
    let _ = b
        .chantier
        .deposer(depot(vec![x.clone()], d.clone(), EffetsDepot::COPIE));
    assert_eq!(
        avis(&b.au_repos()),
        [r"1 élément n'a pas pu être copié : C:\t\x.jpg n'existe plus."]
    );
}

#[test]
fn deposer_avec_ctrl_dans_le_dossier_d_origine_fait_une_copie() {
    // Comme dans l'explorateur : sans touche, le déplacement est refusé (déjà ici) ; Ctrl+dépôt
    // fait une copie « - Copie » (R216), sans le renommage d'essai.
    let mut d = sur_disque();
    d.banc.fictif.remplacer.set(true);
    let x = d.fichier(r"a\x.txt", "x");
    let a = d.chemin("a");
    let chemin_de = |_| Some(a.clone());
    let decide = |touches| {
        decider(
            &carte_de_la_liste(1),
            chemin_de,
            1.0,
            400,
            400,
            touches,
            COPIE_OU_DEPLACEMENT,
            std::slice::from_ref(&x),
        )
    };
    assert_eq!(decide(Touches::default()).effet, EffetsDepot::AUCUN);
    let ctrl = Touches {
        ctrl: true,
        ..Touches::default()
    };
    let decision = decide(ctrl);
    assert_eq!(decision.cible, Some(Cible::Liste(Cote::Premier)));
    assert_eq!(decision.effet, EffetsDepot::COPIE);
    let _ = d
        .chantier()
        .deposer(depot(vec![x.clone()], a.clone(), decision.effet));
    let suites = d.banc.au_repos();
    assert_eq!(avis(&suites), ["1 élément copié ici."]);
    assert_eq!(noms(&a), ensemble(["x.txt", "x - Copie.txt"]));
}

// --- Le dépôt dans une fenêtre (glisser-déposer entrant) : de la cible sous le pointeur au
// chantier, comme le fait l'hôte de la fenêtre ---

/// Les lignes d'une liste à y = 120, 30 px chacune, rien de défilé : la ligne 1 va de 150 à 180.
fn carte_de_la_liste(lignes: usize) -> CarteDesCibles {
    let panneau = CarteDuPanneau {
        liste: Some(RectLogique {
            x: 0.0,
            y: 120.0,
            largeur: 800.0,
            hauteur: 400.0,
        }),
        grille: Rc::new(Grille::nouvelle(Forme::details(784.0), lignes, &[])),
        retrait: 8.0,
        ..CarteDuPanneau::default()
    };
    CarteDesCibles {
        panneaux: [Some(panneau), None],
        ..CarteDesCibles::default()
    }
}

const COPIE_OU_DEPLACEMENT: EffetsDepot =
    EffetsDepot(EffetsDepot::COPIE.0 | EffetsDepot::DEPLACEMENT.0);

#[test]
fn deposer_des_fichiers_sur_un_dossier_de_la_liste() {
    let mut d = sur_disque();
    let x = d.fichier(r"a\x.txt", "x");
    let photos = d.dossier(r"b\Photos");
    let liste_de_b = d.chemin("b");
    let chemin_de = |cible| match cible {
        Cible::Ligne(Cote::Premier, 1) => Some(photos.clone()),
        Cible::Liste(_) | Cible::Ligne(..) => Some(liste_de_b.clone()),
        _ => None,
    };
    // Sans touche, sur le même volume : un déplacement.
    let decision = decider(
        &carte_de_la_liste(2),
        chemin_de,
        1.0,
        400,
        165,
        Touches::default(),
        COPIE_OU_DEPLACEMENT,
        std::slice::from_ref(&x),
    );
    assert_eq!(
        decision,
        Decision {
            cible: Some(Cible::Ligne(Cote::Premier, 1)),
            dossier: Some(photos.clone()),
            effet: EffetsDepot::DEPLACEMENT,
        }
    );
    let _ = d
        .chantier()
        .deposer(depot(vec![x.clone()], photos.clone(), decision.effet));
    let suites = d.banc.au_repos();
    assert_eq!(avis(&suites), ["1 élément déplacé ici."]);
    assert!(photos.join("x.txt").exists());
    assert!(!x.exists());
    assert_eq!(
        d.chantier().annulable().as_deref(),
        Some("le déplacement de 1 élément")
    );
}

#[test]
fn deposer_un_dossier_sur_lui_meme() {
    let mut b = simule();
    let photos = PathBuf::from(r"C:\b\Photos");
    let x = PathBuf::from(r"C:\b\x.txt");
    let chemin_de = |cible| match cible {
        Cible::Ligne(Cote::Premier, 1) => Some(photos.clone()),
        Cible::Liste(_) | Cible::Ligne(..) => Some(PathBuf::from(r"C:\b")),
        _ => None,
    };
    let ctrl = Touches {
        ctrl: true,
        ..Touches::default()
    };
    for touches in [Touches::default(), ctrl] {
        // Le dossier sur sa propre ligne : refusé, copie comme déplacement.
        let decision = decider(
            &carte_de_la_liste(2),
            chemin_de,
            1.0,
            400,
            165,
            touches,
            COPIE_OU_DEPLACEMENT,
            std::slice::from_ref(&photos),
        );
        assert_eq!(decision.cible, Some(Cible::Ligne(Cote::Premier, 1)));
        assert_eq!(decision.effet, EffetsDepot::AUCUN, "{touches:?}");
        assert!(
            b.chantier
                .deposer(depot(vec![photos.clone()], photos.clone(), decision.effet))
                .is_empty()
        );
    }
    // Un fichier déplacé dans son propre dossier (le fond de la liste) : refusé aussi.
    let decision = decider(
        &carte_de_la_liste(2),
        chemin_de,
        1.0,
        400,
        300,
        Touches::default(),
        COPIE_OU_DEPLACEMENT,
        std::slice::from_ref(&x),
    );
    assert_eq!(
        (decision.cible, decision.effet),
        (Some(Cible::Liste(Cote::Premier)), EffetsDepot::AUCUN)
    );
    // Hors de toute cible : rien.
    let decision = decider(
        &carte_de_la_liste(2),
        chemin_de,
        1.0,
        400,
        600,
        Touches::default(),
        COPIE_OU_DEPLACEMENT,
        std::slice::from_ref(&x),
    );
    assert_eq!(
        decision,
        Decision {
            cible: None,
            dossier: None,
            effet: EffetsDepot::AUCUN,
        }
    );
    assert!(b.fictif.demandes.borrow().is_empty(), "rien n'est demandé");
}

/// Les deux lectures de l'avis d'une arrivée : dans le dossier visé, et ailleurs. Sans les marques
/// invisibles des noms cités.
fn lu_partout(suites: &[Suite]) -> Vec<[String; 2]> {
    let avis = suites.iter().filter_map(|suite| match suite {
        Suite::Arrivee { avis, .. } => {
            let lectures = [arrive(avis), avis.clone().lu_dans(None)];
            Some(lectures.map(|texte| texte.replace(['\u{2068}', '\u{2069}'], "")))
        }
        _ => None,
    });
    avis.collect()
}

#[test]
fn un_element_deja_la_n_est_pas_un_echec() {
    let mut b = simule();
    let d = PathBuf::from(r"C:\d");
    let mut deposer = |deplaces: &[&str], deja_la, sautes| {
        let paires: Vec<_> = (deplaces.iter())
            .map(|nom| (Path::new(r"C:\a").join(nom), d.join(nom)))
            .collect();
        b.fictif.bilans.borrow_mut().push_back(Bilan {
            faite: (!paires.is_empty()).then_some(Faite::Deplacement { paires }),
            deja_la,
            sautes,
            ..Bilan::default()
        });
        let sources = vec![PathBuf::from(r"C:\a\x")];
        let depot = depot(sources, d.clone(), EffetsDepot::DEPLACEMENT);
        let _ = b.chantier.deposer(depot);
        lu_partout(&b.au_repos())
    };
    let deux = |ici: &str, ailleurs: &str| vec![[ici.to_owned(), ailleurs.to_owned()]];
    assert_eq!(
        deposer(&[], 2, 0),
        deux(
            "Ces éléments sont déjà ici.",
            "Ces éléments sont déjà dans « d »."
        )
    );
    assert_eq!(
        deposer(&["x"], 1, 0),
        deux(
            "1 élément déplacé ici, 1 déjà ici.",
            "1 élément déplacé dans « d », 1 y était déjà."
        )
    );
    assert_eq!(
        deposer(&["x", "y"], 3, 0),
        deux(
            "2 éléments déplacés ici, 3 déjà ici.",
            "2 éléments déplacés dans « d », 3 y étaient déjà."
        )
    );
    // Un autre ignoré dans la boîte de Windows : tous n'y sont pas.
    assert_eq!(deposer(&[], 1, 1), Vec::<[String; 2]>::new());
    // Un autre en échec : l'avis dit les deux.
    b.fictif.bilans.borrow_mut().push_back(Bilan {
        erreurs: vec!["accès refusé.".into()],
        deja_la: 2,
        ..Bilan::default()
    });
    let sources = vec![PathBuf::from(r"C:\a\x")];
    let _ = (b.chantier).deposer(depot(sources, d, EffetsDepot::DEPLACEMENT));
    assert_eq!(
        lu_partout(&b.au_repos()),
        deux(
            "1 élément n'a pas pu être déplacé : accès refusé. 2 éléments étaient déjà ici.",
            "1 élément n'a pas pu être déplacé : accès refusé. 2 éléments étaient déjà dans « d »."
        )
    );
}

/// Le dépôt de `source` dans `dossier`, posé par un autre programme.
fn d_un_autre(source: &str, dossier: &str) -> Depot {
    Depot {
        d_ailleurs: true,
        ..depot(vec![source.into()], dossier.into(), EffetsDepot::COPIE)
    }
}

fn sources_de(demandes: &RefCell<Vec<Demande>>) -> Vec<PathBuf> {
    let demandes = demandes.borrow();
    let sources = demandes.iter().flat_map(|demande| match demande {
        Demande::Copier { sources, .. } => sources.clone(),
        autre => panic!("pas une copie : {autre:?}"),
    });
    sources.collect()
}

fn ces_sources<const N: usize>(noms: [&str; N]) -> Vec<PathBuf> {
    noms.map(PathBuf::from).to_vec()
}

#[test]
fn les_depots_d_un_autre_programme_se_suivent_sans_retenir_les_autres() {
    let mut b = simule();
    b.fictif.retenir.set(true);
    let ici = depot(
        ces_sources([r"C:\c\z"]),
        PathBuf::from(r"C:\f"),
        EffetsDepot::COPIE,
    );
    let _ = b.chantier.deposer(d_un_autre(r"C:\a\x", r"C:\d"));
    let _ = b.chantier.deposer(d_un_autre(r"C:\b\y", r"C:\e"));
    let _ = b.chantier.deposer(ici);
    b.deja_la();
    assert_eq!(
        sources_de(&b.fictif.demandes),
        ces_sources([r"C:\a\x", r"C:\c\z"])
    );
    assert_eq!(
        b.chantier.libelles_en_cours()[1],
        "En attente : copie de 1 élément"
    );
    b.fictif.finir();
    b.deja_la();
    assert_eq!(b.chantier.libelles_en_cours(), ["Copie de 1 élément"]);
    assert_eq!(
        sources_de(&b.fictif.avec_extensions),
        ces_sources([r"C:\a\x", r"C:\b\y"])
    );
    b.fictif.retenir.set(false);
    b.fictif.finir();
    b.au_repos();
}

/// Lâché du bouton gauche, son tour n'est venu qu'après un autre : la source a repris ses fichiers.
#[test]
fn un_depot_qui_a_trop_attendu_le_dit() {
    let mut b = simule();
    b.fictif.retenir.set(true);
    let parti = |nom: &str| Bilan {
        erreurs: vec![format!("« {nom} » n'existe plus.")],
        disparues: vec![nom.into()],
        ..Bilan::default()
    };
    for (nom, bilan) in [("x", parti("x")), ("y", parti("y"))] {
        b.fictif.bilans.borrow_mut().push_back(bilan);
        let source = format!(r"C:\a\{nom}");
        let _ = b.chantier.deposer(d_un_autre(&source, r"C:\d"));
    }
    b.fictif.retenir.set(false);
    b.fictif.finir();
    // Le premier n'a rien attendu : l'avis de Windows.
    assert_eq!(
        avis(&b.au_repos()),
        [
            "1 élément n'a pas pu être copié : « x » n'existe plus.",
            "1 élément n'a pas pu être copié : la source l'a repris pendant l'attente. \
             Refaites le glisser."
        ]
    );
}

#[test]
fn la_ligne_d_une_operation_qui_attend_le_dit() {
    // Le premier vient d'une autre fenêtre : celle-ci ne montre que le sien.
    let mut b = simule();
    b.fictif.retenir.set(true);
    let ailleurs = Depot {
        origine: (FENETRE + 1).into(),
        ..d_un_autre(r"C:\a\x", r"C:\d")
    };
    let _ = b.chantier.deposer(ailleurs);
    let _ = b.chantier.deposer(d_un_autre(r"C:\b\y", r"C:\e"));
    b.deja_la();
    let ligne = |b: &Banc| b.chantier.en_cours(FENETRE).unwrap().libelle;
    assert_eq!(ligne(&b), "En attente : copie de 1 élément");
    // Son tour venu, sa fenêtre l'apprend aussitôt.
    b.fictif.finir();
    let mut suites = Vec::new();
    while let Ok(nouvelle) = b.reception.try_recv() {
        suites.extend(b.chantier.recevoir(nouvelle));
    }
    assert!(suites.contains(&Suite::Progression { fenetre: FENETRE }));
    assert_eq!(ligne(&b), "Copie de 1 élément");
    b.fictif.retenir.set(false);
    b.fictif.finir();
    b.au_repos_de_toutes();
}

#[test]
fn un_depot_qui_attend_son_tour_s_arrete_sans_rien_faire() {
    let mut b = simule();
    b.fictif.retenir.set(true);
    for source in [r"C:\a\1", r"C:\a\2", r"C:\a\3"] {
        let _ = b.chantier.deposer(d_un_autre(source, r"C:\d"));
    }
    b.chantier.arreter(2);
    b.deja_la();
    // Le troisième attend encore le premier : l'arrêt du deuxième ne le fait pas partir.
    assert_eq!(b.chantier.libelles_en_cours().len(), 2);
    assert_eq!(sources_de(&b.fictif.demandes), ces_sources([r"C:\a\1"]));
    b.fictif.finir();
    b.deja_la();
    assert_eq!(
        sources_de(&b.fictif.demandes),
        ces_sources([r"C:\a\1", r"C:\a\3"])
    );
    // Récif se ferme : ce qui attend ne se fait pas, et plus rien n'est en cours.
    let _ = b.chantier.deposer(d_un_autre(r"C:\a\4", r"C:\d"));
    assert_eq!(b.chantier.tout_arreter().len(), 2);
    b.fictif.finir();
    b.au_repos();
    assert!(!b.chantier.occupe());
    assert_eq!(b.fictif.demandes.borrow().len(), 2);
}

#[test]
fn seul_un_collage_venu_d_un_autre_programme_consulte_ses_extensions() {
    let mut b = simule();
    b.fictif.retenir.set(true);
    let x = PathBuf::from(r"C:\a\x");
    let _ = b.chantier.copier(FENETRE, vec![x]);
    let _ = b.chantier.coller(FENETRE, PathBuf::from(r"C:\d"));
    b.deja_la();
    assert!(b.fictif.avec_extensions.borrow().is_empty());
    b.fictif.presse_papiers.replace(Some(Fichiers {
        chemins: ces_sources([r"C:\t\scp1"]),
        coupes: false,
        d_ailleurs: true,
    }));
    // Collé deux fois, l'un après l'autre ; le collage de Récif, lui, tourne encore.
    let _ = b.chantier.coller(FENETRE, PathBuf::from(r"C:\e"));
    let _ = b.chantier.coller(FENETRE, PathBuf::from(r"C:\f"));
    b.deja_la();
    assert_eq!(b.fictif.avec_extensions.borrow().len(), 1);
    assert_eq!(b.fictif.demandes.borrow().len(), 2);
    b.fictif.finir();
    b.deja_la();
    assert_eq!(b.fictif.avec_extensions.borrow().len(), 2);
    b.fictif.retenir.set(false);
    b.fictif.finir();
    b.au_repos();
    // Ctrl+Z ne les consulte pas.
    let _ = b.chantier.annuler(FENETRE);
    b.au_repos();
    assert_eq!(b.fictif.demandes.borrow().len(), 4);
    assert_eq!(b.fictif.avec_extensions.borrow().len(), 2);
}
