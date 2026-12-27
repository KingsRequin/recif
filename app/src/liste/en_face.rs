//! Ce que la liste d'un panneau doit à celui d'en face : ses différences avec lui, et ce qu'elle lui
//! passe quand ils changent de côté.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::mem;

use recif_core::comparaison::Difference;
use recif_core::comparaison::profonde::Raison;

use super::Liste;
use crate::ouvriers::lancer;

/// Au-delà, une table se libère sur un ouvrier.
const GROSSE_TABLE: usize = 10_000;

/// Ce que chaque entrée d'un dossier dit de celui d'en face, par son nom.
#[derive(Debug, Default)]
pub struct Differences {
    par_nom: HashMap<OsString, Difference>,
    /// Ce que dit une entrée qui n'y est pas.
    inconnue: Difference,
}

impl Differences {
    /// Celles qui diffèrent ; les autres n'y sont pas.
    pub fn simples(par_nom: HashMap<OsString, Difference>) -> Self {
        Self {
            par_nom,
            inconnue: Difference::Aucune,
        }
    }

    /// Toutes celles que la comparaison en profondeur a vues, pareilles comprises. Les autres sont encore à voir, ou ne
    /// le seront pas s'il en `manque`.
    pub fn profondes(par_nom: HashMap<OsString, Difference>, manque: Option<Raison>) -> Self {
        Self {
            par_nom,
            inconnue: manque.map_or(Difference::EnCours, Difference::PasCompare),
        }
    }

    pub fn de(&self, nom: &OsStr) -> Difference {
        self.par_nom.get(nom).copied().unwrap_or(self.inconnue)
    }
}

impl Liste {
    /// Pose les différences avec le dossier d'en face : seules les lignes visibles dont la
    /// différence change se refont.
    pub fn poser_les_differences(&mut self, differences: Differences) {
        let avant = {
            let mut donnees = self.modele.donnees.borrow_mut();
            mem::replace(&mut donnees.differences, differences)
        };
        self.rafraichir(|d, _, e| d.differences.de(&e.nom) != avant.de(&e.nom));
        self.dire_le_survol();
        if avant.par_nom.len() > GROSSE_TABLE {
            // Sans ouvrier, elle se libère ici.
            let _ = lancer("recif-differences", move || drop(avant));
        }
    }

    /// Les deux panneaux changent de côté : les images, comptes, types, différences et étiquettes gardés
    /// suivent leurs dossiers, qui se remontrent sans rien redemander.
    pub fn echanger_la_memoire(&self, autre: &Self) {
        let mut ici = self.modele.donnees.borrow_mut();
        let mut la_bas = autre.modele.donnees.borrow_mut();
        mem::swap(&mut ici.images, &mut la_bas.images);
        mem::swap(&mut ici.comptes, &mut la_bas.comptes);
        mem::swap(&mut ici.types, &mut la_bas.types);
        mem::swap(&mut ici.differences, &mut la_bas.differences);
        mem::swap(&mut ici.etiquettes, &mut la_bas.etiquettes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un dossier de trop de fichiers n'est pas « en cours » pour toujours.
    #[test]
    fn ce_que_la_table_ne_nomme_pas_dit_pourquoi() {
        let de = |differences: Differences| differences.de(OsStr::new("f"));
        assert_eq!(de(Differences::default()), Difference::Aucune);
        assert_eq!(
            de(Differences::profondes(HashMap::new(), None)),
            Difference::EnCours
        );
        let trop = Raison::TropDeFichiers;
        assert_eq!(
            de(Differences::profondes(HashMap::new(), Some(trop))),
            Difference::PasCompare(trop)
        );
    }
}
