//! Les médias d'un scénario (R288) : de vrais fichiers copiés dans le dossier d'essai, pour que
//! l'aperçu ait quelque chose à lire. Format :
//!
//! ```toml
//! medias = [
//!   { nom = "photo.jpg", source = "medias/photo.jpg" },  # relative au dossier du scénario
//!   { nom = "Textes/notes.txt", source = 'D:\essais\notes.txt' },  # ou absolue
//!   { nom = "recif.exe", source = "@recif" },              # l'exe qui rend
//!   { nom = "Récif.lnk", raccourci = "recif.exe" },  # un raccourci vers un élément de l'essai
//!   { nom = "secret.exe", source = "@recif", cache = true },  # caché, comme par l'explorateur
//! ]
//! ```
//!
//! Les médias d'essai versionnés sont dans `outils/rendus/medias/` (`fabriquer.py`).

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::scenario::relatif;

/// La source qui désigne l'exe qui rend.
const RECIF: &str = "@recif";

/// Un média tel qu'il s'écrit dans le scénario.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MediaLu {
    /// Où il va, relatif au dossier d'essai.
    nom: String,
    /// D'où il vient : relative au dossier du scénario, absolue, ou `@recif`.
    source: Option<String>,
    /// Ou la cible du raccourci à créer, relative au dossier d'essai, qu'elle existe ou non.
    raccourci: Option<String>,
    /// La copie porte l'attribut « caché ».
    #[serde(default)]
    cache: bool,
}

/// D'où vient un média.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origine {
    /// La copie de ce fichier (absolu).
    Copie(PathBuf),
    /// La même, cachée.
    CopieCachee(PathBuf),
    /// Un raccourci vers cet élément (relatif au dossier d'essai).
    Raccourci(PathBuf),
}

/// Un média à mettre dans le dossier d'essai : où il va (relatif à ce dossier) et d'où il vient.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Media {
    pub chemin: PathBuf,
    pub origine: Origine,
}

/// Les médias `lus`, leurs sources relatives prises au dossier `dossier_du_scenario`. Une
/// source introuvable refuse le scénario : l'erreur la nomme.
pub fn resoudre(lus: &[MediaLu], dossier_du_scenario: &Path) -> Result<Vec<Media>, String> {
    lus.iter()
        .map(|lu| {
            let chemin = relatif(&lu.nom).ok_or_else(|| {
                format!(
                    "média « {} » : un chemin relatif au dossier d'essai est attendu",
                    lu.nom
                )
            })?;
            let source = match (&lu.source, &lu.raccourci) {
                (Some(source), None) => source,
                (None, Some(cible)) if !lu.cache => {
                    let cible = relatif(cible).ok_or_else(|| {
                        format!(
                            "média « {} » : la cible d'un raccourci est relative au dossier d'essai",
                            lu.nom
                        )
                    })?;
                    return Ok(Media {
                        chemin: chemin.to_path_buf(),
                        origine: Origine::Raccourci(cible.to_path_buf()),
                    });
                }
                _ => {
                    return Err(format!(
                        "média « {} » : « source » (cachée ou non) ou « raccourci », l'un des deux",
                        lu.nom
                    ));
                }
            };
            let fichier = if source == RECIF {
                std::env::current_exe()
                    .map_err(|e| format!("média « {} » : exe du rendu introuvable ({e})", lu.nom))?
            } else {
                dossier_du_scenario.join(source)
            };
            if !fichier.is_file() {
                return Err(format!(
                    "média « {} » : source « {} » introuvable ({})",
                    lu.nom,
                    source,
                    fichier.display()
                ));
            }
            Ok(Media {
                chemin: chemin.to_path_buf(),
                origine: if lu.cache {
                    Origine::CopieCachee(fichier)
                } else {
                    Origine::Copie(fichier)
                },
            })
        })
        .collect()
}
