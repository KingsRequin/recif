//! Le lot : ce qui part au rappel à la fin d'une fenêtre de regroupement.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;

use super::Changement;

/// Les changements d'une fenêtre de regroupement.
#[derive(Default)]
pub(super) struct Lot {
    /// Le dernier chemin réel du dossier, s'il a changé dans la fenêtre : il part en tête du
    /// lot, même quand tout est à relire (la relecture se fait au nouveau chemin).
    deplace: Option<PathBuf>,
    changements: Vec<Changement>,
    /// Un `ARelire` est arrivé : le détail ne sert plus.
    a_relire: bool,
    /// Pour chaque nom touché dans la fenêtre : son dernier changement est-il un `Modifie` ?
    dernier_est_modifie: HashMap<OsString, bool>,
}

impl Lot {
    /// Ajoute un changement ; un `Modifie` qui suit un `Modifie` du même nom, sans autre
    /// changement de ce nom entre les deux, est fusionné avec lui.
    pub(super) fn ajouter(&mut self, changement: Changement) {
        if let Changement::Deplace(chemin) = changement {
            self.deplace = Some(chemin);
            return;
        }
        if self.a_relire {
            return;
        }
        match &changement {
            Changement::ARelire => {
                *self = Self {
                    deplace: self.deplace.take(),
                    a_relire: true,
                    ..Self::default()
                };
                return;
            }
            Changement::Modifie(nom) => {
                if self.dernier_est_modifie.insert(nom.clone(), true) == Some(true) {
                    return;
                }
            }
            Changement::Ajoute(nom) | Changement::Supprime(nom) => {
                self.dernier_est_modifie.insert(nom.clone(), false);
            }
            Changement::Renomme { ancien, nouveau } => {
                self.dernier_est_modifie.insert(ancien.clone(), false);
                self.dernier_est_modifie.insert(nouveau.clone(), false);
            }
            // Mis de côté plus haut.
            Changement::Deplace(_) => return,
        }
        self.changements.push(changement);
    }

    pub(super) fn est_vide(&self) -> bool {
        self.deplace.is_none() && !self.a_relire && self.changements.is_empty()
    }

    /// Vide le lot et rend son contenu : le déplacement d'abord, s'il y en a un, puis
    /// `ARelire` seul si un `ARelire` est arrivé, sinon les changements.
    pub(super) fn prendre(&mut self) -> Vec<Changement> {
        let lot = std::mem::take(self);
        let mut sortie: Vec<Changement> =
            lot.deplace.map(Changement::Deplace).into_iter().collect();
        if lot.a_relire {
            sortie.push(Changement::ARelire);
        } else {
            sortie.extend(lot.changements);
        }
        sortie
    }
}
