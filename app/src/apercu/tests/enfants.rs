//! Les fenêtres enfants où mpv et Office dessinent (R277, R279, R295) : leur place, et leur fin. Aucune ne
//! se voit.

use recif_apercu::video::ModeLecture;
use recif_sys::essais::{ParentCache, jamais_au_premier_plan};
use recif_ui::Rect;

use crate::apercu::enfants::{Enfants, EtatEnfants, place_de_l_enfant};

const FOND: u32 = 0x10_1113;

const ZONE: Rect = Rect {
    x: 100.0,
    y: 50.0,
    largeur: 400.0,
    hauteur: 300.0,
};

#[test]
fn enfant_suit_la_zone_annoncee() {
    assert_eq!(
        place_de_l_enfant(ZONE, false, true, 1.5),
        Some((150, 75, 600, 450))
    );
    let vide = Rect {
        largeur: 0.0,
        ..ZONE
    };
    assert_eq!(place_de_l_enfant(vide, false, true, 1.5), None);
}

#[test]
fn enfant_cache_quand_un_menu_s_ouvre() {
    assert!(place_de_l_enfant(ZONE, false, true, 1.0).is_some());
    assert_eq!(place_de_l_enfant(ZONE, true, true, 1.0), None);
}

#[test]
fn enfant_cache_quand_l_apercu_se_ferme() {
    assert!(place_de_l_enfant(ZONE, false, true, 1.0).is_some());
    assert_eq!(place_de_l_enfant(ZONE, false, false, 1.0), None);
}

#[test]
fn enfant_detruit_apres_la_liberation() {
    let parent = ParentCache::nouveau();
    let mut enfants = Enfants::default();
    let hwnd = enfants.video.porter(parent.hwnd(), FOND).unwrap();
    jamais_au_premier_plan("création");
    enfants.video.occuper();
    // Les 30 s : le prochain lecteur reprend la même fenêtre.
    enfants.lecteur_libere(ModeLecture::Video);
    assert_eq!(enfants.etat(), EtatEnfants::Vivante);
    assert_eq!(enfants.video.porter(parent.hwnd(), FOND).unwrap(), hwnd);
    enfants.video.occuper();
    assert!(enfants.fermer());
    assert_eq!(enfants.etat(), EtatEnfants::EnLiberation);
    enfants.lecteur_libere(ModeLecture::Son);
    assert_eq!(enfants.etat(), EtatEnfants::EnLiberation, "pas le son");
    assert!(parent.a_un_enfant());
    enfants.lecteur_libere(ModeLecture::Video);
    assert_eq!(enfants.etat(), EtatEnfants::Liberee);
    assert!(!parent.a_un_enfant());
}

#[test]
fn sans_lecteur_la_fenetre_part_tout_de_suite() {
    let mut enfants = Enfants::default();
    assert!(!enfants.fermer());
    assert_eq!(enfants.etat(), EtatEnfants::Liberee);
    // Libéré par les 30 s avant la fermeture : plus rien à attendre.
    let parent = ParentCache::nouveau();
    let mut enfants = Enfants::default();
    enfants.video.porter(parent.hwnd(), FOND).unwrap();
    enfants.video.occuper();
    enfants.lecteur_libere(ModeLecture::Video);
    assert!(!enfants.fermer());
    assert!(!parent.a_un_enfant());
}

#[test]
fn la_fenetre_attend_la_video_et_le_document() {
    let parent = ParentCache::nouveau();
    let mut enfants = Enfants::default();
    let video = enfants.video.porter(parent.hwnd(), FOND).unwrap();
    enfants.video.occuper();
    let office = enfants.office.porter(parent.hwnd(), FOND).unwrap();
    enfants.office.occuper();
    assert_ne!(video, office);
    assert!(enfants.fermer());
    enfants.lecteur_libere(ModeLecture::Video);
    assert_eq!(enfants.etat(), EtatEnfants::EnLiberation);
    assert!(parent.a_un_enfant(), "le document la quitte encore");
    enfants.office_libere();
    assert_eq!(enfants.etat(), EtatEnfants::Liberee);
    assert!(!parent.a_un_enfant());
}
