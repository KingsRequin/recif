//! La fenêtre d'un scénario qui commence comme une fenêtre de la session (`session`).

use std::path::{Path, PathBuf};

use recif_core::session::{FenetreRetenue, OngletRetenu};

use super::Scenario;
use crate::navigation::decrit::{Depart, FenetreDecrite};

impl Scenario {
    /// Sur quoi s'ouvre la première fenêtre : le dossier d'essai, ou celle de `session`.
    pub fn depart(&self, dossier: &Path) -> Depart {
        let Some(fenetre) = self.session.first() else {
            return Depart::Dossier(dossier.to_path_buf());
        };
        let mut fenetre = fenetre.clone();
        let rangees = fenetre.rangees.iter_mut();
        for onglet in rangees.flat_map(|rangee| &mut rangee.onglets) {
            if let Some(chemin) = onglet.dossier() {
                *onglet = dans(dossier, &chemin).as_path().into();
            }
        }
        Depart::Fenetre(FenetreDecrite::depuis(&fenetre, None))
    }

    pub(super) fn verifier_la_session(&self) -> Result<(), String> {
        let plein = |onglet: &OngletRetenu| {
            (onglet.dossier()).is_none_or(|chemin| !chemin.as_os_str().is_empty())
        };
        let pleine = |f: &FenetreRetenue| {
            let mut rangees = f.rangees.iter();
            !f.rangees.is_empty()
                && rangees.all(|r| r.actif < r.onglets.len() && r.onglets.iter().all(plein))
        };
        match &self.session[..] {
            [] => Ok(()),
            [fenetre] if pleine(fenetre) => Ok(()),
            _ => Err("session : une seule fenêtre, sans panneau ni onglet vide".into()),
        }
    }
}

/// `chemin` (« . », « Photos », « Photos/2026 ») dans le dossier d'essai.
pub fn dans(dossier: &Path, chemin: &Path) -> PathBuf {
    dossier.join(chemin).components().collect()
}
