//! Les verbes du menu de Windows que Récif fait lui-même.

use super::ligne::pourquoi;
use super::{Action, Contexte, disponible, ligne};

/// L'action de Récif qui répond au verbe `verbe` du menu de Windows, s'il est de ceux que Récif
/// fait lui-même (R59) : renommer, supprimer (pour de bon si Maj était tenue, après la boîte de
/// confirmation), couper, copier, coller. `None` pour les autres, que Windows exécute.
///
/// D'une page, Windows en laisse davantage (`menu_windows::repris`). « Déplacer vers » y répond comme
/// « Déplacer en face », qui s'y refuse : nulle part ailleurs il n'arrive ici.
pub fn action_du_verbe(verbe: &str, maj: bool) -> Option<Action> {
    Some(match verbe.to_lowercase().as_str() {
        "rename" | "windows.rename" => Action::Renommer,
        "delete" | "windows.delete" if maj => Action::SupprimerDefinitivement,
        "windows.permanentdelete" => Action::SupprimerDefinitivement,
        "delete" | "windows.delete" | "windows.recycle" => Action::Supprimer,
        "moveto" | "windows.moveto" => Action::DeplacerEnFace,
        "cut" | "windows.cut" => Action::Couper,
        "copy" => Action::Copier,
        "paste" => Action::Coller,
        _ => return None,
    })
}

/// Pourquoi Récif ne peut pas faire ici `action`, reprise d'un verbe du menu de Windows (R192) :
/// l'avis à dire ; `None` s'il le peut. Windows a montré le verbe, Récif l'a pris : il ne le
/// laisse pas sans un mot.
pub fn verbe_impossible(action: Action, c: &Contexte) -> Option<String> {
    if disponible(action, c) {
        return None;
    }
    let raison = pourquoi(action, c);
    if !raison.is_empty() {
        return Some(format!("{raison}."));
    }
    Some(match action {
        Action::Coller => "Rien à coller : le presse-papiers ne porte pas de fichiers.".into(),
        _ if c.choisis == 0 => format!("« {} » : rien n'est choisi.", ligne(action, c).libelle),
        _ => format!("« {} » n'est pas possible ici.", ligne(action, c).libelle),
    })
}
