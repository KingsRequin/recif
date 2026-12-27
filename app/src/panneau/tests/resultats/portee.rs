//! « Ici », « Partout » et les filtres, puis ce que la barre d'état en sait : le temps d'attente et ce qui ne
//! se montre pas.

use std::cell::Cell;
use std::time::Duration;

use recif_core::famille::Famille;

use super::*;
use crate::apercu::horloge;

fn cherchee(b: &Banc) -> (String, Portee, bool) {
    let recherche = b.p.recherche().unwrap();
    let images = recherche.filtres.contient(Famille::Image);
    (recherche.texte.clone(), recherche.portee, images)
}

#[test]
fn la_portee_et_les_filtres_changent_sans_perdre_le_texte() {
    let mut b = banc(&["rapport.txt", "rapport.png"]);
    b.p.filtrer("rap");
    b.demandes();
    b.p.basculer_le_filtre(Famille::Image);
    assert_eq!(cherchee(&b), ("rap".into(), Portee::Ici, true));
    assert_eq!(noms(&b.p), ["rapport.png"]);
    b.demandes();
    b.p.porter_la_recherche(Portee::Partout);
    assert_eq!(cherchee(&b), ("rap".into(), Portee::Partout, true));
    assert_eq!(b.demande().demande.recherche.portee, Portee::Partout);
    // La même portée ne redemande rien.
    b.p.porter_la_recherche(Portee::Partout);
    assert!(b.demandes().is_empty());
    b.p.basculer_le_filtre(Famille::Image);
    b.p.porter_la_recherche(Portee::Ici);
    assert_eq!(cherchee(&b), ("rap".into(), Portee::Ici, false));
}

/// Un clic traité après Échap ne rouvre rien.
#[test]
fn une_recherche_fermee_n_a_ni_portee_ni_filtre() {
    let mut b = banc(&["rapport.txt"]);
    b.p.porter_la_recherche(Portee::Partout);
    b.p.basculer_le_filtre(Famille::Image);
    assert!(b.p.recherche().is_none());
}

#[test]
fn l_attente_compte_depuis_la_premiere_frappe_sans_reponse() {
    let heure = Rc::new(Cell::new(Duration::ZERO));
    let lue = heure.clone();
    horloge::poser(Rc::new(move || lue.get()));
    let ms = Duration::from_millis;
    let mut b = banc(&["rapport.txt"]);
    let attente = |b: &Banc| b.p.resultats().unwrap().attente(heure.get());
    b.p.filtrer("r");
    assert_eq!(attente(&b), Some(ms(0)));
    heure.set(ms(300));
    b.p.filtrer("ra");
    heure.set(ms(500));
    assert_eq!(attente(&b), Some(ms(500)));
    let derniere = b.demandes().pop().unwrap();
    b.etage(&derniere, SousDossiers, &[], false);
    assert_eq!(attente(&b), Some(ms(500)), "la suite manque encore");
    b.etage(&derniere, Technique, &[], true);
    assert_eq!(attente(&b), None);
    // La suivante repart de zéro ; un onglet caché n'attend rien.
    b.p.filtrer("rap");
    heure.set(ms(600));
    assert_eq!(attente(&b), Some(ms(100)));
    b.p.se_montrer(false);
    assert_eq!(attente(&b), None);
    heure.set(ms(900));
    b.p.se_montrer(true);
    assert_eq!(attente(&b), Some(ms(0)));
    b.demandes().pop().unwrap().echouer(Echec::Everything);
    b.recevoir();
    assert_eq!(attente(&b), None);
}

#[test]
fn ce_que_les_etages_n_ont_pas_rendu_se_compte() {
    let mut b = banc(&["rapport.txt"]);
    b.p.filtrer("rap");
    let restants = |b: &Banc| b.p.resultats().unwrap().restants();
    let a = b.demande();
    a.rendre(SousDossiers, 19, trouves(&[r"sous\rapport 1.txt"]), false);
    a.rendre(Technique, 4, trouves(&[r"target\rapport.rs"]), true);
    b.recevoir();
    assert_eq!(restants(&b), 18 + 3);
    // Le total de la recherche suivante n'est pas encore connu.
    b.p.filtrer("rapp");
    assert_eq!(restants(&b), 0);
}
