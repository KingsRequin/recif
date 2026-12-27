//! Le moment d'une mise à jour, lu dans l'appli telle qu'elle est : chaque raison d'attendre fait attendre, et elle seule.

use std::fs;

use recif_pose::attente::{Attente, Occasion, REPOS, Situation, peut_se_faire};

use super::rapporter::Copie;
use super::*;
use crate::ailleurs::ouverts::Ecriture;
use crate::maj::situation;

const CACHEE: Occasion = Occasion::ToutCache(REPOS);

/// Rien n'attend.
fn libre(occasion: Occasion) -> Situation {
    Situation {
        occasion,
        operation: false,
        fiche_en_route: false,
        a_renvoyer: false,
        coupes: false,
        renommage: false,
        boite: false,
        plein_ecran: false,
        en_epreuve: false,
    }
}

#[track_caller]
fn attend(attendue: Attente) {
    assert_eq!(peut_se_faire(&situation(Occasion::Clic)), Err(attendue));
    assert_eq!(peut_se_faire(&situation(CACHEE)), Err(attendue));
}

#[track_caller]
fn se_fait() {
    assert_eq!(situation(Occasion::Clic), libre(Occasion::Clic));
    assert_eq!(situation(CACHEE), libre(CACHEE));
    assert_eq!(peut_se_faire(&situation(CACHEE)), Ok(()));
}

#[test]
fn une_operation_en_cours_attend() {
    let c = Copie::nouvelle();
    se_fait();
    c.e.fictif.retenir.set(true);
    c.e.choisir(FICHIER);
    c.f7();
    attend(Attente::Operation);
    c.lacher();
    c.e.tourner();
    assert!(!situation(CACHEE).operation);
}

#[test]
fn une_fiche_qui_s_ecrit_attend() {
    let _c = Copie::nouvelle();
    let ecriture = Ecriture::commencer();
    attend(Attente::Fiche);
    drop(ecriture);
    se_fait();
}

#[test]
fn une_copie_a_renvoyer_attend() {
    let c = Copie::avec("notes.md");
    let copie = c.copie_de("notes.md");
    assert!(!situation(CACHEE).a_renvoyer);
    fs::write(&copie, "abcd").unwrap();
    c.jusqu_a_l_avis();
    assert!(situation(CACHEE).a_renvoyer && situation(Occasion::Clic).a_renvoyer);
    c.renvoyer();
    c.jusqu_a("le renvoi", |_| !situation(CACHEE).a_renvoyer);
}

#[test]
fn des_elements_coupes_attendent() {
    let c = Copie::nouvelle();
    c.e.choisir(FICHIER);
    c.agir(Action::Couper);
    assert_eq!(peut_se_faire(&situation(CACHEE)), Err(Attente::Coupes));
    // Un clic les perd, et le sait (R3120).
    assert!(situation(Occasion::Clic).coupes);
}

#[test]
fn un_nom_qui_s_ecrit_attend() {
    let c = Copie::nouvelle();
    c.commencer_un_nom(FICHIER, "deb");
    attend(Attente::Renommage);
    c.presser(Key::Escape);
    assert!(!situation(CACHEE).renommage);
}

#[test]
fn une_boite_ouverte_attend() {
    let c = Copie::nouvelle();
    c.e.choisir(FICHIER);
    c.frapper(Key::Delete);
    c.e.tourner();
    assert!(c.question().is_some());
    assert!(situation(CACHEE).boite && situation(Occasion::Clic).boite);
    c.repondre("Annuler");
    assert!(!situation(CACHEE).boite);
}

/// Un clic vient de quelqu'un qui voit Récif : l'écran ne se regarde que pour l'échange tout seul.
#[test]
fn un_jeu_en_plein_ecran_n_attend_que_l_echange_tout_seul() {
    let c = Copie::nouvelle();
    c.e.fictif.plein_ecran.set(true);
    assert_eq!(peut_se_faire(&situation(CACHEE)), Err(Attente::PleinEcran));
    assert_eq!(situation(Occasion::Clic), libre(Occasion::Clic));
}

#[test]
fn une_version_a_l_epreuve_attend() {
    let _c = Copie::nouvelle();
    crate::maj::poser_une_epreuve(true);
    let pendant = [situation(CACHEE), situation(Occasion::Clic)];
    crate::maj::poser_une_epreuve(false);
    assert!(pendant.iter().all(|situation| situation.en_epreuve));
    se_fait();
}
