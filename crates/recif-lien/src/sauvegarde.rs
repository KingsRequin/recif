//! Ce que nos clés étaient avant nous, dans un fichier JSON à côté de la porte.

use std::fs;
use std::io;
use std::path::Path;

use recif_core::stockage;
use serde::{Deserialize, Serialize};

use crate::cles::{Brut, Valeur};

const VERSION: u32 = 1;

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Sauvegarde {
    version: u32,
    pub valeurs: Vec<Sauvee>,
    /// Les clés qui n'existaient pas.
    pub cles_creees: Vec<String>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Sauvee {
    pub valeur: Valeur,
    pub avant: Avant,
    /// Ce que Récif a mis à la place, versions passées comprises : une mise à jour coupée laisse l'une ou l'autre.
    pub poses: Vec<Brut>,
}

/// Dit en toutes lettres : un champ perdu rend la sauvegarde abîmée, au lieu de passer pour une absence.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Avant {
    Absente,
    Presente(Brut),
}

impl From<Option<Brut>> for Avant {
    fn from(brut: Option<Brut>) -> Self {
        brut.map_or(Self::Absente, Self::Presente)
    }
}

impl Sauvegarde {
    pub fn nouvelle(valeurs: Vec<Sauvee>, cles_creees: Vec<String>) -> Self {
        Self {
            version: VERSION,
            valeurs,
            cles_creees,
        }
    }

    pub fn de(&self, valeur: &Valeur) -> Option<&Sauvee> {
        self.valeurs.iter().find(|sauvee| sauvee.valeur.est(valeur))
    }

    /// Écrite d'un bloc, puis relue.
    pub fn ecrire(&self, chemin: &Path) -> io::Result<()> {
        let json = serde_json::to_vec(self)?;
        stockage::ecrire_atomique(chemin, &json)?;
        if Fichier::lire(chemin)?.sauvegarde.as_ref() == Some(self) {
            Ok(())
        } else {
            Err(io::Error::other("la sauvegarde ne se relit pas"))
        }
    }
}

/// Le fichier tel qu'il est : absent, abîmé (des octets sans sauvegarde), ou bon.
pub(crate) struct Fichier {
    pub octets: Option<Vec<u8>>,
    pub sauvegarde: Option<Sauvegarde>,
}

impl Fichier {
    /// En erreur s'il est là sans se laisser lire : le croire absent perdrait ce qu'il garde.
    pub fn lire(chemin: &Path) -> io::Result<Self> {
        let octets = stockage::lire_octets(chemin)?;
        let sauvegarde = octets
            .as_deref()
            .and_then(|octets| serde_json::from_slice(octets).ok())
            .filter(|lue: &Sauvegarde| lue.version == VERSION);
        Ok(Self { octets, sauvegarde })
    }

    pub fn abime(&self) -> bool {
        self.octets.is_some() && self.sauvegarde.is_none()
    }
}

/// Remet le fichier comme il était, ou l'enlève.
pub(crate) fn remettre(chemin: &Path, octets: Option<&[u8]>) -> io::Result<()> {
    match octets {
        Some(octets) => stockage::ecrire_atomique(chemin, octets),
        None => match fs::remove_file(chemin) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            autre => autre,
        },
    }
}
