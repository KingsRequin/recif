//! Le tri que l'onglet a pris à la corbeille et aux Récents : il l'y retrouve en y revenant, et le perd avec
//! lui (R1444).

use recif_core::pages::{IdPage, LieuSansPage};
use recif_core::tri::{Colonne, Tri};
use recif_core::vues::Affichage;

use super::page::affichage_d_une_page;

/// La colonne et le sens, ce qui seul s'y règle ; `None` : celui d'office.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TrisDesLieux {
    corbeille: Option<(Colonne, bool)>,
    recents: Option<(Colonne, bool)>,
}

impl TrisDesLieux {
    pub(super) fn retenir(&mut self, lieu: LieuSansPage, tri: &Tri) {
        let retenu = match lieu {
            LieuSansPage::Corbeille => &mut self.corbeille,
            LieuSansPage::Recents => &mut self.recents,
        };
        *retenu = Some((tri.colonne, tri.croissant));
    }

    /// L'affichage d'une page ou d'un lieu où l'onglet arrive.
    pub(super) fn affichage(&self, id: &IdPage) -> Affichage {
        let mut affichage = affichage_d_une_page(id);
        let retenu = match id.lieu() {
            Some(LieuSansPage::Corbeille) => self.corbeille,
            Some(LieuSansPage::Recents) => self.recents,
            None => None,
        };
        if let Some(retenu) = retenu {
            (affichage.tri.colonne, affichage.tri.croissant) = retenu;
        }
        affichage
    }
}
