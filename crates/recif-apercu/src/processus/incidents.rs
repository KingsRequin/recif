//! Ce qui arrive à un processus de l'aperçu sans que celui-ci puisse le dire, pour le journal
//! (R435) : avec sa cause, jamais le nom du fichier.

use std::fmt::{self, Display};
use std::io;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

/// Écrit une ligne au journal, sans faire attendre.
pub type Noter = Box<dyn Fn(&str) + Send + Sync>;

pub(crate) enum Incident {
    /// Il n'a pas pu naître.
    SansLancement(io::Error),
    /// Il est tombé pendant une demande ; son code de fin, s'il a fini.
    Chute(io::Error, Option<u32>),
    /// Il a été trouvé fini, sans demande en cours.
    ChuteAuRepos(Option<u32>),
    /// Il n'a pas répondu dans ce délai.
    SansReponse(Duration),
}

impl fmt::Display for Incident {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let code = |f: &mut fmt::Formatter<'_>, code: &Option<u32>| match code {
            Some(code) => write!(f, "code de fin {code:#010X}"),
            None => f.write_str("sans code de fin"),
        };
        match self {
            Self::SansLancement(erreur) => write!(f, "lancement raté ({erreur})"),
            Self::Chute(erreur, fin) => {
                f.write_str("tombé pendant une demande (")?;
                match erreur.kind() {
                    // Ceux-là viennent de notre lecture, pas de Windows : rien à traduire.
                    io::ErrorKind::UnexpectedEof => f.write_str("sortie fermée, ")?,
                    io::ErrorKind::InvalidData => f.write_str("réponse fausse, ")?,
                    _ => write!(f, "{erreur}, ")?,
                }
                code(f, fin)?;
                f.write_str(")")
            }
            Self::ChuteAuRepos(fin) => {
                f.write_str("tombé au repos (")?;
                code(f, fin)?;
                f.write_str(")")
            }
            Self::SansReponse(delai) => {
                write!(f, "sans réponse en {} s, tué", delai.as_secs_f32())
            }
        }
    }
}

/// Note les incidents ; le même, répété sans une réponse entre-temps, ne s'écrit qu'une fois.
pub(crate) struct Carnet {
    /// Le processus dont il parle.
    nom: &'static str,
    noter: Noter,
    dernier: Mutex<Option<String>>,
}

impl Carnet {
    pub fn nouveau(nom: &'static str, noter: Noter) -> Self {
        Self {
            nom,
            noter,
            dernier: Mutex::default(),
        }
    }

    pub fn noter(&self, incident: impl Display) {
        let texte = format!("{} : {incident}", self.nom);
        let avant = self.retenir(Some(texte.clone()));
        if avant.as_ref() != Some(&texte) {
            (self.noter)(&texte);
        }
    }

    /// Un processus a répondu : l'incident suivant sera une nouvelle.
    pub fn repondu(&self) {
        self.retenir(None);
    }

    fn retenir(&self, texte: Option<String>) -> Option<String> {
        let mut dernier = self.dernier.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::replace(&mut dernier, texte)
    }
}
