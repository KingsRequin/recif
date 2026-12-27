//! L'état d'un conteneur, et ce que son statut en dit de plus : « Up 12 hours (healthy) », « Exited (137) 3 weeks ago ».
//!
//! Ces formes sont celles de `State.String`, chez Docker (`daemon/container/state.go`), et ses durées celles de
//! `units.HumanDuration` : en anglais, quelle que soit la langue du serveur.

/// Celui que donne `.State` : une liste fermée.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EtatDuConteneur {
    JamaisDemarre,
    EnMarche,
    EnPause,
    /// Il finit, et Docker le relance, encore et encore.
    EnBoucle,
    EnSuppression,
    Arrete,
    /// Docker n'a pas réussi à le supprimer.
    Mort,
    /// Un mot que Récif ne connaît pas : rien ne se fait de lui.
    Inconnu,
}

impl EtatDuConteneur {
    pub(super) fn lire(mot: &str) -> Self {
        match mot {
            "created" => Self::JamaisDemarre,
            "running" => Self::EnMarche,
            "paused" => Self::EnPause,
            "restarting" => Self::EnBoucle,
            "removing" => Self::EnSuppression,
            "exited" => Self::Arrete,
            "dead" => Self::Mort,
            _ => Self::Inconnu,
        }
    }

    /// Il a de quoi s'arrêter.
    pub fn tourne(self) -> bool {
        matches!(self, Self::EnMarche | Self::EnPause | Self::EnBoucle)
    }

    /// Il n'attend que de démarrer.
    pub fn se_demarre(self) -> bool {
        matches!(self, Self::Arrete | Self::JamaisDemarre)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sante {
    /// Ses premiers contrôles sont en cours.
    Demarre,
    Bonne,
    Mauvaise,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Unite {
    Secondes,
    Minutes,
    Heures,
    Jours,
    Semaines,
    Mois,
    Ans,
}

/// Une durée arrondie par Docker ; zéro seconde : moins d'une.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Depuis {
    pub nombre: u32,
    pub unite: Unite,
}

impl Depuis {
    fn lire(texte: &str) -> Option<Self> {
        let (nombre, unite) = match texte {
            "Less than a second" => (0, Unite::Secondes),
            "About a minute" => (1, Unite::Minutes),
            "About an hour" => (1, Unite::Heures),
            _ => {
                let (nombre, unite) = texte.split_once(' ')?;
                let unite = match unite {
                    "second" | "seconds" => Unite::Secondes,
                    "minutes" => Unite::Minutes,
                    "hours" => Unite::Heures,
                    "days" => Unite::Jours,
                    "weeks" => Unite::Semaines,
                    "months" => Unite::Mois,
                    "years" => Unite::Ans,
                    _ => return None,
                };
                let chiffres = nombre.bytes().all(|o| o.is_ascii_digit());
                (chiffres.then(|| nombre.parse().ok())??, unite)
            }
        };
        Some(Self { nombre, unite })
    }
}

/// Ce que dit le statut en plus de l'état ; rien, si sa forme n'est pas connue ou ne va pas avec lui.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Details {
    pub depuis: Option<Depuis>,
    pub code: Option<i64>,
    pub sante: Option<Sante>,
}

impl Details {
    pub fn lire(etat: EtatDuConteneur, statut: &str) -> Self {
        let lus = match etat {
            EtatDuConteneur::EnMarche | EtatDuConteneur::EnPause => en_marche(etat, statut),
            EtatDuConteneur::EnBoucle => finie(statut, "Restarting ("),
            EtatDuConteneur::Arrete => finie(statut, "Exited ("),
            _ => None,
        };
        lus.unwrap_or_default()
    }
}

/// « Up 3 days », suivi ou non de la santé, ou de la pause.
fn en_marche(etat: EtatDuConteneur, statut: &str) -> Option<Details> {
    let reste = statut.strip_prefix("Up ")?;
    let (duree, sante) = match reste.split_once(" (") {
        None => (reste, None),
        Some((duree, fin)) => {
            let sante = match fin {
                "healthy)" => Some(Sante::Bonne),
                "unhealthy)" => Some(Sante::Mauvaise),
                "health: starting)" => Some(Sante::Demarre),
                "Paused)" if etat == EtatDuConteneur::EnPause => None,
                _ => return None,
            };
            (duree, sante)
        }
    };
    Some(Details {
        depuis: Some(Depuis::lire(duree)?),
        code: None,
        sante,
    })
}

/// « Exited (1) 5 seconds ago ».
fn finie(statut: &str, debut: &str) -> Option<Details> {
    let (code, duree) = statut.strip_prefix(debut)?.split_once(") ")?;
    Some(Details {
        depuis: Some(Depuis::lire(duree.strip_suffix(" ago")?)?),
        code: Some(code.parse().ok()?),
        sante: None,
    })
}
