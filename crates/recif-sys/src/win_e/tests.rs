//! Aucun de ces essais ne pose de vrai crochet ni n'envoie de touche. Seul `reel` le ferait : il est ignoré, et
//! demande en plus un accord écrit.

mod fil;
mod juger;
mod rappel;
mod reel;
mod regles;
mod sans_trace;
mod seule;
mod suite;

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Mutex};

use super::Numero;
use super::boucle::{Minuterie, Signal};
use super::juger::Modificateurs;
use super::rappel::{Brut, E, Systeme};

pub(super) const RIEN: Modificateurs = Modificateurs {
    windows: false,
    ctrl: false,
    maj: false,
    alt: false,
    e: false,
};
pub(super) const WIN: Modificateurs = Modificateurs {
    windows: true,
    ..RIEN
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fait {
    Pose,
    Retrait,
    Neutre,
    Poste(Signal),
    Arme(Minuterie, u32),
    Desarme(Minuterie),
    /// Notés par les essais qui regardent l'ordre.
    Demande(Numero),
    Explorateur,
}

/// Partagé avec la demande et l'Explorateur d'un essai, qui vivent ailleurs.
pub(super) type Journal = Arc<Mutex<Vec<Fait>>>;

/// Un clavier inventé, qui note ce qu'on lui demande.
pub(super) struct Faux {
    pub(super) faits: Journal,
    pub(super) tenues: Cell<Modificateurs>,
    pub(super) exe: Cell<&'static str>,
    pub(super) lectures_de_l_exe: Cell<u32>,
    pub(super) heure: Cell<u32>,
    /// La file est pleine.
    pub(super) poste_echoue: Cell<bool>,
    /// Windows refuse le crochet.
    pub(super) pose_echoue: Cell<bool>,
    /// Windows refuse les minuteries.
    pub(super) armer_echoue: Cell<bool>,
    /// Ce qui était dans la file à la fin de l'écoute.
    pub(super) restants: RefCell<VecDeque<Signal>>,
    /// La prochaine lecture des touches panique.
    pub(super) panique: Cell<bool>,
    pub(super) pose: Cell<bool>,
}

impl Faux {
    pub(super) fn nouveau() -> Self {
        Self {
            faits: Journal::default(),
            tenues: Cell::new(RIEN),
            exe: Cell::new(r"C:\Windows\explorer.exe"),
            lectures_de_l_exe: Cell::new(0),
            heure: Cell::new(50_000),
            poste_echoue: Cell::new(false),
            pose_echoue: Cell::new(false),
            armer_echoue: Cell::new(false),
            restants: RefCell::default(),
            panique: Cell::new(false),
            pose: Cell::new(false),
        }
    }

    fn noter(&self, fait: Fait) {
        self.faits.lock().unwrap().push(fait);
    }

    /// Ce qui a été noté depuis le dernier appel.
    pub(super) fn faits(&self) -> Vec<Fait> {
        std::mem::take(&mut self.faits.lock().unwrap())
    }

    pub(super) fn appui(&self) -> Brut {
        self.brut(E, false)
    }

    pub(super) fn relachement(&self) -> Brut {
        self.brut(E, true)
    }

    pub(super) fn brut(&self, touche: u32, relachement: bool) -> Brut {
        Brut {
            touche,
            relachement,
            simule: false,
            heure: self.heure.get(),
        }
    }
}

impl Systeme for Faux {
    fn poser(&self) -> io::Result<()> {
        if self.pose_echoue.get() {
            return Err(io::Error::other("crochet refusé"));
        }
        assert!(!self.pose.replace(true), "deux crochets à la fois");
        self.noter(Fait::Pose);
        Ok(())
    }

    fn retirer(&self) {
        if self.pose.take() {
            self.noter(Fait::Retrait);
        }
    }

    fn restant(&self) -> Option<Signal> {
        self.restants.borrow_mut().pop_front()
    }

    fn envoyer_la_touche_neutre(&self) {
        self.noter(Fait::Neutre);
    }

    fn tenues(&self) -> Modificateurs {
        assert!(!self.panique.take(), "bogue 8a17");
        self.tenues.get()
    }

    fn exe_de_devant(&self, place: &mut [u16]) -> usize {
        self.lectures_de_l_exe.set(self.lectures_de_l_exe.get() + 1);
        let mut longueur = 0;
        for (case, unite) in place.iter_mut().zip(self.exe.get().encode_utf16()) {
            *case = unite;
            longueur += 1;
        }
        longueur
    }

    fn maintenant(&self) -> u32 {
        self.heure.get()
    }

    fn poster(&self, signal: Signal) -> bool {
        if self.poste_echoue.get() {
            return false;
        }
        self.noter(Fait::Poste(signal));
        true
    }

    fn armer(&self, minuterie: Minuterie, ms: u32) -> bool {
        if self.armer_echoue.get() {
            return false;
        }
        self.noter(Fait::Arme(minuterie, ms));
        true
    }

    fn desarmer(&self, minuterie: Minuterie) {
        self.noter(Fait::Desarme(minuterie));
    }
}
