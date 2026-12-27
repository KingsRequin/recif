//! L'écoute suit l'interrupteur. Aucun vrai crochet : le clavier est inventé (`faux`).

use std::io::ErrorKind;
use std::sync::mpsc;

use recif_sys::win_e::Ordre as OrdreDesGestes;

use super::faux::Fait::{AWindows, Explorateur, Pose, Refus, Releve, Renonce, Retrait};
use super::faux::{Banc, Monde};
use super::*;

fn pose() -> (Monde, Banc) {
    let (monde, mut banc) = Monde::nouveau(true);
    banc.tourner();
    assert_eq!(monde.faits(), [Pose]);
    (monde, banc)
}

#[test]
fn seule_l_instance_installee_ecoute_et_si_le_choix_le_veut() {
    assert!(doit_ecouter(true, true));
    assert!(!doit_ecouter(false, true), "instance nommée, ou essai");
    assert!(!doit_ecouter(true, false), "WIN_E_PAR_CROCHET à non");
}

/// Un essai n'est jamais l'installée : ni fil, ni écoute.
#[test]
fn sans_y_etre_autorise_rien_ne_demarre() {
    demarrer();
    assert!(GARDE.with_borrow(Option::is_none));
    suivre();
    arreter();
}

#[test]
fn l_ecoute_suit_l_interrupteur() {
    let (monde, mut banc) = Monde::nouveau(false);
    banc.tourner();
    assert_eq!(monde.faits(), []);
    monde.presser();
    assert_eq!(monde.faits(), [AWindows]);
    monde.interrupteur(Some(true));
    banc.suivre();
    assert_eq!(monde.faits(), [Pose]);
    monde.interrupteur(Some(false));
    banc.suivre();
    assert_eq!(monde.faits(), [Retrait]);
    monde.presser();
    assert_eq!(monde.faits(), [AWindows]);
    assert!(!monde.reveiller(), "éteint, rien ne guette plus");
}

/// Le second basculement est déjà écrit quand le premier se lit.
#[test]
fn bascule_deux_fois_vite_le_dernier_etat_l_emporte() {
    let (monde, mut banc) = pose();
    monde.interrupteur(Some(false));
    monde.interrupteur(Some(true));
    banc.suivre();
    banc.suivre();
    assert_eq!(monde.faits(), [Releve, Releve]);
    monde.interrupteur(Some(true));
    monde.interrupteur(Some(false));
    banc.suivre();
    banc.suivre();
    assert_eq!(monde.faits(), [Retrait]);
}

#[test]
fn un_registre_illisible_ne_change_rien() {
    let (monde, mut banc) = pose();
    monde.interrupteur(None);
    banc.suivre();
    assert_eq!(monde.faits(), [Releve]);
    let (monde, mut banc) = Monde::nouveau(false);
    monde.interrupteur(None);
    banc.tourner();
    assert_eq!(monde.faits(), []);
}

#[test]
fn au_reveil_le_crochet_perdu_se_repose() {
    let (monde, mut banc) = pose();
    monde.perdre_le_crochet();
    monde.presser();
    assert_eq!(monde.faits(), [AWindows]);
    assert!(monde.reveiller());
    banc.tourner();
    assert_eq!(monde.faits(), [Releve]);
    monde.presser();
    assert_eq!((monde.faits().len(), monde.recues().len()), (0, 1));
}

/// Un déverrouillage que Windows n'a pas voulu annoncer au démarrage se redemande au retour d'une fenêtre.
#[test]
fn ce_que_le_guet_n_a_pas_eu_se_redemande() {
    let (monde, mut banc) = pose();
    assert_eq!(monde.guets_completes(), 0);
    banc.suivre();
    assert_eq!(monde.guets_completes(), 1);
}

/// Lire le registre prend du temps : une fenêtre déjà montrée ne l'attend pas, l'Explorateur s'ouvrirait.
#[test]
fn une_fenetre_montree_passe_avant_la_lecture_du_registre() {
    let (monde, mut banc) = pose();
    monde.presser();
    let demande = monde.recues().remove(0);
    assert!(demande.prendre());
    banc.faire_attendre();
    demande.montree();
    banc.tourner();
    assert_eq!(monde.sans_fenetre_a_la_lecture(), 0);
}

#[test]
fn une_ecoute_morte_se_remplace_une_fois() {
    let (monde, mut banc) = pose();
    monde.mourir();
    banc.suivre();
    assert_eq!(monde.faits(), [Pose]);
    // Morte encore, sans avoir répondu entre-temps.
    monde.mourir();
    banc.suivre();
    assert_eq!(monde.faits(), [Renonce]);
    banc.suivre();
    assert_eq!(monde.faits(), [], "Win+E reste à Windows, dit une fois");
    monde.presser();
    assert_eq!(monde.faits(), [AWindows]);
    // Éteindre puis rallumer lui redonne sa chance.
    monde.interrupteur(Some(false));
    banc.suivre();
    monde.interrupteur(Some(true));
    banc.suivre();
    assert_eq!(monde.faits(), [Pose]);
}

#[test]
fn deux_morts_separees_par_une_reponse_ne_sont_pas_de_suite() {
    let (monde, mut banc) = pose();
    for _ in 0..3 {
        monde.mourir();
        banc.suivre();
        assert_eq!(monde.faits(), [Pose]);
        banc.suivre();
        assert_eq!(monde.faits(), [Releve]);
    }
}

