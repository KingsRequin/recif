//! Ce que l'utilisateur avait sous les yeux, pour savoir s'il a changé depuis.

use crate::navigation::Navigation;
use crate::panneau::Cliche;

/// Ce que l'utilisateur avait sous les yeux : l'onglet montré et un cliché de son panneau
/// (dossier, choix). L'avis de la barre d'état et la boîte de confirmation en gardent
/// un.
pub(in crate::liaison) struct Regard {
    onglet: u64,
    cliche: Cliche,
}

impl Regard {
    pub(in crate::liaison) fn de(nav: &Navigation) -> Self {
        Self {
            onglet: nav.numero_onglet(),
            cliche: nav.panneau().cliche(),
        }
    }

    /// Ni l'onglet, ni son dossier, ni son choix n'ont changé.
    pub(in crate::liaison) fn tient(&self, nav: &Navigation) -> bool {
        nav.numero_onglet() == self.onglet && nav.panneau().tient(&self.cliche)
    }

    /// Même chose, le dossier renommé ou déplacé permis.
    pub(in crate::liaison) fn tient_malgre_le_chemin(&self, nav: &Navigation) -> bool {
        nav.numero_onglet() == self.onglet && nav.panneau().tient_malgre_le_chemin(&self.cliche)
    }

    /// Le choix que l'appli vient de faire dans le panneau montré entre dans le regard.
    pub(in crate::liaison) fn reprendre_le_choix(&mut self, nav: &Navigation) {
        nav.panneau().reprendre_le_choix(&mut self.cliche);
    }
}
