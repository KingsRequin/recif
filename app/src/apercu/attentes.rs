//! Ce que l'aperçu attend encore de ses ouvriers.

use std::path::PathBuf;

use super::Apercu;
use super::animation::Suite;

impl Apercu {
    /// Ce que l'aperçu attend encore de ses ouvriers ; vide au repos (comme
    /// `Liste::attentes`).
    pub fn attentes(&self) -> Vec<&'static str> {
        let mut attentes = Vec::new();
        if !self.travaux.au_repos() {
            attentes.push("aperçu");
        }
        if self.attend_des_illustrations() {
            attentes.push("images de l'aperçu");
        }
        if self.suite_d_animation().is_some_and(Suite::a_sec) {
            attentes.push("image suivante d'un GIF");
        }
        attentes
    }

    /// Les fichiers et dossiers qu'il attend, une fois par lecture.
    pub fn chemins_attendus(&self) -> Vec<PathBuf> {
        let lectures = self.voulues.a_faire().into_iter().map(|d| d.chemin);
        lectures.chain(self.illustrations_attendues()).collect()
    }
}
