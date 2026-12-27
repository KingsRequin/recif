//! Les assistants que Récif ouvre dans un dossier : Claude Code et Codex. Partout où l'un se propose, l'autre aussi.

use crate::raccourcis::Commande;

/// L'ordre est celui des menus et des boutons.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Assistant {
    ClaudeCode,
    Codex,
}

impl Assistant {
    pub const TOUS: [Self; 2] = [Self::ClaudeCode, Self::Codex];

    pub const fn nom(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
        }
    }

    /// Le libellé de son entrée. L'appli de bureau de Codex pose la sienne au clic droit de Windows, au libellé
    /// anglais : les deux ne se confondent pas.
    pub const fn titre(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Ouvrir dans Claude Code",
            Self::Codex => "Ouvrir dans Codex",
        }
    }
}

/// Comment un assistant s'ouvre sur ce PC. Chez un serveur, il demande toujours.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Permissions {
    /// Il demande avant de modifier ou de lancer quoi que ce soit.
    #[default]
    Demandees,
    /// Il ne demande rien : l'utilisateur l'a choisi (R3022).
    SansDemande,
}

/// Un oui ou un non par assistant : lesquels sont voulus, installés, ou montrés.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Assistants {
    pub claude_code: bool,
    pub codex: bool,
}

impl Assistants {
    pub const TOUS: Self = Self {
        claude_code: true,
        codex: true,
    };
    const COMMANDES: [Commande; 2] = [Commande::Assistant1, Commande::Assistant2];
    pub const AUCUN: Self = Self {
        claude_code: false,
        codex: false,
    };

    pub const fn a(self, assistant: Assistant) -> bool {
        match assistant {
            Assistant::ClaudeCode => self.claude_code,
            Assistant::Codex => self.codex,
        }
    }

    pub const fn avec(mut self, assistant: Assistant, oui: bool) -> Self {
        match assistant {
            Assistant::ClaudeCode => self.claude_code = oui,
            Assistant::Codex => self.codex = oui,
        }
        self
    }

    /// Ceux qui sont dans les deux.
    pub const fn et(self, autres: Self) -> Self {
        Self {
            claude_code: self.claude_code && autres.claude_code,
            codex: self.codex && autres.codex,
        }
    }

    /// Celui qu'ouvre `commande`, quand ceux-ci se montrent : « Premier assistant » le premier, « Second assistant »
    /// l'autre (R2823).
    pub fn par(self, commande: Commande) -> Option<Assistant> {
        let rang = Self::COMMANDES.iter().position(|c| *c == commande)?;
        let mut montres = Assistant::TOUS.into_iter().filter(|a| self.a(*a));
        montres.nth(rang)
    }

    /// La commande qui ouvre cet assistant ; aucune s'il ne se montre pas.
    pub fn commande(self, assistant: Assistant) -> Option<Commande> {
        let mut commandes = Self::COMMANDES.into_iter();
        commandes.find(|commande| self.par(*commande) == Some(assistant))
    }
}

/// Le départ : tout est allumé.
impl Default for Assistants {
    fn default() -> Self {
        Self::TOUS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_premiere_commande_ouvre_le_premier_montre_et_la_seconde_l_autre() {
        use Assistant::{ClaudeCode, Codex};
        let seul = |assistant| Assistants::AUCUN.avec(assistant, true);
        for (montres, premier, second) in [
            (Assistants::TOUS, Some(ClaudeCode), Some(Codex)),
            (seul(ClaudeCode), Some(ClaudeCode), None),
            (seul(Codex), Some(Codex), None),
            (Assistants::AUCUN, None, None),
        ] {
            assert_eq!(montres.par(Commande::Assistant1), premier, "{montres:?}");
            assert_eq!(montres.par(Commande::Assistant2), second, "{montres:?}");
            assert_eq!(montres.par(Commande::Actualiser), None);
        }
        let tous = Assistants::TOUS;
        assert_eq!(tous.commande(ClaudeCode), Some(Commande::Assistant1));
        assert_eq!(tous.commande(Codex), Some(Commande::Assistant2));
        assert_eq!(seul(Codex).commande(Codex), Some(Commande::Assistant1));
        assert_eq!(seul(Codex).commande(ClaudeCode), None);
    }

    #[test]
    fn un_assistant_se_montre_s_il_est_voulu_et_installe() {
        let voulus = Assistants::TOUS;
        let installes = Assistants::TOUS.avec(Assistant::Codex, false);
        assert_eq!(voulus.et(installes), installes);
        assert_eq!(Assistants::AUCUN.et(installes), Assistants::AUCUN);
    }
}
