//! Ce que toute la fenêtre règle d'un coup dans ses onglets.

use recif_core::disposition::Cote;
use recif_core::groupes::Jour;

use super::Navigation;
use super::rangee::Rangee;
use crate::caches;

impl Navigation {
    /// Les groupes par date de tous les onglets se voient de ce jour (R825). Rend les côtés dont la
    /// liste montrée a changé.
    pub fn poser_le_jour(&mut self, jour: Jour) -> Vec<Cote> {
        let changes = Cote::TOUS.into_iter().filter(|&cote| {
            (self.rangee_mut(cote)).is_some_and(|rangee| rangee.poser_le_jour(jour))
        });
        changes.collect()
    }

    /// La vue par défaut a changé : chaque onglet dont le dossier n'est pas réglé la prend. Rend les côtés dont la liste
    /// montrée a changé.
    pub fn suivre_la_vue_par_defaut(&mut self) -> Vec<Cote> {
        let changes = Cote::TOUS
            .into_iter()
            .filter(|&cote| (self.rangee_mut(cote)).is_some_and(Rangee::suivre_la_vue_par_defaut));
        changes.collect()
    }

    /// Les éléments cachés se montrent, ou non : pour toutes les fenêtres (`crate::caches`), dont
    /// celle-ci se relit. Une fenêtre cachée le fera en se rouvrant.
    pub fn montrer_les_caches(&mut self, voir: bool) {
        caches::montrer(voir);
        if self.suspendue {
            return;
        }
        for cote in Cote::TOUS {
            if let Some(rangee) = self.rangee_mut(cote) {
                rangee.suivre_les_caches();
            }
        }
    }
}
