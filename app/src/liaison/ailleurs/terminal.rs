//! Un terminal, Claude Code ou Codex chez un serveur : une fenêtre de Windows Terminal connectée par le `ssh.exe` de Windows,
//! à côté de la session par laquelle Récif lit ses dossiers.

use std::sync::Arc;

use recif_core::assistants::Assistants;
use recif_core::disposition::Cote;
use recif_core::distant::commande::CommandeDeTerminal;
use recif_core::distant::{Ailleurs, Hote};

use crate::actions::Action;
use crate::choix;
use crate::exterieur::{Issue, Programme};
use crate::incidents::sur_la_boucle;
use crate::liaison::docker::refus_du_projet;
use crate::liaison::recents::issue_de;
use crate::liaison::{Liaison, agir};
use crate::panneau::Panneau;

const PAS_SUR_UN_TELEPHONE: &str = "Pas de terminal sur un téléphone";
/// Le dossier de départ d'un serveur ne se sait qu'une fois connecté.
const DOSSIER_INCONNU: &str = "Connecte-toi d'abord à ce serveur";
/// Ses conteneurs n'ont pas de dossier ; un projet, si.
const CHOISIS_UN_PROJET: &str = "Choisis d'abord un projet";

/// Pourquoi ni terminal ni assistant ne s'ouvre où est ce panneau ; vide s'ils s'ouvrent, et sur ce PC.
pub(in crate::liaison) fn refus_du_terminal(panneau: &Panneau) -> &'static str {
    match panneau.ailleurs() {
        None => "",
        Some(Ailleurs::QuelTelephone) => PAS_SUR_UN_TELEPHONE,
        Some(Ailleurs::Docker(_)) => {
            (panneau.projet_choisi()).map_or(CHOISIS_UN_PROJET, refus_du_projet)
        }
        Some(ailleurs) => match (ailleurs.hote(), ailleurs.dossier()) {
            (Some(Hote::Telephone(_)), _) => PAS_SUR_UN_TELEPHONE,
            (Some(Hote::Multimedia(_)), _) => "Pas de terminal sur un serveur multimédia",
            (_, None) => DOSSIER_INCONNU,
            (_, Some(_)) => "",
        },
    }
}

pub(in crate::liaison) fn chez_un_serveur(panneau: &Panneau) -> bool {
    let hote = panneau.ailleurs().and_then(Ailleurs::hote);
    matches!(hote, Some(Hote::Serveur(_)))
}

/// Les assistants qui se proposent où est ce panneau.
pub(in crate::liaison) fn assistants_de(panneau: &Panneau) -> Assistants {
    match chez_un_serveur(panneau) {
        true => choix::assistants_d_un_serveur(),
        false => choix::assistants(),
    }
}

impl Liaison {
    /// Le programme de `action` chez ce serveur, dans le dossier choisi s'il est seul, sinon dans celui qui se montre : la
    /// même règle que sur ce PC (`programme_pour`) ; devant ses conteneurs, dans celui du projet choisi.
    pub(in crate::liaison) fn lancer_chez_le_serveur(&mut self, action: Action) {
        let projet = self.nav.panneau().dossier_du_projet().map(Ailleurs::from);
        let choisi = projet.or_else(|| self.lieu_choisi()?.ailleurs);
        let ici = self.nav.panneau().ailleurs().cloned();
        let Some(Ailleurs::Dossier(lieu)) = choisi.or(ici) else {
            return;
        };
        let Hote::Serveur(alias) = lieu.hote else {
            return;
        };
        let quoi = match action {
            Action::ClaudeCode => CommandeDeTerminal::Claude(lieu.chemin),
            Action::Codex => CommandeDeTerminal::Codex(lieu.chemin),
            Action::Terminal => CommandeDeTerminal::Shell(lieu.chemin),
            _ => return,
        };
        self.lancer_programme(Programme::Distant { alias, quoi });
    }

    /// La connexion seule, dans un terminal : OpenSSH y montre l'empreinte d'un serveur inconnu et demande s'il est le bon
    /// (R2206). Récif n'écrit rien à la place de l'utilisateur.
    pub(super) fn ouvrir_la_connexion(&mut self) {
        let hote = self.nav.panneau().ailleurs().and_then(Ailleurs::hote);
        let Some(Hote::Serveur(alias)) = hote else {
            return;
        };
        let quoi = CommandeDeTerminal::Connexion;
        let quoi = Programme::Distant { alias, quoi };
        let (numero, generation) = (self.numero, self.nav.panneau().generation);
        let ouvert = move |()| {
            sur_la_boucle(
                || "le terminal ouvert",
                move || agir(numero, move |l| l.terminal_ouvert(generation)),
            );
        };
        let issue = Issue {
            reussie: Some(Arc::new(ouvert)),
            ..issue_de(numero, &quoi, false)
        };
        self.lancer_avec(quoi, issue);
    }

    fn terminal_ouvert(&mut self, generation: u64) {
        for cote in Cote::TOUS {
            if let Some(rangee) = self.nav.rangee_mut(cote) {
                rangee.panneau_mut().terminal_ouvert(generation);
            }
        }
        self.montrer_les_panneaux();
    }
}
