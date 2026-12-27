//! La corbeille d'un scénario (`corbeille`) : inventée, rangée dans le dossier d'essai.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use recif_core::corbeille::Fiche;
use recif_sys::corbeille::Racine;
use serde::Deserialize;

use super::Scenario;
use crate::exterieur::FausseCorbeille;
use crate::rendu::essai::DATE_FIXE;

/// Le dossier d'essai où se rangent les corbeilles, une par volume.
const OU: &str = ".corbeille";

/// Un élément jeté : le chemin d'où il vient, « / » permis et final pour un dossier.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JeteDuRendu {
    origine: String,
    #[serde(default)]
    octets: u64,
    /// Jeté tant de minutes avant la date fixe.
    #[serde(default)]
    minutes: i64,
    /// Un média du scénario, dont il prend le contenu.
    media: Option<PathBuf>,
}

impl JeteDuRendu {
    /// Le volume d'où il vient : « C:\ ».
    fn volume(&self) -> Result<PathBuf, String> {
        let lettre = self
            .origine
            .get(..3)
            .filter(|l| l.ends_with([':', '/', '\\']));
        let lettre = lettre.filter(|l| l.as_bytes()[1] == b':');
        let lettre = lettre.ok_or_else(|| {
            let origine = &self.origine;
            format!("corbeille : « {origine} » : un chemin complet (C:/…) est attendu")
        })?;
        Ok(lettre.replace('/', "\\").into())
    }

    fn jeter(
        &self,
        fausse: &FausseCorbeille,
        racine: &Racine,
        dossier: &Path,
    ) -> io::Result<PathBuf> {
        let chemin = self.origine.trim_end_matches('/').replace('/', "\\");
        let date = DATE_FIXE.as_millis() as i64 - self.minutes * 60_000;
        let fiche = Fiche {
            origine: chemin.into(),
            supprime_ms: date,
            taille: self.octets,
        };
        fausse.jeter(racine, &fiche, |ou| match &self.media {
            _ if self.origine.ends_with('/') => fs::create_dir(ou),
            Some(media) => fs::copy(dossier.join(media), ou).map(drop),
            None => File::create(ou)?.set_len(self.octets),
        })
    }
}

impl Scenario {
    /// Remplit `fausse` de ce que le scénario a jeté.
    pub fn remplir_la_corbeille(
        &self,
        dossier: &Path,
        fausse: &FausseCorbeille,
    ) -> Result<(), String> {
        let mut racines = BTreeMap::new();
        let erreur = |e: io::Error| format!("corbeille : {e}");
        for jete in &self.corbeille {
            let volume = jete.volume()?;
            if !racines.contains_key(&volume) {
                let ou = dossier.join(OU).join(racines.len().to_string());
                let racine = fausse.poser_un_disque(&volume, &ou).map_err(erreur)?;
                racines.insert(volume.clone(), racine);
            }
            (jete.jeter(fausse, &racines[&volume], dossier)).map_err(erreur)?;
        }
        for (rang, volume) in self.corbeilles_muettes.iter().enumerate() {
            let volume = PathBuf::from(volume.replace('/', "\\"));
            let ou = dossier.join(OU).join(format!("muette-{rang}"));
            fausse.poser_un_disque(&volume, &ou).map_err(erreur)?;
            fausse.se_taire(&volume);
        }
        Ok(())
    }

    pub(super) fn verifier_la_corbeille(&self) -> Result<(), String> {
        (self.corbeille.iter()).try_for_each(|jete| jete.volume().map(drop))
    }
}
