//! Ce que lancent les actions qui ouvrent un programme.

use std::path::{Path, PathBuf};

use super::Action;
use crate::exterieur::Programme;

/// Le programme que lance `action`, avec sa cible, d'après les éléments `choisis` (chemin, et
/// vrai pour un dossier) dans le dossier courant `dossier`, s'il y en a un ; `None` pour une
/// action qui ne lance rien ou sans cible. Règles de cible (R61) :
/// - les assistants et le terminal : le dossier choisi, s'il est seul ; sinon le dossier courant ;
/// - VS Code : l'élément choisi, fichier ou dossier, s'il est seul ; sinon le dossier courant ;
/// - Propriétés : les éléments choisis ; sinon le dossier courant ;
/// - Ouvrir avec et la soundboard : le fichier choisi, s'il est seul ; sinon rien.
///
/// [`disponible`](super::disponible) suit ces règles : une ligne sans cible est éteinte, pas absente (R175).
pub fn programme_pour(
    action: Action,
    choisis: &[(PathBuf, bool)],
    dossier: Option<&Path>,
) -> Option<Programme> {
    let seul = match choisis {
        [seul] => Some(seul),
        _ => None,
    };
    let dossier_seul = seul.filter(|(_, est_dossier)| *est_dossier);
    let fichier_seul = seul.filter(|(_, est_dossier)| !*est_dossier);
    let ou_ici = |cible: Option<&(PathBuf, bool)>| {
        let cible = cible.map(|(chemin, _)| chemin.as_path());
        cible.or(dossier).map(Path::to_path_buf)
    };
    Some(match action {
        Action::ClaudeCode => Programme::ClaudeCode(ou_ici(dossier_seul)?),
        Action::Codex => Programme::Codex(ou_ici(dossier_seul)?),
        Action::Terminal => Programme::Terminal(ou_ici(dossier_seul)?),
        Action::VsCode => Programme::VsCode(ou_ici(seul)?),
        Action::Proprietes if choisis.is_empty() => {
            Programme::Proprietes(vec![dossier?.to_path_buf()])
        }
        Action::Proprietes => {
            Programme::Proprietes(choisis.iter().map(|(chemin, _)| chemin.clone()).collect())
        }
        Action::OuvrirAvec => Programme::OuvrirAvec(fichier_seul?.0.clone()),
        Action::AjouterALaSoundboard => Programme::Soundboard(fichier_seul?.0.clone()),
        _ => return None,
    })
}
