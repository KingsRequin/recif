//! Ce que la comparaison a trouvé parmi les éléments cachés, que les listes ne montrent pas toujours.

use std::collections::HashMap;

use super::Difference;
use crate::chemin::CleDeChemin;
use crate::entree::{Entree, attr};

/// Les noms cachés d'un côté au moins, qui ne sont pas pareils des deux ; ceux que Windows protège n'en sont pas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Caches {
    pub ecarts: usize,
    pub pas_compares: usize,
}

impl Caches {
    pub fn de(cotes: [(&[Entree], &[Difference]); 2]) -> Self {
        let mut noms = HashMap::new();
        for (entrees, differences) in cotes {
            let caches = entrees.iter().zip(differences).filter(|(entree, _)| {
                attr::est_cache(entree.attributs) && !attr::est_protege(entree.attributs)
            });
            for (entree, difference) in caches {
                let pas_compare = match difference {
                    Difference::Aucune => continue,
                    difference => matches!(difference, Difference::PasCompare(_)),
                };
                noms.insert(CleDeChemin::de(&entree.nom), pas_compare);
            }
        }
        let pas_compares = noms.values().filter(|pas_compare| **pas_compare).count();
        Self {
            ecarts: noms.len() - pas_compares,
            pas_compares,
        }
    }
}
