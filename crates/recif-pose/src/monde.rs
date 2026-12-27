//! Le vrai monde du veilleur : les processus de Windows et l'instance de Récif.

use std::cell::RefCell;
use std::io;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use recif_sys::instance;
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SHUTTINGDOWN};

pub use crate::processus::{Enfant, Processus};
use crate::veilleur::Monde;

/// La seule option qu'un Récif comprend avant tout le reste : il sort aussitôt, content. Une version qui ne la connaît pas
/// sort en erreur, sans rien ouvrir.
pub const SAIT_POSER: &str = "--sait-poser";
/// Posée dans l'environnement du Récif que le veilleur lance : il ne recommence pas l'échange aussitôt.
pub const APRES_POSE: &str = "RECIF_APRES_POSE";
/// Le temps laissé à un programme pour montrer qu'il démarre, antivirus compris.
const DEMARRAGE: Duration = Duration::from_secs(30);
/// Le temps laissé au Récif qui a lancé le veilleur pour finir : il écrit ce qu'il retient.
const FIN: Duration = Duration::from_secs(10 * 60);

/// Comment Récif revient.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Comment {
    #[default]
    EnFond,
    /// Avec les fenêtres de sa session.
    Ouvert,
}

impl Comment {
    fn arguments(self) -> &'static str {
        match self {
            Self::EnFond => "--fond",
            Self::Ouvert => "",
        }
    }
}

pub struct Windows<'a> {
    /// Le nom de l'instance à arrêter.
    pub instance: String,
    /// Le Récif qui a lancé ce veilleur : il s'arrête de lui-même, on l'attend.
    pub partant: Option<Processus>,
    pub comment: Comment,
    pub dire: &'a dyn Fn(&str),
    enfants: RefCell<Vec<Enfant>>,
}

impl<'a> Windows<'a> {
    pub fn nouveau(
        instance: String,
        partant: Option<Processus>,
        comment: Comment,
        dire: &'a dyn Fn(&str),
    ) -> Self {
        Self {
            instance,
            partant,
            comment,
            dire,
            enfants: RefCell::default(),
        }
    }
}

/// Vrai si ce programme arrive jusqu'à son `main` et comprend le veilleur.
pub fn sait_demarrer(exe: &Path) -> io::Result<bool> {
    let enfant = Enfant::lancer(exe, SAIT_POSER, (APRES_POSE, "1"))?;
    match enfant.fini(DEMARRAGE) {
        Some(code) => Ok(code == 0),
        None => {
            enfant.tuer();
            Err(io::ErrorKind::TimedOut.into())
        }
    }
}

impl Monde for Windows<'_> {
    fn arreter(&self) -> Result<(), String> {
        if let Some(partant) = self.partant {
            let debut = Instant::now();
            while partant.vit() {
                if debut.elapsed() > FIN {
                    return Err("il tourne encore".into());
                }
                thread::sleep(Duration::from_millis(30));
            }
            // Il a laissé la place à la mise à jour ; un autre, non.
            return if self.est_libre() {
                Ok(())
            } else {
                Err("un autre s'est ouvert entre-temps".into())
            };
        }
        let annoncer = || self.dire("Récif finit une opération en cours : l'échange attend sa fin");
        instance::arreter(&self.instance, &annoncer)
            .map(|_| ())
            .map_err(|erreur| erreur.to_string())
    }

    fn est_libre(&self) -> bool {
        !instance::tourne(&self.instance)
    }

    fn sait_demarrer(&self, exe: &Path) -> io::Result<bool> {
        sait_demarrer(exe)
    }

    fn lancer(&self, exe: &Path) -> io::Result<Processus> {
        let enfant = Enfant::lancer(exe, self.comment.arguments(), (APRES_POSE, "1"))?;
        let qui = enfant.qui;
        self.enfants.borrow_mut().push(enfant);
        Ok(qui)
    }

    fn fini(&self, qui: Processus) -> Option<u32> {
        let enfants = self.enfants.borrow();
        match enfants.iter().find(|enfant| enfant.qui == qui) {
            Some(enfant) => enfant.fini(Duration::ZERO),
            // Un Récif que l'utilisateur a ouvert : son code ne se lit plus. Dans le doute il s'est bien arrêté ; s'il tombe
            // encore, ses chutes se compteront.
            None => (!qui.vit()).then_some(0),
        }
    }

    fn tuer(&self, qui: Processus) {
        if let Some(enfant) = self
            .enfants
            .borrow()
            .iter()
            .find(|enfant| enfant.qui == qui)
        {
            enfant.tuer();
        }
    }

    fn attendre(&self, temps: Duration) {
        thread::sleep(temps);
    }

    fn session_finit(&self) -> bool {
        // SAFETY: lecture sans argument.
        unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 }
    }

    fn dire(&self, texte: &str) {
        (self.dire)(texte);
    }
}
