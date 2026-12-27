use std::path::{Path, PathBuf};

use super::super::{Essai, Retour, libelle};
use super::*;
use crate::pages::{Defait, Element, IdPage, Pages};
use crate::recents::Recents;

fn creation(i: u64) -> Faite {
    Faite::Creation {
        chemin: PathBuf::from(format!(r"a\{i}")),
    }
}

/// Ce que Ctrl+Z défait, du premier au dernier : les rangs.
fn rangs(mut journal: Journal) -> Vec<u64> {
    let sortis = std::iter::from_fn(|| journal.retirer());
    sortis.map(|(rang, _)| rang).collect()
}

const PLAFOND: u64 = Journal::PLAFOND as u64;

#[test]
fn un_element_revenu_efface_l_echec_d_avant() {
    let mut journal = Journal::default();
    let copies = ["x", "y", "z"].map(PathBuf::from).to_vec();
    journal.noter(1, Faite::Copie { copies });
    let mut essayer = |restes: &[&str]| {
        let essai = Essai {
            arrete: false,
            avance: false,
            restes: &restes.iter().map(PathBuf::from).collect::<Vec<_>>(),
            restes_distants: &[],
        };
        let Some((rang, Entree::Operation(a_annuler))) = journal.retirer() else {
            panic!("une opération");
        };
        let retour = a_annuler.apres(essai);
        if let Retour::AReprendre(a_annuler) = &retour {
            journal.rendre(rang, Entree::Operation(a_annuler.clone()));
        }
        retour
    };
    // Le second et le troisième ramènent un élément ; les deux derniers, rien.
    for restes in [&["x", "y", "z"][..], &["y", "z"], &["z"], &["z"]] {
        assert!(
            matches!(essayer(restes), Retour::AReprendre(_)),
            "{restes:?}"
        );
    }
    assert_eq!(essayer(&["z"]), Retour::Abandon);
    assert!(journal.dernier().is_none());
}

#[test]
fn journal_borne_a_50() {
    let mut journal = Journal::default();
    assert!(journal.dernier().is_none());
    for i in 0..=PLAFOND {
        journal.noter(i, creation(i));
    }
    // La dernière sort en premier.
    let derniere = journal.dernier().map(|entree| entree.libelle());
    assert_eq!(derniere, Some(libelle(&creation(PLAFOND))));
    // La toute première (0) est partie ; la plus ancienne gardée est la 1.
    assert_eq!(rangs(journal), Vec::from_iter((1..=PLAFOND).rev()));
}

#[test]
fn exactement_50_notes_sont_toutes_gardees() {
    let mut journal = Journal::default();
    for i in 0..PLAFOND {
        journal.noter(i, creation(i));
    }
    assert_eq!(rangs(journal).len(), Journal::PLAFOND);
}

/// Une longue opération finit après d'autres, demandées depuis.
#[test]
fn une_entree_prend_la_place_de_sa_demande() {
    let mut journal = Journal::default();
    for rang in [2, 4, 1, 3] {
        journal.noter(rang, creation(rang));
    }
    // Retirée puis rendue, elle retrouve la sienne.
    let (rang, entree) = journal.retirer().unwrap();
    journal.noter(5, creation(5));
    journal.rendre(rang, entree);
    assert_eq!(rangs(journal), [5, 4, 3, 2, 1]);
}

/// Plein, il perd la plus ancienne demande, même si c'est la dernière finie.
#[test]
fn plein_il_oublie_la_plus_ancienne_demande() {
    let mut journal = Journal::default();
    for rang in 1..=PLAFOND {
        journal.noter(rang, creation(rang));
    }
    journal.noter(0, creation(0));
    assert_eq!(rangs(journal), Vec::from_iter((1..=PLAFOND).rev()));
}

#[test]
fn les_gestes_d_une_page_et_les_operations_se_defont_dans_l_ordre() {
    let mut pages = Pages::default();
    let id = IdPage::projets();
    let elements = ["a", "b"].map(|nom| Element::nouveau(format!(r"D:\{nom}"), true));
    pages.ajouter(&id, elements);
    let mut journal = Journal::default();
    let ordre = pages.deplacer(&id, &[r"D:\b".into()], 0).unwrap();
    let ordre = GesteDePage::Ordre(ordre);
    journal.noter_de_la_page(1, ordre.clone());
    journal.noter(2, creation(1));
    let retrait = pages.retirer(&id, &[r"D:\a".into()]).unwrap();
    let retrait = GesteDePage::Retrait(retrait);
    journal.noter_de_la_page(3, retrait.clone());
    let dernier = journal.dernier().unwrap().libelle().defini();
    assert_eq!(dernier, "le retrait de 1 élément de la page");
    // Un geste se retire où qu'il soit, une fois.
    assert_eq!(journal.retirer_de_la_page(&ordre), Some(1));
    assert_eq!(journal.retirer_de_la_page(&ordre), None);
    journal.rendre(1, Entree::Page(ordre.clone()));
    assert_eq!(journal.retirer(), Some((3, Entree::Page(retrait))));
    assert!(matches!(journal.retirer(), Some((2, Entree::Operation(a))) if a.faite == creation(1)));
    assert_eq!(journal.retirer(), Some((1, Entree::Page(ordre.clone()))));
    // Ils comptent pour le même plafond.
    journal.noter(4, creation(0));
    for i in 1..=PLAFOND {
        journal.noter_de_la_page(4 + i, ordre.clone());
    }
    let sortis: Vec<_> = std::iter::from_fn(|| journal.retirer()).collect();
    assert_eq!(sortis.len(), Journal::PLAFOND);
    assert!(sortis.iter().all(|(_, e)| matches!(e, Entree::Page(_))));
}

