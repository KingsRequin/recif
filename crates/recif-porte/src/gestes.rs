//! Ce que la porte fait d'un dossier. Chaque geste rend vrai s'il a réussi ; un échec se dit dans une boîte.

use std::io;
use std::path::PathBuf;

use recif_core::assistants::Assistant;

use crate::ligne::Refus;
use crate::monde::Monde;

/// Ouvre cet assistant dans `dossier` (R1413).
pub fn ouvrir_l_assistant(
    monde: &dyn Monde,
    assistant: Assistant,
    dossier: Result<PathBuf, Refus>,
) -> bool {
    let present = |dossier: PathBuf| {
        let la = monde.est_un_dossier(&dossier);
        la.then_some(dossier).ok_or(Refus::PasUnDossier)
    };
    let nom = assistant.nom();
    let dossier = match dossier.and_then(present) {
        Ok(dossier) => dossier,
        Err(refus) => {
            monde.dire(&match refus {
                Refus::PasUnDossier => format!("{nom} ne s'ouvre que dans un dossier d'un disque ou du réseau, présent et accessible."),
                Refus::NomTrompeur => format!("{nom} ne s'ouvre pas ici : sur le chemin, le nom d'un dossier finit par une espace ou un point. Windows ne les lit pas, et un autre dossier s'ouvrirait. Renommer ce dossier suffit."),
            });
            return false;
        }
    };
    // Un choix qui ne se lit pas ne dispense de rien.
    let permissions = monde.permissions().unwrap_or_default();
    dire_l_echec(
        monde,
        &format!("{nom} ne s'est pas ouvert"),
        monde.ouvrir_l_assistant(assistant, permissions, &dossier),
    )
}

fn dire_l_echec(monde: &dyn Monde, quoi: &str, issue: io::Result<()>) -> bool {
    if let Err(erreur) = &issue {
        monde.dire(&format!("{quoi} : {erreur}"));
    }
    issue.is_ok()
}

#[cfg(test)]
mod tests {
    use recif_core::assistants::Permissions;

    use super::*;
    use crate::monde::faux::Faux;

    const LES_DEUX: [(Assistant, &str); 2] = [
        (Assistant::ClaudeCode, "claude"),
        (Assistant::Codex, "codex"),
    ];

    #[test]
    fn chaque_assistant_s_ouvre_dans_le_dossier() {
        for (assistant, nom) in LES_DEUX {
            let monde = Faux::avec(r"D:\Été ; a & b");
            let dossier = Ok(r"D:\Été ; a & b".into());
            assert!(ouvrir_l_assistant(&monde, assistant, dossier));
            assert_eq!(monde.faits.take(), [format!(r"{nom} D:\Été ; a & b")]);
        }
    }

    /// Récif fermé, la porte suit quand même le choix de la page de réglages.
    #[test]
    fn un_assistant_ne_part_sans_demande_que_si_c_est_choisi() {
        for (assistant, nom) in LES_DEUX {
            for (permissions, pannes, suffixe) in [
                (Permissions::Demandees, vec![], ""),
                (Permissions::SansDemande, vec![], " sans demande"),
                (Permissions::SansDemande, vec!["permissions"], ""),
            ] {
                let monde = Faux {
                    permissions,
                    pannes,
                    ..Faux::avec(r"C:\a")
                };
                assert!(ouvrir_l_assistant(&monde, assistant, Ok(r"C:\a".into())));
                assert_eq!(monde.faits.take(), [format!(r"{nom}{suffixe} C:\a")]);
            }
        }
    }

    #[test]
    fn un_echec_se_dit_une_fois() {
        for (assistant, nom) in LES_DEUX {
            let monde = Faux {
                pannes: vec![nom],
                ..Faux::avec(r"C:\a")
            };
            assert!(!ouvrir_l_assistant(&monde, assistant, Ok(r"C:\a".into())));
            let dits = monde.faits.take();
            assert_eq!(dits.len(), 2);
            assert_eq!(dits[0], format!(r"{nom} C:\a"));
            let debut = format!("boîte : {} ne s'est pas ouvert", assistant.nom());
            assert!(dits[1].starts_with(&debut) && dits[1].contains("en panne"));
        }
    }

    #[test]
    fn sans_dossier_rien_ne_se_lance() {
        let monde = Faux::avec(r"C:\a");
        for (assistant, _) in LES_DEUX {
            // Une demande qui n'en est pas un, un dossier parti, un fichier.
            let parti = Ok(PathBuf::from(r"C:\parti"));
            for (dossier, raison) in [
                (Err(Refus::PasUnDossier), "présent et accessible"),
                (parti, "présent et accessible"),
                (Err(Refus::NomTrompeur), "une espace ou un point"),
            ] {
                assert!(!ouvrir_l_assistant(&monde, assistant, dossier));
                let dits = monde.faits.take();
                assert_eq!(dits.len(), 1);
                let debut = format!("boîte : {} ne s'ouvre", assistant.nom());
                assert!(
                    dits[0].starts_with(&debut) && dits[0].contains(raison),
                    "{dits:?}"
                );
            }
        }
    }
}
