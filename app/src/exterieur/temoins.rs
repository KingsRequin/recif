//! Les témoins d'une suppression qui attend, ou dont la boîte est ouverte : de quoi reconnaître chacune
//! de ses cibles.

use std::path::PathBuf;

use recif_sys::surveillance::Temoin;

use super::{Exterieur, Operations};
use crate::incidents::signaler;
use crate::ouvriers::{Retour, lancer};

/// Le témoin de chaque élément demandé, dans l'ordre ; `None` pour un élément absent ou illisible.
pub type Temoins = Vec<Option<Temoin>>;

impl Exterieur {
    /// Relève les témoins de `chemins` et les rend par `retour`. Le réel lit le disque sur un ouvrier ;
    /// si celui-ci ne peut pas naître, tout est illisible. Le fictif les relève aussitôt.
    pub fn relever_les_temoins(&self, chemins: Vec<PathBuf>, retour: Retour<Temoins>) {
        let relever =
            |chemins: &[PathBuf]| -> Temoins { chemins.iter().map(|c| Temoin::de(c)).collect() };
        match self {
            Exterieur::Reel => {
                let rien = vec![None; chemins.len()];
                let pour_l_ouvrier = retour.clone();
                let ouvrier = move || pour_l_ouvrier(relever(&chemins));
                if let Err(e) = lancer("recif-temoins", ouvrier) {
                    signaler(format_args!("Le fil des témoins n'a pas pu naître : {e}"));
                    retour(rien);
                }
            }
            Exterieur::Fictif(fictif) => {
                let temoins = match *fictif.operations.borrow() {
                    Operations::Simulees => vec![Some(Temoin::simule()); chemins.len()],
                    Operations::Reelles { .. } => relever(&chemins),
                };
                fictif.rendre_les_temoins(temoins, retour);
            }
        }
    }
}
