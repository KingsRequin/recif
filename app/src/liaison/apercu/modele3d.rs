//! Un modèle 3D de l'aperçu, côté liaison : les gestes qui le tournent, et les couleurs du thème où
//! il se dessine.

use recif_apercu::modele3d::Teintes;
use recif_ui::{ApercuUi, Balise, FenetrePrincipale};
use slint::ComponentHandle;

use crate::liaison::{Liaison, agir};

/// Les rappels d'un modèle 3D dans `ui`, pour la fenêtre `numero`.
pub(super) fn brancher_le_modele(ui: &FenetrePrincipale, numero: u64) {
    let apercu = ui.global::<ApercuUi>();
    apercu.on_tourner(move |dx, dy| {
        agir(numero, move |liaison| {
            liaison.apercu.tourner((dx, dy));
            liaison.peindre_l_apercu();
        });
    });
    apercu.on_lacher_modele(move || {
        agir(numero, |liaison| {
            liaison.apercu.lacher_modele();
            liaison.peindre_l_apercu();
        });
    });
    apercu.on_teintes_changees(move || agir(numero, Liaison::peindre_l_apercu));
}

/// Les couleurs d'un modèle, dans le thème de `ui`.
pub(super) fn teintes_du_modele(ui: &FenetrePrincipale) -> Teintes {
    let balise = ui.global::<Balise>();
    let matiere = balise.get_modele_3d().to_argb_u8();
    Teintes {
        matiere: [matiere.red, matiere.green, matiere.blue],
    }
}
