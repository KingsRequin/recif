//! Ce que le journal sait déjà des pannes de la recherche : chaque frappe retombe sur la même.

use std::collections::HashSet;
use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::Partage;

/// Ce qui ne marche pas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Panne {
    /// Aucun client pour parler à Everything ; il n'est d'aucun dossier.
    Client,
    CheminReel,
    Dossier,
}

impl Panne {
    fn texte(self) -> &'static str {
        match self {
            Panne::Client => "La recherche ne peut pas parler à Everything",
            Panne::CheminReel => "Recherche : le chemin réel du dossier montré ne se lit pas",
            Panne::Dossier => "Recherche : le dossier montré ne se lit pas",
        }
    }
}

/// Les pannes déjà dites : laquelle, de quel dossier, et sa cause.
#[derive(Default)]
pub(super) struct Pannes(Mutex<HashSet<(Panne, PathBuf, String)>>);

impl Pannes {
    fn dites(&self) -> MutexGuard<'_, HashSet<(Panne, PathBuf, String)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Partage {
    /// Rend `fait`, et dit au journal son échec, sans le chemin de `dossier` : une fois par dossier et par
    /// cause, jusqu'au prochain succès.
    pub(super) fn noter<T, E: Display>(
        &self,
        panne: Panne,
        dossier: &Path,
        fait: Result<T, E>,
    ) -> Result<T, E> {
        let mut dites = self.pannes.dites();
        match &fait {
            Ok(_) => dites.retain(|(quoi, ou, _)| (*quoi, &**ou) != (panne, dossier)),
            Err(cause) => {
                if dites.insert((panne, dossier.to_path_buf(), cause.to_string())) {
                    (self.acces.signaler)(format_args!("{} : {cause}", panne.texte()));
                }
            }
        }
        fait
    }
}
