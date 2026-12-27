//! Où tout se passe. Ce paquet ne devine aucun dossier : l'appli, ou un essai, les donne.

use std::path::PathBuf;

use crate::cles::Cle;
use crate::disque::{NEUF, a_cote};
use crate::manifeste::{EXE, LECTEUR, Version};

/// La version d'avant, gardée à côté ; c'est elle qui fait l'échange (R3004).
const PRECEDENT: &str = ".precedent";
/// Ce qui vient avec Récif sans vivre à côté de lui : la porte, la DLL du menu… (R3010).
const COMPAGNONS: &str = "compagnons";

/// Les fichiers que Récif retient, à mettre de côté pendant l'échange (R3012).
#[derive(Clone, Debug)]
pub struct Etats {
    pub dossier: PathBuf,
    pub noms: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Lieux {
    /// Le dossier de `recif.exe`.
    pub programme: PathBuf,
    /// Celui de la mise à jour : ce qui se télécharge, et où en est l'échange.
    pub maj: PathBuf,
    pub etats: Option<Etats>,
    /// Le dossier de la porte, qui rend les dossiers à l'Explorateur pendant l'échange (R3011).
    pub porte: Option<PathBuf>,
    /// Les clés qu'on croit.
    pub cles: Vec<Cle>,
    /// La version de ce programme-ci.
    pub actuelle: Version,
}

impl Lieux {
    pub fn exe(&self) -> PathBuf {
        self.programme.join(EXE)
    }

    pub fn precedent(&self) -> PathBuf {
        a_cote(&self.exe(), PRECEDENT)
    }

    pub(crate) fn neuf(&self) -> PathBuf {
        a_cote(&self.exe(), NEUF)
    }

    /// Où trouver ce que la version `version` a apporté d'autre que `recif.exe` et le lecteur vidéo.
    pub fn compagnons(&self, version: Version) -> PathBuf {
        self.tous_les_compagnons().join(version.to_string())
    }

    pub(crate) fn tous_les_compagnons(&self) -> PathBuf {
        self.programme.join(COMPAGNONS)
    }

    /// La place de ce fichier d'une version, `recif.exe` excepté. Il s'y ajoute, sans jamais en remplacer un autre.
    pub(crate) fn place(&self, nom: &str, version: Version) -> PathBuf {
        if nom.starts_with(LECTEUR) {
            self.programme.join(nom)
        } else {
            self.compagnons(version).join(nom)
        }
    }

    /// Ce qu'on a téléchargé de cette version.
    pub fn telechargee(&self, version: Version) -> PathBuf {
        self.maj.join(version.to_string())
    }

    pub(crate) fn journal(&self) -> PathBuf {
        self.maj.join("pose.json")
    }

    pub(crate) fn epreuve(&self) -> PathBuf {
        self.maj.join("epreuve.json")
    }

    pub(crate) fn vivante(&self) -> PathBuf {
        self.maj.join("je-vis.json")
    }

    pub(crate) fn refusees(&self) -> PathBuf {
        self.maj.join("refusees.json")
    }

    /// Les essais ratés de la version prête.
    pub(crate) fn essais(&self) -> PathBuf {
        self.maj.join("essais.json")
    }

    pub(crate) fn avis(&self) -> PathBuf {
        self.maj.join("avis.json")
    }

    /// Les fichiers d'état d'avant l'échange.
    pub(crate) fn etat_garde(&self) -> PathBuf {
        self.maj.join("etat")
    }
}
