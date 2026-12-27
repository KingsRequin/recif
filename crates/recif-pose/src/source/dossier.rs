//! Une fausse Release dans un dossier (`outils/essai-maj/signer.py`), pour les essais et la répétition générale : une version
//! publiée n'en veut pas.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::PathBuf;

use super::{MANIFESTE, Offre, Panne, SIGNATURE, Source, en_signature};
use crate::cles::PUBLIE;
use crate::manifeste::{Fichier, Version};

pub struct Dossier(PathBuf);

impl Dossier {
    /// `None` dans une version publiée.
    pub fn nouveau(dossier: PathBuf) -> Option<Self> {
        (!PUBLIE).then_some(Self(dossier))
    }

    /// Pour vérifier une Release, jamais pour en poser une ([`crate::relecture`]).
    pub(crate) fn a_relire(dossier: PathBuf) -> Self {
        Self(dossier)
    }
}

impl Source for Dossier {
    fn derniere(&self, actuelle: Version) -> Result<Option<Offre>, Panne> {
        #[derive(serde::Deserialize)]
        struct Etiquette {
            version: Version,
        }
        let manifeste = fs::read(self.0.join(MANIFESTE))?;
        let lue: Result<Etiquette, _> = serde_json::from_slice(&manifeste);
        let etiquette = lue
            .map_err(|erreur| Panne::Reseau(erreur.to_string()))?
            .version;
        if etiquette <= actuelle {
            return Ok(None);
        }
        let signature = en_signature(fs::read(self.0.join(SIGNATURE))?)?;
        Ok(Some(Offre {
            etiquette,
            manifeste,
            signature,
        }))
    }

    fn prendre(&self, _: Version, quoi: &Fichier, vers: &mut dyn Write) -> Result<(), Panne> {
        let mut fichier = File::open(self.0.join(quoi.envoye()))?;
        io::copy(&mut fichier, vers)?;
        Ok(())
    }
}
