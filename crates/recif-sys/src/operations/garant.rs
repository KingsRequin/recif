//! Le fichier qui reste quand son double part : il doit être encore là, le même.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use recif_core::chemin::CleDeChemin;
use recif_core::etiquettes::Identite;

use crate::contenu;

/// Un fichier gardé, tel qu'il a été relu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Garant {
    pub chemin: PathBuf,
    pub identite: Identite,
    pub taille: u64,
    /// Sa dernière modification, en `FILETIME`.
    pub modifie: u64,
    /// Son dernier changement, même quand un programme a remis la date de modification.
    pub change: u64,
}

impl Garant {
    /// Vrai s'il est encore là, sans avoir changé.
    pub(super) fn tient(&self) -> bool {
        contenu::etat(&self.chemin).is_ok_and(|etat| {
            etat.identite == Some(self.identite)
                && etat.taille == self.taille
                && etat.modifie == self.modifie
                && etat.change == self.change
        })
    }
}

/// Le garant de chaque fichier qui part. Partagés : il peut y en avoir des milliers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Garants(Arc<HashMap<CleDeChemin, Arc<Garant>>>);

impl Garants {
    /// Vrai si `chemin` a le sien.
    pub fn repondent_de(&self, chemin: &Path) -> bool {
        self.0.contains_key(&CleDeChemin::de(chemin))
    }

    /// Vrai si l'opération n'efface pas des doublons.
    pub(super) fn est_vide(&self) -> bool {
        self.0.is_empty()
    }

    /// Celui de `chemin`, tel qu'il a été demandé.
    pub(super) fn de(&self, chemin: &Path) -> Option<&Garant> {
        self.0.get(&CleDeChemin::de(chemin)).map(|garant| &**garant)
    }
}

impl FromIterator<(PathBuf, Arc<Garant>)> for Garants {
    fn from_iter<T: IntoIterator<Item = (PathBuf, Arc<Garant>)>>(paires: T) -> Self {
        let paires = paires.into_iter();
        Self(Arc::new(
            paires
                .map(|(c, garant)| (CleDeChemin::de(c), garant))
                .collect(),
        ))
    }
}
