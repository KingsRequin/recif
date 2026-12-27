//! Quels chemins de même taille sont le même fichier (R1724).

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::path::PathBuf;

use recif_core::doublons::Exemplaire;
use recif_core::etiquettes::Identite;
use recif_sys::contenu::Etat;
use recif_sys::temps::date_locale;

use super::Sautes;

/// Un fichier, sous tous les noms trouvés.
#[derive(Debug)]
pub(super) struct Fichier {
    pub(super) chemins: Vec<PathBuf>,
    pub(super) etat: Etat,
    identite: Identite,
    /// Il n'était pas le même sous tous ses noms : il a changé entre deux regards.
    change: bool,
}

impl Fichier {
    pub(super) fn exemplaire(self) -> Exemplaire {
        Exemplaire {
            chemins: self.chemins,
            identite: self.identite,
            liens: self.etat.liens,
            // Un disque compte par blocs : jamais plus que ce que le fichier contient.
            place: self.etat.place.min(self.etat.taille),
            modifie: self.etat.modifie,
            change: self.etat.change,
            date: date_locale(self.etat.modifie).1,
        }
    }
}

/// Les fichiers d'une taille, dans l'ordre du parcours.
#[derive(Default)]
pub(super) struct Fichiers {
    fichiers: Vec<Fichier>,
    par_identite: HashMap<Identite, usize>,
}

impl Fichiers {
    /// Ajoute un chemin et ce que son disque en dit ; ce dont on ne saura pas si c'est un autre fichier se saute.
    pub(super) fn ajouter(&mut self, chemin: PathBuf, etat: Etat, sautes: &mut Sautes) {
        let Some(identite) = etat.identite.filter(|_| etat.numero_sur || etat.liens == 1) else {
            sautes.sans_numero += 1;
            return;
        };
        match self.par_identite.entry(identite) {
            Entry::Vacant(place) => {
                place.insert(self.fichiers.len());
                self.fichiers.push(Fichier {
                    chemins: vec![chemin],
                    etat,
                    identite,
                    change: false,
                });
            }
            Entry::Occupied(place) => {
                let fichier = &mut self.fichiers[*place.get()];
                fichier.chemins.push(chemin);
                fichier.change |= fichier.etat != etat;
            }
        }
    }

    /// Les fichiers sûrs d'être distincts, chacun sous tous ses noms.
    pub(super) fn finir(mut self, sautes: &mut Sautes) -> Vec<Fichier> {
        self.fichiers.retain(|fichier| {
            let (noms, etat) = (fichier.chemins.len(), &fichier.etat);
            if !etat.numero_sur && noms > 1 {
                sautes.sans_numero += noms;
                return false;
            }
            // Plus de noms qu'il n'en a : son numéro est passé à un autre entre deux regards.
            if fichier.change || noms > etat.liens as usize {
                sautes.changes += noms;
                return false;
            }
            true
        });
        self.fichiers
    }
}
