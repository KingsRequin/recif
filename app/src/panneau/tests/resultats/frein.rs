//! Sans Everything, relancer relit tout le dossier : ce qui se relance de soi-même attend la fin du parcours
//! en cours, et laisse le disque se reposer.

use std::cell::Cell;

use super::fraicheur::horloge_posee;
use super::repli::ARRETE;
use super::*;

const RAPPORT: &str = r"sous\rapport.txt";

fn avancer(heure: &Cell<Duration>, secondes: u64) {
    heure.set(heure.get() + Duration::from_secs(secondes));
}

/// Un parcours commence, rendu à la demande seule attendue.
fn parcours(b: &mut Banc) -> RechercheRetenue {
    let a = b.demande();
    b.sans(&a, ARRETE);
    a
}

fn banc_qui_parcourt() -> (Banc, RechercheRetenue) {
    let mut b = banc(&["rapport.txt", RAPPORT]);
    b.p.filtrer("rapport");
    let a = parcours(&mut b);
    (b, a)
}

#[test]
fn deux_retours_de_la_fenetre_pendant_un_parcours_ne_font_qu_une_demande_apres_lui() {
    let heure = horloge_posee();
    let (mut b, a) = banc_qui_parcourt();
    for _ in 0..2 {
        avancer(&heure, 5);
        b.p.relancer_au_retour();
        b.sonne();
        assert!(b.demandes().is_empty(), "le parcours continue");
    }
    b.finir(&a);
    // Il a duré dix secondes : le disque se repose autant.
    avancer(&heure, 9);
    b.p.relancer_au_retour();
    b.sonne();
    assert!(b.demandes().is_empty(), "le disque se repose");
    avancer(&heure, 1);
    b.sonne();
    let a = parcours(&mut b);
    b.finir(&a);
    avancer(&heure, 100);
    b.sonne();
    assert!(b.demandes().is_empty(), "une seule fois");
}

#[test]
fn une_operation_pendant_un_parcours_relance_une_fois_apres_sa_fin() {
    let heure = horloge_posee();
    let (mut b, a) = banc_qui_parcourt();
    for _ in 0..2 {
        b.touche(&[RAPPORT]);
        avancer(&heure, 5);
        b.sonne();
        assert!(b.demandes().is_empty(), "le parcours continue");
    }
    b.finir(&a);
    b.sonne();
    let a = parcours(&mut b);
    b.finir(&a);
    avancer(&heure, 100);
    b.sonne();
    assert!(b.demandes().is_empty(), "une seule fois");
}

/// Un parcours qui échoue a coûté autant ; une opération attendue ne s'y perd pas.
#[test]
fn un_parcours_rate_freine_aussi() {
    let heure = horloge_posee();
    let (mut b, a) = banc_qui_parcourt();
    b.touche(&[RAPPORT]);
    avancer(&heure, 30);
    b.sonne();
    a.echouer(Echec::Dossier);
    b.recevoir();
    b.sonne();
    let a = parcours(&mut b);
    avancer(&heure, 30);
    a.echouer(Echec::Dossier);
    b.recevoir();
    avancer(&heure, 29);
    b.p.relancer_au_retour();
    b.sonne();
    assert!(b.demandes().is_empty());
    avancer(&heure, 1);
    b.sonne();
    b.demande();
}

#[test]
fn la_frappe_f5_et_le_bouton_n_attendent_pas() {
    let heure = horloge_posee();
    let (mut b, _) = banc_qui_parcourt();
    b.p.filtrer("rappor");
    parcours(&mut b);
    b.p.actualiser();
    b.lire();
    let a = parcours(&mut b);
    avancer(&heure, 30);
    b.finir(&a);
    b.p.actualiser();
    b.lire();
    let a = parcours(&mut b);
    b.finir(&a);
    b.lancer_everything();
    let lancement = b.fictif.lancements_d_everything.borrow_mut().remove(0);
    (lancement.retour)(Ok(()));
    b.recevoir();
    let a = b.demande();
    // Everything répond de nouveau : plus rien ne freine.
    b.etage(&a, SousDossiers, &[RAPPORT], true);
    for _ in 0..2 {
        b.p.relancer_au_retour();
        b.demande();
    }
}
