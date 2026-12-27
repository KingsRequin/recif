//! Les conteneurs d'un serveur : aucune action de fichier ne les vise.

use super::*;
use crate::actions::Montre;
use crate::actions::fiche::Reponse;

#[test]
fn chaque_action_de_fichier_est_refusee_devant_les_conteneurs() {
    let programmes = [Action::ClaudeCode, Action::Codex, Action::Terminal];
    for refus_du_terminal in ["", "Choisis un projet"] {
        // Même un choix resté d'une autre liste n'y change rien.
        for choisis in [0, 1, 3] {
            let c = Contexte {
                choisis,
                peut_coller: true,
                annulable: Some("la copie de 3 éléments".into()),
                en_face: true,
                loin_du_dossier: true,
                archives: true,
                montre: Montre::Docker,
                refus_du_terminal,
                ..Contexte::default()
            };
            for action in TOUTES {
                if programmes.contains(&action) && refus_du_terminal.is_empty() {
                    assert!(disponible(action, &c), "{action:?}");
                    continue;
                }
                let Reponse::Refusee(raison) = c.reponse(action) else {
                    panic!("{action:?} n'est pas refusée");
                };
                assert!(!raison.is_empty() && !raison.ends_with('.'), "{action:?}");
                assert!(!disponible(action, &c), "{action:?}");
            }
            for cible in [CibleMenu::Lignes, CibleMenu::Fond] {
                assert!(lignes_du_menu(cible, &c).is_empty(), "{cible:?}");
            }
        }
    }
    let en_face = Contexte {
        choisis: 1,
        montre_en_face: Montre::Docker,
        ..Contexte::default()
    };
    for action in [Action::CopierEnFace, Action::DeplacerEnFace] {
        assert!(!disponible(action, &en_face), "{action:?}");
        assert!(!ligne(action, &en_face).pourquoi.is_empty(), "{action:?}");
    }
}