#[test]
fn une_fenetre_montree_a_une_ecoute_morte_la_remplace() {
    let (monde, mut banc) = pose();
    monde.presser();
    let demande = monde.recues().remove(0);
    assert!(demande.prendre());
    monde.mourir();
    demande.montree();
    banc.tourner();
    assert_eq!(monde.faits(), [Explorateur, Pose]);
    // Celle d'une écoute passée ne dit rien à la neuve, dont les numéros recommencent.
    demande.montree();
    banc.tourner();
    assert_eq!(monde.faits(), []);
}

#[test]
fn un_crochet_refuse_se_retente_une_fois() {
    let (monde, mut banc) = Monde::nouveau(true);
    monde.refuser(&[ErrorKind::Other]);
    banc.tourner();
    assert_eq!(monde.faits(), [Refus, Pose]);
    let (monde, mut banc) = Monde::nouveau(true);
    monde.refuser(&[ErrorKind::Other; 2]);
    banc.tourner();
    banc.suivre();
    assert_eq!(monde.faits(), [Refus, Refus, Renonce]);
}

/// La page de réglages le dit, jusqu'à ce que l'écoute reprenne, ou ne soit plus voulue.
#[test]
fn une_ecoute_refusee_se_sait() {
    let (monde, mut banc) = Monde::nouveau(true);
    monde.refuser(&[ErrorKind::Other; 2]);
    banc.tourner();
    assert!(monde.en_panne());
    monde.interrupteur(Some(false));
    banc.suivre();
    assert!(!monde.en_panne());
    monde.interrupteur(Some(true));
    banc.suivre();
    assert_eq!(monde.faits(), [Refus, Refus, Renonce, Pose]);
    assert!(!monde.en_panne());
}

/// Un essai tient l'écoute : ce n'est pas un échec, et l'instance la reprend après lui.
#[test]
fn l_ecoute_d_un_autre_recif_se_reprend_apres_lui() {
    let (monde, mut banc) = Monde::nouveau(true);
    monde.refuser(&[ErrorKind::AlreadyExists; 3]);
    banc.tourner();
    banc.suivre();
    banc.suivre();
    assert_eq!(monde.faits(), [Refus, Refus, Refus]);
    banc.suivre();
    assert_eq!(monde.faits(), [Pose]);
}

#[test]
fn la_fenetre_montree_retient_l_explorateur() {
    let (monde, mut banc) = pose();
    monde.presser();
    let demande = monde.recues().remove(0);
    assert!(demande.prendre());
    demande.montree();
    banc.tourner();
    monde.filet();
    assert_eq!(monde.faits(), []);
}

/// Éteint juste après un Win+E : Récif ou l'Explorateur, jamais les deux.
#[test]
fn eteindre_partage_les_demandes_en_cours() {
    // Pas encore prise : l'Explorateur, et Récif la jette.
    let (monde, mut banc) = pose();
    monde.presser();
    let demande = monde.recues().remove(0);
    monde.interrupteur(Some(false));
    banc.suivre();
    assert_eq!(monde.faits(), [Retrait, Explorateur]);
    assert!(!demande.prendre());
    // Prise : sa fenêtre s'ouvre déjà.
    let (monde, mut banc) = pose();
    monde.presser();
    let demande = monde.recues().remove(0);
    assert!(demande.prendre());
    monde.interrupteur(Some(false));
    banc.suivre();
    assert_eq!(monde.faits(), [Retrait]);
}

/// Récif s'arrête : même la fenêtre commencée ne viendra pas.
#[test]
fn a_l_arret_une_demande_sans_fenetre_va_a_l_explorateur() {
    for prise in [false, true] {
        let (monde, mut banc) = pose();
        monde.presser();
        let demande = monde.recues().remove(0);
        assert!(!prise || demande.prendre());
        banc.finir();
        assert_eq!(monde.faits(), [Retrait, Explorateur]);
        assert!(!demande.prendre());
    }
    let (monde, mut banc) = pose();
    banc.finir();
    assert_eq!(monde.faits(), [Retrait]);
}

#[test]
fn une_demande_lue_trop_tard_se_jette() {
    let (monde, _banc) = {
        let (monde, banc) = pose();
        monde.presser();
        (monde, banc)
    };
    assert!(!monde.recues_en_retard()[0].prendre());
}

#[test]
fn recommencer_change_l_ordre_des_gestes() {
    let (monde, mut banc) = pose();
    monde.ordre(OrdreDesGestes::DemandePuisNeutre);
    monde.presser();
    banc.recommencer();
    assert_eq!(monde.faits(), [Retrait, Explorateur, Pose]);
    monde.presser();
    let ordres: Vec<_> = monde.recues().iter().map(Demande::ordre).collect();
    assert_eq!(
        ordres,
        [
            OrdreDesGestes::NeutrePuisDemande,
            OrdreDesGestes::DemandePuisNeutre
        ]
    );
}

/// Le vrai fil : l'interface donne ses ordres pendant qu'une pose dure, et n'attend que la fin.
#[test]
fn l_interface_n_attend_pas_la_pose() {
    let (monde, _) = Monde::nouveau(true);
    let mut moyens = monde.moyens();
    let (lacher, retenue) = mpsc::channel::<()>();
    let poser = moyens.poser;
    moyens.poser = Box::new(move |ordre, demander| {
        retenue.recv().unwrap();
        poser(ordre, demander)
    });
    let garde = Garde::poster(moyens).unwrap();
    garde.suivre();
    garde.suivre();
    assert_eq!(monde.faits(), []);
    lacher.send(()).unwrap();
    garde.finir();
    assert_eq!(monde.faits(), [Pose, Releve, Retrait]);
}
