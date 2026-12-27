//! Les Récents d'un scénario (`recents`) : inventés, jamais ceux de l'utilisateur ; rien ne les écrit.

use std::path::PathBuf;

use recif_core::entree::Entree;
use recif_core::recents::Recent;
use serde::Deserialize;

use super::Scenario;
use crate::recents;
use crate::rendu::essai::DATE_FIXE;

/// Le jour du rendu (`essai::JOUR`), à 10 h UTC : neuf jours après la date fixe.
pub(super) const LE_JOUR_MS: i64 = DATE_FIXE.as_millis() as i64 + 9 * 86_400_000;
/// Ce que pèse chaque fichier vérifié.
const TAILLE: u64 = 19_456;

/// Un élément de l'historique : son chemin complet, « / » permis et final pour un dossier.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecentDuRendu {
    chemin: String,
    /// Ouvert tant de minutes avant 10 h UTC, le jour du rendu.
    #[serde(default)]
    minutes: i64,
    /// Son disque ne dit rien de lui.
    #[serde(default)]
    non_verifie: bool,
}

impl RecentDuRendu {
    fn chemin(&self) -> PathBuf {
        PathBuf::from(self.chemin.replace('/', "\\"))
            .components()
            .collect()
    }

    fn est_dossier(&self) -> bool {
        self.chemin.ends_with('/')
    }
}

impl Scenario {
    /// Pose l'historique, et rend ce que les disques diront de ceux qui y sont encore.
    pub fn poser_les_recents(&self) -> Vec<(PathBuf, Entree)> {
        let mut par_heure: Vec<_> = self.recents.iter().collect();
        par_heure.sort_by_key(|recent| recent.minutes);
        let elements = par_heure.into_iter().map(|recent| {
            let ouvert_ms = LE_JOUR_MS - recent.minutes * 60_000;
            Recent::nouveau(recent.chemin(), recent.est_dossier(), ouvert_ms)
        });
        recents::poser(elements.collect());
        let verifies = self.recents.iter().filter(|recent| !recent.non_verifie);
        let presents = verifies.map(|recent| {
            let chemin = recent.chemin();
            let entree = Entree {
                nom: chemin.file_name().unwrap_or_default().to_owned(),
                est_dossier: recent.est_dossier(),
                taille: if recent.est_dossier() { 0 } else { TAILLE },
                ..Entree::default()
            };
            (chemin, entree)
        });
        presents.collect()
    }

    pub(super) fn verifier_les_recents(&self) -> Result<(), String> {
        let relatif = |r: &&RecentDuRendu| {
            let chemin = r.chemin();
            !chemin.is_absolute()
        };
        match self.recents.iter().find(relatif) {
            Some(recent) => Err(format!(
                "recents : « {} » : un chemin complet (C:/…) est attendu",
                recent.chemin
            )),
            None => Ok(()),
        }
    }
}
