//! `recents.json` : ce qui s'y lit se garde, et ce qui ne se lit pas se compte.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;

use super::{Recent, Recents};
use crate::pages::Constat;
use crate::session::CheminRetenu;
use crate::stockage::lire_octets;

/// Tout champ de plus la change : un Récif plus ancien ne le garderait pas, et ne doit pas réécrire le fichier.
const VERSION: u64 = 1;

/// L'historique lu, et ce qu'il faut savoir de son fichier.
#[derive(Debug)]
pub struct Lecture {
    pub recents: Recents,
    pub constat: Constat,
}

/// Lit `chemin`, sans y toucher.
pub fn lire(chemin: &Path) -> Lecture {
    let (recents, constat) = match lire_octets(chemin) {
        Ok(Some(octets)) => analyser(&octets),
        Ok(None) => (Recents::default(), Constat::Bon),
        Err(e) => (Recents::default(), Constat::Illisible(e)),
    };
    Lecture { recents, constat }
}

#[derive(Deserialize)]
struct FichierLu {
    version: u64,
    #[serde(default)]
    elements: Value,
}

pub(super) fn analyser(octets: &[u8]) -> (Recents, Constat) {
    let Ok(fichier) = serde_json::from_slice::<FichierLu>(octets) else {
        return (Recents::default(), Constat::Abime);
    };
    let (recents, constat) = match fichier.elements {
        Value::Array(ecrits) => {
            let nombre = ecrits.len();
            let lus: Vec<_> = ecrits.into_iter().filter_map(lire_un_element).collect();
            let constat = match nombre - lus.len() {
                0 => Constat::Bon,
                pertes => Constat::Pertes(pertes),
            };
            (Recents::de(lus), constat)
        }
        _ => (Recents::default(), Constat::Abime),
    };
    if fichier.version > VERSION {
        return (recents, Constat::PlusRecent(fichier.version));
    }
    (recents, constat)
}

/// `None` s'il ne se lit pas, ou si son chemin est relatif.
fn lire_un_element(element: Value) -> Option<Recent> {
    let ecrit: ElementEcrit = serde_json::from_value(element).ok()?;
    let chemin = PathBuf::from(&ecrit.chemin);
    (chemin.is_absolute()).then(|| Recent::nouveau(chemin, ecrit.est_dossier, ecrit.ouvert_ms))
}

#[derive(Serialize, Deserialize)]
struct ElementEcrit {
    chemin: CheminRetenu,
    est_dossier: bool,
    ouvert_ms: i64,
}

#[derive(Serialize)]
struct FichierEcrit {
    version: u64,
    elements: Vec<ElementEcrit>,
}

/// Le contenu de `recents.json`.
impl Serialize for Recents {
    fn serialize<S: Serializer>(&self, sortie: S) -> Result<S::Ok, S::Error> {
        let elements = self.elements.iter().map(|e| ElementEcrit {
            chemin: e.chemin.as_path().into(),
            est_dossier: e.est_dossier,
            ouvert_ms: e.ouvert_ms,
        });
        FichierEcrit {
            version: VERSION,
            elements: elements.collect(),
        }
        .serialize(sortie)
    }
}
