//! Ce qu'un hôte dit d'un élément.

use super::{CheminDistant, NomDistant, noms};
use crate::entree::{DateLocale, Entree, attr};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Genre {
    #[default]
    Fichier,
    Dossier,
    /// Un lien symbolique, où qu'il mène.
    Lien,
    /// Une prise, un tube, un périphérique : il se montre et ne se lit jamais (R2220).
    Special,
    /// L'hôte le nomme, et n'a rien pu en dire d'autre.
    Illisible,
}

/// L'état d'un élément, sans suivre un lien ; `None` : l'hôte ne le dit pas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Etat {
    pub genre: Genre,
    pub taille: u64,
    /// Dernière modification, en secondes Unix UTC.
    pub modifie: Option<i64>,
    /// Les douze bits des droits, sans le genre : `0o644`.
    pub droits: Option<u32>,
    pub proprietaire: Option<u32>,
    pub groupe: Option<u32>,
}

/// Un élément d'un dossier listé.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntreeDistante {
    pub nom: NomDistant,
    pub etat: Etat,
    /// D'un lien, le genre de ce à quoi il mène ; `None` s'il est cassé, ou si l'élément n'est pas un lien.
    pub cible: Option<Genre>,
}

impl EntreeDistante {
    /// Un clic y entre : un dossier, ou un lien vers un dossier.
    pub fn est_dossier(&self) -> bool {
        self.etat.genre == Genre::Dossier || self.cible == Some(Genre::Dossier)
    }

    /// L'élément tel qu'une liste le montre ; `locale` donne la date d'un nombre de millisecondes Unix UTC.
    pub fn en_liste(self, locale: impl Fn(i64) -> DateLocale) -> Entree {
        let date = self.etat.modifie.map(|s| s.saturating_mul(1000));
        let est_dossier = self.est_dossier();
        let bits = [
            (est_dossier, attr::DOSSIER),
            (self.nom.est_cache(), attr::CACHE),
            (self.etat.genre == Genre::Lien, attr::POINT_ANALYSE),
        ];
        let bits = bits.into_iter().filter(|(vrai, _)| *vrai);
        Entree {
            nom: noms::en_liste(&self.nom),
            est_dossier,
            // Celle d'un dossier n'est pas celle de son contenu ; celle d'un lien, la longueur de sa cible.
            taille: match self.etat.genre {
                Genre::Fichier => self.etat.taille,
                _ => 0,
            },
            modifie_ms: date.unwrap_or_default(),
            modifie: date.map_or_else(DateLocale::default, locale),
            attributs: bits.fold(0, |tous, (_, bit)| tous | bit),
            ailleurs: Some(Box::new(self)),
            ..Entree::default()
        }
    }
}

/// Un fichier tel qu'on l'a vu : avant de l'effacer ou de le remplacer, on revérifie que c'est toujours lui.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Original {
    pub chemin: CheminDistant,
    pub taille: u64,
    pub modifie: Option<i64>,
}

impl Original {
    /// Le fichier `chemin`, dans l'état qu'on vient d'en voir.
    pub fn de(chemin: CheminDistant, etat: &Etat) -> Self {
        Self {
            chemin,
            taille: etat.taille,
            modifie: etat.modifie,
        }
    }

    pub fn est_encore(&self, etat: &Etat) -> bool {
        etat.genre == Genre::Fichier && (etat.taille, etat.modifie) == (self.taille, self.modifie)
    }
}

/// La place du volume qui porte un dossier, en octets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Place {
    pub libre: u64,
    pub total: u64,
}

/// Ce qu'un fichier envoyé doit avoir à la fin ; `None` : au choix de l'hôte.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Voulu {
    /// En secondes Unix UTC.
    pub modifie: Option<i64>,
    pub droits: Option<u32>,
}
