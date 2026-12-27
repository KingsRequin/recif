//! Les en-têtes des groupes d'une liste, tous donnés à Slint : ils sont onze au plus.

use recif_core::format::nombre;
use recif_core::grille::Grille;
use recif_core::groupes::Groupe;
use recif_ui::EnteteUi;

use super::Liste;
use crate::modeles::poser;

impl Liste {
    /// Pose l'en-tête de chacun de ces groupes, à sa place dans la grille.
    pub(super) fn poser_les_entetes(&self, grille: &Grille, groupes: &[Groupe]) {
        let entetes = (grille.entetes())
            .map(|(rang, place)| EnteteUi {
                titre: groupes[rang].titre(self.tri.groupe).as_ref().into(),
                nombre: nombre(groupes[rang].nombre as u64).into(),
                y: place.y,
            })
            .collect();
        poser(&self.entetes, entetes);
    }
}
