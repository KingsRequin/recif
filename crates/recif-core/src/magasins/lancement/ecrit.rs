//! Un [`Lancement`] dans un fichier de Récif. Le relire repasse par la vérification de chaque identifiant.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::*;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(in super::super) enum LancementEcrit {
    Steam(String),
    Epic {
        espace: String,
        article: String,
        application: String,
    },
    Xbox {
        famille: String,
        application: String,
    },
    Gog(String),
    Galaxy {
        client: String,
        jeu: String,
    },
    Ea(String),
    Ubisoft(String),
}

impl From<&Lancement> for LancementEcrit {
    fn from(lancement: &Lancement) -> Self {
        // Ces chemins ont été lus d'un texte : rien ne s'y perd.
        let texte = |chemin: &Path| chemin.to_string_lossy().into_owned();
        match lancement {
            Lancement::Steam(jeu) => Self::Steam(jeu.to_string()),
            Lancement::Epic(article) => Self::Epic {
                espace: article.espace.clone(),
                article: article.article.clone(),
                application: article.application.clone(),
            },
            Lancement::Xbox(logiciel) => Self::Xbox {
                famille: logiciel.famille.clone(),
                application: logiciel.application.clone(),
            },
            Lancement::Gog(ProgrammeGog(programme)) => Self::Gog(texte(programme)),
            Lancement::Galaxy(galaxy) => Self::Galaxy {
                client: texte(&galaxy.client),
                jeu: galaxy.jeu.to_string(),
            },
            Lancement::Ea(contenu) => Self::Ea(contenu.to_string()),
            Lancement::Ubisoft(jeu) => Self::Ubisoft(jeu.to_string()),
        }
    }
}

impl LancementEcrit {
    /// Le lancement du jeu de ce dossier ; `None` si quoi que ce soit y est douteux.
    pub(in super::super) fn lire(&self, dossier: &Path) -> Option<Lancement> {
        Some(match self {
            Self::Steam(jeu) => Lancement::Steam(NumeroSteam::lire(jeu)?),
            Self::Epic {
                espace,
                article,
                application,
            } => Lancement::Epic(ArticleEpic::lire(espace, article, application)?),
            Self::Xbox {
                famille,
                application,
            } => Lancement::Xbox(LogicielXbox::de_la_famille(famille, application)?),
            Self::Gog(programme) => Lancement::Gog(ProgrammeGog::lire(programme, dossier)?),
            Self::Galaxy { client, jeu } => {
                let jeu = Numero::lire(jeu)?;
                Lancement::Galaxy(Galaxy::lire(client, jeu, dossier.to_str()?)?)
            }
            Self::Ea(contenu) => Lancement::Ea(ContenuEa::lire(contenu)?),
            Self::Ubisoft(jeu) => Lancement::Ubisoft(Numero::lire(jeu)?),
        })
    }
}
