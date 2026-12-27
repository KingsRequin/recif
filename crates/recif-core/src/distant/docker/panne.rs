//! Pourquoi Docker n'a pas répondu, ou a refusé : une liste fermée. Ce qu'il a écrit sert à reconnaître une cause, et ne sort
//! pas d'ici (R2575).

use std::fmt;

use crate::distant::Panne;
use crate::distant::commande::{SANS_SUDO, SUDO_REFUSE};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PanneDocker {
    /// Avant Docker : la connexion au serveur, ou l'arrêt demandé.
    Lieu(Panne),
    /// Aucun programme `docker` dans le PATH du compte.
    Absent,
    /// Installé, mais son service ne répond pas.
    Eteint,
    /// Le compte n'a pas le droit de lui parler, et `sudo` n'y change rien ou n'est pas là.
    Refuse,
    /// De même, et `sudo -n` veut un mot de passe, ou refuse ce compte (R2568).
    SudoRefuse,
    /// Une réponse mal faite, trop longue, ou un programme qui ne comprend pas la demande.
    Illisible,
    /// Le conteneur n'est plus là.
    Disparu,
    PortPris,
    /// L'action est partie, et n'est pas finie dans le délai (R2572).
    TropLong,
    /// L'action est partie, et rien ne dit si elle est faite : la connexion s'est coupée, ou la liste ne se relit plus. Ni « fait », ni
    /// « échoué » : la liste est à relire avant de recommencer (R2590).
    Incertaine,
    /// Le projet n'a plus les conteneurs que la question a montrés, ou l'un d'eux, dit déjà arrêté, tourne : rien n'est parti
    /// (R2592).
    AChange,
    /// Un refus sans cause connue.
    Autre,
}

impl From<Panne> for PanneDocker {
    fn from(panne: Panne) -> Self {
        Self::Lieu(panne)
    }
}

impl PanneDocker {
    /// Vrai s'il faut relire la liste pour savoir : l'appli dit comment, avec la touche en cours.
    pub fn a_relire(self) -> bool {
        matches!(self, Self::TropLong | Self::Incertaine | Self::AChange)
    }

    /// Ce que l'utilisateur en lit.
    pub fn phrase(self) -> &'static str {
        match self {
            Self::Lieu(panne) => panne.phrase(),
            Self::Absent => {
                "Docker n'est pas installé sur ce serveur, ou ce compte ne le trouve pas."
            }
            Self::Eteint => "Docker ne tourne pas sur ce serveur.",
            Self::Refuse => "Docker refuse ce compte.",
            Self::SudoRefuse => "Docker refuse ce compte, et sudo demande un mot de passe.",
            Self::Illisible => "Docker a donné une réponse que Récif ne comprend pas.",
            Self::Disparu => "Ce conteneur n'existe plus.",
            Self::PortPris => "Un port de ce conteneur est déjà pris sur ce serveur.",
            Self::TropLong => "Toujours en cours.",
            Self::Incertaine => "Récif ne sait pas si c'est fait.",
            Self::AChange => "Ce projet a changé entre-temps : rien n'est fait.",
            Self::Autre => "Docker a refusé.",
        }
    }

    /// La cause d'une commande finie par `code`, qui n'est pas zéro. `plaintes` : toute sa sortie d'erreur, où `sudo` et `ssh.exe`
    /// écrivent aussi. Ce que `sudo` a répondu se lit dans nos marques, jamais dans ses phrases, qui suivent la langue du
    /// compte ; Docker, lui, n'écrit qu'en anglais (R2588).
    pub fn d_une_commande(code: u32, plaintes: &str) -> Self {
        // Chacune par toutes ces phrases, sur une même ligne ; selon la version de Docker.
        const CAUSES: [(&[&str], PanneDocker); 11] = [
            (
                &["permission denied while trying to connect to the docker"],
                PanneDocker::Refuse,
            ),
            (
                &["cannot connect to the docker daemon"],
                PanneDocker::Eteint,
            ),
            (
                &["failed to connect to the docker api at "],
                PanneDocker::Eteint,
            ),
            (&["no such container: "], PanneDocker::Disparu),
            (&["port is already allocated"], PanneDocker::PortPris),
            (&["bind: address already in use"], PanneDocker::PortPris),
            (
                &["failed to bind host port", "address already in use"],
                PanneDocker::PortPris,
            ),
            (&["failed to parse template: "], PanneDocker::Illisible),
            (&["failed to execute template: "], PanneDocker::Illisible),
            (&["template parsing error: "], PanneDocker::Illisible),
            (&["template: :"], PanneDocker::Illisible),
        ];
        let lignes = || plaintes.lines().map(str::trim);
        for (marque, panne) in [(SUDO_REFUSE, Self::SudoRefuse), (SANS_SUDO, Self::Refuse)] {
            if lignes().any(|ligne| ligne == marque) {
                return panne;
            }
        }
        for (phrases, panne) in CAUSES {
            let mut lignes = lignes().map(str::to_ascii_lowercase);
            if lignes.any(|ligne| phrases.iter().all(|phrase| ligne.contains(phrase))) {
                return panne;
            }
        }
        // 127 : `sh` n'a pas trouvé le programme.
        match code {
            127 => Self::Absent,
            _ => Self::Autre,
        }
    }
}

impl fmt::Display for PanneDocker {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.phrase())
    }
}

impl std::error::Error for PanneDocker {}
