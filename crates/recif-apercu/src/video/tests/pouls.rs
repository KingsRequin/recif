//! Le pouls : quand un affichage passe pour figé, et de qui est la fenêtre tâtée.

use std::time::Duration;

use recif_sys::essais::ParentCache;
use recif_sys::fenetre_enfant::FenetreEnfant;

use super::super::pouls::{Battements, portee};

/// Ce que disent des battements : à chaque fois l'heure, en millisecondes, et la réponse.
fn verdicts(battements: &[(u64, bool)]) -> Vec<bool> {
    let mut pouls = Battements::default();
    battements
        .iter()
        .map(|&(ms, repond)| pouls.figee(Duration::from_millis(ms), repond))
        .collect()
}

#[test]
fn un_seul_silence_ne_tue_pas() {
    assert_eq!(
        verdicts(&[(500, true), (2_000, false), (2_500, true), (4_000, false)]),
        [false; 4]
    );
    assert_eq!(verdicts(&[(1_500, false), (3_000, false)]), [false, true]);
}

#[test]
fn le_reveil_du_pc_repart_de_zero() {
    // Une heure de veille : le silence d'avant ne compte plus, ni celui qu'elle a coupé en deux.
    let heure = 3_600_000;
    assert_eq!(
        verdicts(&[
            (1_500, false),
            (heure, false),
            (heure + 1_500, false),
            (heure + 3_000, false)
        ]),
        [false, false, false, true]
    );
}

#[test]
fn la_fenetre_tatee_est_celle_du_processus_en_service() {
    let parent = ParentCache::nouveau();
    let nous = std::process::id();
    assert!(portee(parent.hwnd(), nous).is_none());
    let enfant = FenetreEnfant::creer(parent.hwnd(), 0).unwrap();
    let vue = portee(parent.hwnd(), nous).map(|f| f.0 as isize);
    assert_eq!(vue, Some(enfant.hwnd()));
    // Celle d'un autre, tué et qui finit encore.
    assert!(portee(parent.hwnd(), nous + 1).is_none());
}
