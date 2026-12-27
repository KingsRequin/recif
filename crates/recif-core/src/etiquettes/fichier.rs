//! `etiquettes.json` : ce qui s'y lit se garde, et ce qui ne se lit pas se compte.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;

use super::{Couleur, Etiquette, Etiquettes, Identite, Place};
use crate::pages::Constat;
use crate::session::CheminRetenu;
use crate::stockage::lire_octets;

/// Tout champ de plus la change : un Récif plus ancien ne le garderait pas, et ne doit pas réécrire le fichier.
const VERSION: u64 = 1;

/// Les étiquettes lues, et ce qu'il faut savoir de leur fichier.
#[derive(Debug)]
pub struct Lecture {
    pub etiquettes: Etiquettes,
    pub constat: Constat,
}

/// Lit `chemin`, sans y toucher.
pub fn lire(chemin: &Path) -> Lecture {
    let (etiquettes, constat) = match lire_octets(chemin) {
        Ok(Some(octets)) => analyser(&octets),
        Ok(None) => (Etiquettes::default(), Constat::Bon),
        Err(e) => (Etiquettes::default(), Constat::Illisible(e)),
    };
    Lecture {
        etiquettes,
        constat,
    }
}

#[derive(Deserialize)]
struct FichierLu {
    version: u64,
    #[serde(default)]
    etiquettes: Value,
}

pub(super) fn analyser(octets: &[u8]) -> (Etiquettes, Constat) {
    let Ok(fichier) = serde_json::from_slice::<FichierLu>(octets) else {
        return (Etiquettes::default(), Constat::Abime);
    };
    let (etiquettes, constat) = match fichier.etiquettes {
        Value::Array(ecrites) => {
            let nombre = ecrites.len();
            let toutes: Vec<_> = ecrites.into_iter().filter_map(lire_une).collect();
            let constat = match nombre - toutes.len() {
                0 => Constat::Bon,
                pertes => Constat::Pertes(pertes),
            };
            (Etiquettes { toutes }, constat)
        }
        _ => (Etiquettes::default(), Constat::Abime),
    };
    if fichier.version > VERSION {
        return (etiquettes, Constat::PlusRecent(fichier.version));
    }
    (etiquettes, constat)
}

/// `None` si elle ne se lit pas, ou si son chemin est relatif.
fn lire_une(ecrite: Value) -> Option<Etiquette> {
    let ecrite: EtiquetteEcrite = serde_json::from_value(ecrite).ok()?;
    let identite = match ecrite.numero {
        Some(texte) => Some(lire_l_identite(&texte)?),
        None => None,
    };
    let chemin = PathBuf::from(&ecrite.chemin);
    Some(Etiquette {
        couleur: Couleur::de(&ecrite.couleur)?,
        identite,
        chemin: Some(chemin).filter(|chemin| chemin.is_absolute())?,
        creation: ecrite.creation,
        vue_le: ecrite.vue_le,
        place: Place::du_nom(ecrite.place.as_deref())?,
        venue_de: Vec::new(),
    })
}

/// Un numéro de 128 bits ne tient pas dans un nombre de JSON.
fn ecrire_l_identite((volume, numero): Identite) -> String {
    format!("{volume:x}:{numero:x}")
}

fn lire_l_identite(texte: &str) -> Option<Identite> {
    let (volume, numero) = texte.split_once(':')?;
    let volume = u64::from_str_radix(volume, 16).ok()?;
    Some((volume, u128::from_str_radix(numero, 16).ok()?))
}

impl Place {
    fn nom(self) -> Option<&'static str> {
        match self {
            Self::Vue => None,
            Self::Donnee => Some("donnee"),
            Self::Autre => Some("autre"),
            Self::Prise => Some("prise"),
        }
    }

    fn du_nom(nom: Option<&str>) -> Option<Self> {
        let toutes = [Self::Vue, Self::Donnee, Self::Autre, Self::Prise];
        toutes.into_iter().find(|celle| celle.nom() == nom)
    }
}

#[derive(Serialize, Deserialize)]
struct EtiquetteEcrite {
    couleur: String,
    chemin: CheminRetenu,
    /// Le volume et le numéro, en hexadécimal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    numero: Option<String>,
    creation: u64,
    vue_le: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    place: Option<String>,
}

#[derive(Serialize)]
struct FichierEcrit {
    version: u64,
    etiquettes: Vec<EtiquetteEcrite>,
}

/// Le contenu de `etiquettes.json`.
impl Serialize for Etiquettes {
    fn serialize<S: Serializer>(&self, sortie: S) -> Result<S::Ok, S::Error> {
        let etiquettes = self.toutes.iter().map(|e| EtiquetteEcrite {
            couleur: e.couleur.nom().to_owned(),
            chemin: e.chemin.as_path().into(),
            numero: e.identite.map(ecrire_l_identite),
            creation: e.creation,
            vue_le: e.vue_le,
            place: e.place.nom().map(str::to_owned),
        });
        FichierEcrit {
            version: VERSION,
            etiquettes: etiquettes.collect(),
        }
        .serialize(sortie)
    }
}
