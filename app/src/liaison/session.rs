//! Ce que la session retient d'une fenêtre (R626), et l'annonce de ce qui le change.

use recif_core::session::FenetreRetenue;

use super::{FENETRES, Liaison};
use crate::vie::relais;

/// Ce que la session retient de la fenêtre `numero`, sans sa place, que Windows connaît ; `None` si
/// elle n'existe plus ou qu'elle travaille.
pub fn retenue(numero: u64) -> Option<FenetreRetenue> {
    let partage = FENETRES.with(|r| r.borrow().trouver(numero))?;
    let liaison = partage.try_borrow().ok()?;
    Some(liaison.nav.retenue(liaison.disposes.force()))
}

impl Liaison {
    /// Annonce que la session a changé, si c'est vrai. Le séjour suit le même dossier.
    pub(super) fn suivre_la_session(&self) {
        self.suivre_le_sejour();
        let empreinte = Some(self.nav.empreinte(self.disposes.force()));
        if self.session_annoncee.replace(empreinte) != empreinte {
            relais::session_changee();
        }
    }
}
