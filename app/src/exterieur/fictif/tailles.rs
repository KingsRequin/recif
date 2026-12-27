//! Les tailles de dossiers fictives : celles des dossiers que l'essai a donnés, aussitôt, ou quand il répond
//! lui-même.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fmt;
use std::path::Path;

use super::Fictif;
use crate::ouvriers::Retour;
use crate::ouvriers::recherche::{DemandeTailles, Tailles};

/// Des tailles demandées, auxquelles l'essai répond.
pub struct TaillesRetenues {
    pub demande: DemandeTailles,
    retour: Retour<Tailles>,
}

impl fmt::Debug for TaillesRetenues {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("TaillesRetenues")
            .field(&self.demande)
            .finish_non_exhaustive()
    }
}

impl TaillesRetenues {
    /// Rend ces tailles, qu'elles soient encore attendues ou non : le vrai ouvrier peut se faire doubler.
    pub fn rendre(&self, tailles: HashMap<OsString, u64>) {
        (self.retour)(Tailles {
            generation: self.demande.generation,
            tailles,
        });
    }
}

impl Fictif {
    pub(in crate::exterieur) fn mesurer(&self, demande: DemandeTailles, retour: Retour<Tailles>) {
        let retenues = TaillesRetenues { demande, retour };
        if self.retenir_les_tailles.get() {
            self.tailles_demandees.borrow_mut().push(retenues);
            return;
        }
        let tailles = self.tailles_de(&retenues.demande.dossier);
        retenues.rendre(tailles);
    }

    /// Celles des dossiers de [`Fictif::indexes`] que `dossier` contient directement.
    fn tailles_de(&self, dossier: &Path) -> HashMap<OsString, u64> {
        if self.sans_everything.get().is_some() {
            return HashMap::new();
        }
        let indexes = self.indexes.borrow();
        let directs = (indexes.iter().filter(|e| e.est_dossier)).filter_map(|e| {
            let chemin = Path::new(&e.nom);
            let nom = (chemin.parent() == Some(dossier)).then(|| chemin.file_name())??;
            Some((nom.to_os_string(), e.taille))
        });
        directs.collect()
    }
}
