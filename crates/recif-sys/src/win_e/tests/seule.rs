//! Une seule écoute à la fois.

use super::super::seule::{Seule, tenue};

#[test]
fn une_seule_ecoute_a_la_fois() {
    let nom = format!(r"Local\Recif-essai-seule-{}", std::process::id());
    assert!(!tenue(&nom));
    let premiere = Seule::prendre(&nom).unwrap();
    assert!(premiere.is_some());
    assert!(tenue(&nom));
    assert!(Seule::prendre(&nom).unwrap().is_none());
    drop(premiere);
    assert!(!tenue(&nom), "la refusée n'a rien gardé d'ouvert");
    assert!(Seule::prendre(&nom).unwrap().is_some());
}
