//! Les réglages d'un scénario qui se choisissent dans une liste.

use recif_core::assistants::Assistants;
use recif_lien::pose::Etat as EtatDuLien;
use serde::Deserialize;

use crate::ouvriers::recherche::Sans;

/// Le thème de l'interface (`Balise.sombre`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Sombre,
    Clair,
}

impl Theme {
    /// Le thème de ce nom (`sombre`, `clair`).
    pub fn nomme(nom: &str) -> Option<Self> {
        match nom {
            "sombre" => Some(Theme::Sombre),
            "clair" => Some(Theme::Clair),
            _ => None,
        }
    }

    pub fn nom(self) -> &'static str {
        match self {
            Theme::Sombre => "sombre",
            Theme::Clair => "clair",
        }
    }
}

/// Ce que font les opérations demandées pendant un rendu.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OperationsDuRendu {
    #[default]
    Simulees,
    /// Simulées, et jamais finies : ce que Récif dit pendant une opération.
    Retenues,
    Reelles,
}

/// L'état de l'interrupteur « Ouvrir les dossiers de Windows dans Récif ».
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lien {
    Eteint,
    Allume,
    EnPartie,
    SansPorte,
}

impl From<Lien> for EtatDuLien {
    fn from(lien: Lien) -> Self {
        match lien {
            Lien::Eteint => EtatDuLien::Eteint,
            Lien::Allume => EtatDuLien::Allume,
            Lien::EnPartie => EtatDuLien::EnPartie,
            Lien::SansPorte => EtatDuLien::SansPorte,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssistantDuRendu {
    ClaudeCode,
    Codex,
}

/// Tous, sauf si le scénario en nomme.
pub fn assistants(nommes: Option<&[AssistantDuRendu]>) -> Assistants {
    nommes.map_or(Assistants::TOUS, |nommes| Assistants {
        claude_code: nommes.contains(&AssistantDuRendu::ClaudeCode),
        codex: nommes.contains(&AssistantDuRendu::Codex),
    })
}

/// Pourquoi Everything ne répond pas à une recherche.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SansEverything {
    Arrete,
    /// Il n'est pas sur ce PC.
    PasInstalle,
    EnChargement,
    HorsIndex,
    Muet,
}

impl From<SansEverything> for Sans {
    fn from(sans: SansEverything) -> Self {
        match sans {
            SansEverything::Arrete => Sans::Arrete { installe: true },
            SansEverything::PasInstalle => Sans::Arrete { installe: false },
            SansEverything::EnChargement => Sans::EnChargement,
            SansEverything::HorsIndex => Sans::HorsIndex,
            SansEverything::Muet => Sans::Muet,
        }
    }
}
