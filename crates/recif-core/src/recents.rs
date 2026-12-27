//! L'historique de Récif (R1406) : les fichiers qu'il a ouverts et les dossiers où l'on s'est arrêté. Des
//! chemins et des heures, rien d'autre : il ne lit aucun disque, et l'heure lui vient de l'appelant. En sortir
//! un élément ne touche jamais à l'élément lui-même.

use std::cmp::Reverse;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::chemin::CleDeChemin;
use crate::noms_suivis::Deplacements;

mod fichier;

pub use fichier::{Lecture, lire};

/// Au-delà, le plus ancien fichier s'en va.
pub const FICHIERS_MAX: usize = 200;
/// Au-delà, le plus ancien dossier s'en va.
pub const DOSSIERS_MAX: usize = 100;

/// Un élément, et la dernière fois qu'il a servi.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recent {
    pub chemin: PathBuf,
    pub est_dossier: bool,
    /// En millisecondes Unix UTC.
    pub ouvert_ms: i64,
    /// Son rang parmi toutes les ouvertures, de la première à la dernière : un renommage n'y change rien.
    rang: u64,
}

impl Recent {
    pub fn nouveau(chemin: impl Into<PathBuf>, est_dossier: bool, ouvert_ms: i64) -> Self {
        Self {
            chemin: chemin.into(),
            est_dossier,
            ouvert_ms,
            rang: 0,
        }
    }

    fn cle(&self) -> CleDeChemin {
        CleDeChemin::de(&self.chemin)
    }
}

/// Dans l'ordre où ils ont servi, le dernier en tête : leurs heures ne le disent pas toujours, l'horloge du PC peut
/// reculer. Un chemin n'y est qu'une fois, quelle que soit sa casse.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Recents {
    /// Du plus grand rang au plus petit.
    elements: Vec<Recent>,
    /// Le rang de la prochaine ouverture.
    prochain: u64,
    /// Combien de fois tout a été effacé : ce qui est né avant n'y revient plus.
    effacements: u64,
}

/// Ce que [`Recents::retirer`] a retiré, à redonner à [`Recents::rendre`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Retrait {
    retires: Vec<Recent>,
    effacements: u64,
}

impl Retrait {
    pub fn combien(&self) -> usize {
        self.retires.len()
    }
}

impl Recents {
    /// L'historique de ces éléments, le dernier à avoir servi en tête.
    pub fn de(mut elements: Vec<Recent>) -> Self {
        for (rang, element) in (0..).zip(elements.iter_mut().rev()) {
            element.rang = rang;
        }
        let mut recents = Self {
            prochain: elements.len() as u64,
            elements,
            effacements: 0,
        };
        recents.ranger();
        recents
    }

    pub fn elements(&self) -> &[Recent] {
        &self.elements
    }

    pub fn est_vide(&self) -> bool {
        self.elements.is_empty()
    }

    /// Cet élément vient de servir, à cet `instant` (millisecondes Unix UTC) : il passe en tête.
    pub fn noter(&mut self, chemin: &Path, est_dossier: bool, instant: i64) {
        let cle = CleDeChemin::de(chemin);
        self.elements.retain(|e| e.cle() != cle);
        let neuf = Recent {
            rang: self.prochain,
            ..Recent::nouveau(chemin, est_dossier, instant)
        };
        self.prochain += 1;
        self.elements.insert(0, neuf);
        self.plafonner();
    }

    /// Retire ces lignes ; `None` si aucune n'y est.
    pub fn retirer(&mut self, chemins: &[PathBuf]) -> Option<Retrait> {
        let cles: HashSet<_> = chemins.iter().map(CleDeChemin::de).collect();
        let sort = |e: &mut Recent| cles.contains(&e.cle());
        let retires: Vec<_> = self.elements.extract_if(.., sort).collect();
        (!retires.is_empty()).then_some(Retrait {
            retires,
            effacements: self.effacements,
        })
    }

    /// Défait un retrait : chaque ligne revient à sa place, sauf celle dont l'élément a servi depuis. Faux si
    /// aucune n'est revenue, comme après un effacement.
    pub fn rendre(&mut self, retrait: Retrait) -> bool {
        if retrait.effacements != self.effacements {
            return false;
        }
        let actuels = self.elements.clone();
        let presents: HashSet<_> = actuels.iter().map(Recent::cle).collect();
        let rendus = retrait.retires.into_iter();
        (self.elements).extend(rendus.filter(|e| !presents.contains(&e.cle())));
        self.elements.sort_by_key(|e| Reverse(e.rang));
        self.plafonner();
        self.elements != actuels
    }

    pub fn effacer_tout(&mut self) {
        self.elements.clear();
        self.effacements += 1;
    }

    /// Combien de fois tout a été effacé, depuis la lecture du fichier.
    pub fn effacements(&self) -> u64 {
        self.effacements
    }

    /// Récif a renommé ou déplacé des éléments (R234) : ceux d'ici, et ce qu'ils contiennent, suivent. Vrai si
    /// l'un d'eux a changé.
    pub fn suivre(&mut self, suivis: &Deplacements) -> bool {
        let mut change = false;
        for element in &mut self.elements {
            if let Some(chemin) = suivis.suivre_d_un_bloc(&element.chemin) {
                element.chemin = chemin;
                change = true;
            }
        }
        if change {
            self.ranger();
        }
        change
    }

    /// Un seul élément par chemin, le plus récent, et pas plus qu'il n'en faut.
    fn ranger(&mut self) {
        let mut vus = HashSet::new();
        self.elements.retain(|e| vus.insert(e.cle()));
        self.plafonner();
    }

    fn plafonner(&mut self) {
        let (mut fichiers, mut dossiers) = (0, 0);
        self.elements.retain(|e| {
            let (nombre, max) = match e.est_dossier {
                true => (&mut dossiers, DOSSIERS_MAX),
                false => (&mut fichiers, FICHIERS_MAX),
            };
            *nombre += 1;
            *nombre <= max
        });
    }
}

#[cfg(test)]
mod tests;
