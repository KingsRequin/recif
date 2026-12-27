//! La suppression définitive dont la boîte de confirmation est ouverte (R725). Maj+Suppr la réserve :
//! ce qu'elle doit attendre et l'identité de ses cibles se relèvent à ce moment, et la fin de chaque
//! opération liée la juge comme si elle était partie (R685). Une cible remplacée entre-temps, même par
//! un autre programme, n'est pas effacée (R955). Confirmée, elle prend sa place à la suite ;
//! jusque-là elle ne compte pour rien en cours, et rien ne l'attend.

use std::path::PathBuf;
use std::time::Instant;

use recif_sys::operations::Demande;

use super::{Chantier, Nature, Operation, Origine, Suite};

impl Chantier {
    /// La boîte s'ouvre sur `chemins`, demandée depuis `origine` : le numéro à rendre avec sa réponse,
    /// à [`Self::confirmer_la_reserve`] ou à [`Self::rendre_la_reserve`].
    pub fn reserver_la_suppression(
        &mut self,
        origine: impl Into<Origine>,
        chemins: Vec<PathBuf>,
    ) -> u64 {
        let id = self.numeroter();
        let (demande, nature) = pour_de_bon(chemins);
        let mut reservee = Operation::nouvelle(id, origine.into(), demande, nature, Instant::now());
        reservee.apres = self.celles_a_attendre(&reservee);
        self.relever_ses_temoins(&mut reservee);
        self.reservees.push(reservee);
        id
    }

    /// « Supprimer » : elle part, attend ce qui lui est lié et tourne encore, ou est abandonnée si ce
    /// qui a fini depuis le geste l'a rendue dangereuse.
    #[must_use = "ses suites vont aux fenêtres et à l'appli (`liaison::actions::appliquer`)"]
    pub fn confirmer_la_reserve(&mut self, id: u64) -> Vec<Suite> {
        let Some(rang) = self.reservees.iter().position(|o| o.id == id) else {
            return Vec::new();
        };
        let mut operation = self.reservees.remove(rang);
        self.suivre(|chantier| {
            // Ce qui a été demandé pendant que la boîte était ouverte passe avant elle.
            operation.id = chantier.numeroter();
            operation.depuis = Instant::now();
            if operation.sans_effet.is_none() {
                let liees = chantier.celles_a_attendre(&operation);
                operation.apres.retain(|id| !liees.contains(id));
                operation.apres.extend(liees);
            } else {
                operation.liberer();
            }
            chantier.placer(operation);
            Vec::new()
        })
    }

    /// La boîte se ferme sans rien supprimer.
    pub fn rendre_la_reserve(&mut self, id: u64) {
        self.reservees.retain(|o| o.id != id);
    }
}

/// Effacer `chemins` pour de bon.
pub(super) fn pour_de_bon(chemins: Vec<PathBuf>) -> (Demande, Nature) {
    let nombre = chemins.len();
    let nature = Nature::Suppression { nombre };
    (Demande::Supprimer { cibles: chemins }, nature)
}
