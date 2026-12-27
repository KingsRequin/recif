//! La barre de lecture de la vidéo ou du son montré (dessin D), qui change dix fois par seconde sans que le
//! reste du panneau se repose.

use recif_core::apercu::cadrage::Placement;
use recif_core::apercu::temps_de_lecture;
use recif_ui::{ApercuUi, FenetrePrincipale};
use slint::ComponentHandle;

use super::rect;
use crate::apercu::EtatApercu;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Barre {
    pub place: Placement,
    /// Le média avance : le bouton le met en pause.
    pub lit: bool,
    pub son: bool,
    /// De 0 à 1.
    pub avance: f32,
    pub temps: String,
    /// Un clic sur la piste y mène.
    pub piste_active: bool,
}

/// La barre du média de `etat` ; vide sans vidéo ni son.
pub fn barre(etat: &EtatApercu) -> Barre {
    let video = etat.place_de_la_video().map(|place| place.barre);
    let du_son = etat.place_du_son().map(|place| place.barre);
    let Some(place) = video.or(du_son) else {
        return Barre::default();
    };
    let (position, duree) = etat.temps_du_media();
    let mut avance = if duree > 0.0 { position / duree } else { 0.0 };
    if du_son.is_some() {
        // Par pixel de l'onde : un long son ne redessine rien pour moins.
        let pixels = f64::from(place.largeur * etat.echelle).round().max(1.0);
        avance = (avance * pixels).round() / pixels;
    }
    Barre {
        place,
        lit: etat.lecture.lit(),
        son: etat.lecture.son(),
        avance: avance.clamp(0.0, 1.0) as f32,
        temps: temps_de_lecture(position, duree),
        piste_active: duree > 0.0 && etat.lecture.est_chargee(),
    }
}

/// Pose `barre` dans le panneau de `ui`.
pub fn poser_la_barre(ui: &FenetrePrincipale, barre: &Barre) {
    let apercu = ui.global::<ApercuUi>();
    apercu.set_place_barre(rect(barre.place));
    apercu.set_lecture(barre.lit);
    apercu.set_son(barre.son);
    apercu.set_avance(barre.avance);
    apercu.set_temps(barre.temps.as_str().into());
    apercu.set_piste_active(barre.piste_active);
}
