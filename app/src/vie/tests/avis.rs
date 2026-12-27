//! L'avis d'une opération finie, à côté de la ligne de celle qui tourne.

use recif_ui::FenetrePrincipale;

use super::session::Banc;
use super::*;
use crate::actions::chantier::{EnCours, GenreOperation};

const ARRETE: &str = "Déplacement arrêté.";

/// Une fenêtre qui dit « Déplacement arrêté. », puis montre une opération lancée à `lancee`.
fn dit_puis_montre(lancee: impl FnOnce(Instant) -> Instant) -> (String, String) {
    let b = Banc::vide();
    b.ouvrir(Some("a"));
    let numero = b.montrees()[0];
    // Une ligne ne se montre que passé 400 ms : l'avis et l'opération sont d'il y a 10 s.
    let dit = Instant::now().checked_sub(Duration::from_secs(10)).unwrap();
    let operation = EnCours {
        id: 1,
        genre: GenreOperation::Copie,
        libelle: "Copie de 3 éléments".into(),
        part: 0.5,
        autres: 0,
        depuis: lancee(dit),
    };
    liaison::agir(numero, move |liaison| {
        liaison.dire_a_l_instant(ARRETE.into(), dit);
        liaison.poser_l_operation(Some(operation));
    });
    let ui: FenetrePrincipale = b.vie(|vie| vie.fenetres[0].ui.clone_strong());
    let texte = |citation: recif_ui::Citation| citation.texte.to_string();
    (texte(ui.get_etat_avis()), texte(ui.get_operation()))
}

#[test]
fn l_avis_part_quand_une_operation_lancee_apres_lui_se_montre() {
    let (avis, ligne) = dit_puis_montre(|dit| dit + Duration::from_secs(1));
    assert_eq!(ligne, "Copie de 3 éléments");
    assert_eq!(avis, "");
}

#[test]
fn l_avis_reste_a_cote_d_une_operation_lancee_avant_lui() {
    let (avis, ligne) = dit_puis_montre(|dit| dit - Duration::from_secs(1));
    assert_eq!(ligne, "Copie de 3 éléments");
    assert_eq!(avis, ARRETE);
}

#[test]
fn l_avis_reste_tant_que_la_ligne_ne_se_montre_pas() {
    let (avis, ligne) = dit_puis_montre(|_| Instant::now() + Duration::from_secs(60));
    assert_eq!(ligne, "");
    assert_eq!(avis, ARRETE);
}
