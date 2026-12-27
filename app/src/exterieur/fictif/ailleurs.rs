//! Les demandes distantes du fictif : menées pour de bon chez les faux hôtes, et, sur ce PC, dans le seul dossier d'un essai.

use std::io;
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use recif_core::annulation::Faite;
use recif_distant::Annuaire;
use recif_sys::operations::{Annulation, Avancee, Demande, Options, Retenue, chemins_de};

use super::{Fictif, Operations, distants};

impl Fictif {
    fn lieux_des_operations(&self) -> Arc<dyn Annuaire> {
        #[cfg(test)]
        if let Some(vrais) = &*self.vrais_lieux.borrow() {
            return Arc::clone(&vrais.0);
        }
        Arc::new(self.lieux.clone())
    }

    pub(super) fn operer_ailleurs(
        &self,
        demande: Demande,
        options: Options,
        annulation: Annulation,
        rappel: Box<dyn Fn(Avancee) + Send>,
    ) -> io::Result<()> {
        let racine = match &*self.operations.borrow() {
            Operations::Reelles { racine } => Some(racine.clone()),
            Operations::Simulees if chemins_de(&demande).is_empty() => None,
            Operations::Simulees => {
                return Err(io::Error::other(
                    "un essai sans dossier à lui a voulu toucher à ce PC",
                ));
            }
        };
        let retenue = self.retenir.get().then(Retenue::new);
        if let Some(retenue) = &retenue {
            let tenue = (demande.clone(), retenue.clone());
            self.tenues.borrow_mut().push(tenue);
        }
        let options = Options {
            retenue,
            sans_fenetre: true,
            racine,
            ramasse: self.ramassee.get(),
            repit: Duration::ZERO,
            ..options
        };
        let de_windows = distants::corbeille_de_windows(&options);
        let a_ramasser = Arc::clone(&self.corbeille);
        let corbeille = Box::new(move |demande| {
            let bilan = de_windows(demande);
            if let Some(Faite::Corbeille { elements }) = &bilan.faite {
                let mut a_ramasser = a_ramasser.lock().unwrap_or_else(PoisonError::into_inner);
                a_ramasser.extend(elements.iter().cloned());
            }
            bilan
        });
        distants::operer_avec(
            self.lieux_des_operations(),
            demande,
            options,
            annulation,
            corbeille,
            rappel,
        )
    }
}