/// Une flèche tenue ne fait qu'une entrée du journal ; chaque appui a la sienne.
#[test]
fn les_pas_d_une_meme_tenue_se_defont_ensemble() {
    let mut pages = Pages::default();
    let id = IdPage::projets();
    let elements = ["a", "b", "c"].map(|nom| Element::nouveau(format!(r"D:\{nom}"), true));
    pages.ajouter(&id, elements);
    let depart = pages.clone();
    let (a, b) = ([r"D:\a".into()], [r"D:\b".into()]);
    let mut journal = Journal::default();
    let mut pas = |journal: &mut Journal, rang, fiche, vers, tenue| {
        let ordre = pages.avancer(&id, fiche, vers, tenue).expect("un pas");
        journal.noter_de_la_page(rang, GesteDePage::Ordre(ordre));
        pages.clone()
    };
    pas(&mut journal, 1, &a, 2, false);
    let mut apres = pas(&mut journal, 3, &a, 3, true);
    // Une opération demandée entre les deux pas se défait après eux.
    journal.noter(2, creation(2));
    let Some((3, Entree::Page(geste))) = journal.retirer() else {
        panic!("les deux pas");
    };
    assert_eq!(apres.defaire(geste.clone()), Defait::Fait);
    assert_eq!(apres, depart);
    assert_eq!(journal.retirer().map(|(rang, _)| rang), Some(2));
    assert_eq!(journal.retirer(), None);
    // Un autre appui, une autre fiche ou la souris font une autre entrée, qu'une touche tenue ne rejoint pas
    // toujours.
    journal.noter_de_la_page(4, geste);
    pas(&mut journal, 5, &b, 2, true);
    pas(&mut journal, 6, &b, 0, false);
    let ordre = pages.deplacer(&id, &b, 2).expect("la souris");
    journal.noter_de_la_page(7, GesteDePage::Ordre(ordre));
    let ordre = pages.avancer(&id, &b, 0, true).expect("un pas");
    journal.noter_de_la_page(8, GesteDePage::Ordre(ordre));
    assert_eq!(rangs(journal).len(), 5);
}

#[test]
fn faite_vide_non_notee() {
    let mut journal = Journal::default();
    journal.noter(1, Faite::Copie { copies: vec![] });
    journal.noter(2, Faite::Deplacement { paires: vec![] });
    journal.noter(3, Faite::Corbeille { elements: vec![] });
    assert!(journal.dernier().is_none());
    assert!(journal.retirer().is_none());
}

/// Le chemin d'une ligne retirée des Récents ne survit pas à « Tout effacer » dans ce que Ctrl+Z garde.
#[test]
fn effacer_les_recents_oublie_leurs_retraits_et_eux_seuls() {
    let mut recents = Recents::default();
    recents.noter(Path::new(r"D:\secret.txt"), false, 1);
    let retrait = recents.retirer(&[r"D:\secret.txt".into()]).unwrap();
    let mut journal = Journal::default();
    journal.noter(1, creation(1));
    journal.noter_de_la_page(2, GesteDePage::Recents(retrait));
    let dernier = journal.dernier().unwrap().libelle().defini();
    assert_eq!(dernier, "le retrait de 1 élément des Récents");
    journal.oublier_les_recents(3);
    assert_eq!(rangs(journal), [1]);
}

/// L'effacement a son rang : ce qui s'est demandé avant lui et finit après reste dessous.
#[test]
fn un_effacement_se_passe_a_son_rang_et_une_seule_fois() {
    let mut journal = Journal::default();
    assert!(!journal.passer_l_effacement());
    journal.oublier_les_recents(2);
    journal.noter(1, creation(1));
    assert!(!journal.est_la_derniere(1));
    journal.noter(3, creation(3));
    assert!(!journal.passer_l_effacement());
    assert_eq!(journal.retirer().unwrap().0, 3);
    assert!(journal.passer_l_effacement());
    assert!(!journal.passer_l_effacement());
    assert!(journal.est_la_derniere(1));
}
