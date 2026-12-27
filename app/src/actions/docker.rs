//! Ce que devient chaque action devant les conteneurs d'un serveur : ni un projet ni un conteneur n'est un fichier, et
//! aucun geste de fichier ne les vise. Seuls le terminal et les assistants y ont un sens, dans le dossier du projet choisi.

use super::ailleurs::SANS_MENU_DE_WINDOWS;
use super::fiche::Reponse;
use super::{Action, Contexte};

pub(super) const PAS_UN_FICHIER: &str = "Un conteneur n'est pas un fichier";
pub const PAS_DE_DEPOT: &str = "Rien ne se dépose chez les conteneurs";

/// Une action ajoutée y est refusée tant que personne n'en décide autrement.
pub(super) fn sur_les_conteneurs(action: Action, c: &Contexte) -> Reponse {
    match action {
        Action::ClaudeCode | Action::Codex | Action::Terminal if c.refus_du_terminal.is_empty() => {
            Reponse::CommeAilleurs
        }
        Action::ClaudeCode | Action::Codex | Action::Terminal => {
            Reponse::Refusee(c.refus_du_terminal)
        }
        Action::Coller | Action::NouveauDossier | Action::NouveauFichier => {
            Reponse::Refusee(PAS_DE_DEPOT)
        }
        Action::PlusDOptions => Reponse::Refusee(SANS_MENU_DE_WINDOWS),
        _ => Reponse::Refusee(PAS_UN_FICHIER),
    }
}
