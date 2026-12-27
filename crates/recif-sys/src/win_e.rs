//! Win+E ouvre Récif : un crochet clavier (`WH_KEYBOARD_LL`), posé par un fil à lui. Windows 11 26H2 confie
//! Win+E à l'Explorateur sans lire le registre (R1400) ; le crochet avale E avant lui.
//!
//! **Vie privée.** Le crochet voit passer toutes les touches. Il ne regarde que E, et n'en retient qu'une chose :
//! « ce E est avalé ». Aucune touche n'est gardée, comptée ni écrite, nulle part, pas même en `debug` ni dans le
//! message d'une panique. L'essai `les_sources_ne_gardent_ni_ne_disent_aucune_touche` relit ces fichiers.
//!
//! Le découpage :
//! - `juger` : la décision, pure ;
//! - `rappel` : ce que Windows appelle à chaque touche. Ni allocation, ni verrou, ni journal, ni COM : tout le
//!   clavier du PC l'attend ;
//! - `suite` : le reste, sur le même fil, une fois la main rendue : la touche neutre, la demande, le filet, la relève ;
//! - `boucle` : les messages et les minuteries du fil ;
//! - `reel` : Windows, derrière le trait `Systeme` qu'un essai remplace ;
//! - `seule` : une seule écoute à la fois.
//!
//! Le crochet part avec Récif, quelle que soit sa fin : rien n'est écrit dans Windows, et Win+E lui revient.

mod boucle;
mod juger;
mod rappel;
mod reel;
mod seule;
mod suite;
#[cfg(test)]
mod tests;

use std::io;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::incidents::signaler;
use boucle::Signal;
use rappel::{Etat, Systeme};
use seule::Seule;
use suite::{Demandes, Suite};

/// Un Win+E, à rendre à [`Ecoute::montree`] quand sa fenêtre se voit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Numero(u32);

impl Numero {
    /// Celui d'une écoute inventée.
    #[cfg(any(test, feature = "garde-essais"))]
    pub fn d_essai(n: u32) -> Self {
        Self(n)
    }
}

/// L'ordre des deux gestes qui suivent un Win+E. Lequel donne le droit au premier plan ne se sait que par un
/// essai avec une vraie touche.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ordre {
    /// La touche neutre part d'abord : le fil du crochet vient alors d'envoyer une entrée.
    NeutrePuisDemande,
    /// La demande d'abord. La touche neutre l'attend : si elle tarde, Démarrer peut s'ouvrir.
    DemandePuisNeutre,
}

thread_local! {
    /// L'état du crochet de ce fil. Il survit à une relève, et finit avec le fil.
    static ETAT: Etat = const { Etat::nouveau() };
}

/// L'écoute de Win+E. Son `Drop` retire le crochet, puis ouvre l'Explorateur, une fois, si une demande attend encore
/// sa fenêtre. Il attend la fin d'un `demander` en cours, puis l'Explorateur, 2 s au plus ([`BORNE`]).
pub struct Ecoute {
    numero_du_fil: u32,
    fil: Option<JoinHandle<()>>,
    /// Reçoit un message une fois le crochet retiré, puis se ferme avec la suite. Le verrou, jamais pris, ne sert qu'à
    /// partager l'`Ecoute` entre des fils.
    retire: Mutex<mpsc::Receiver<()>>,
    /// [`BORNE`], sauf dans un essai.
    borne: Duration,
    /// Rendue une fois le crochet retiré. Aucune dans un essai.
    _seule: Option<Seule>,
}

/// Le temps laissé à l'Explorateur, à la fin de l'écoute : l'arrêt de Récif l'attend.
pub const BORNE: Duration = Duration::from_secs(2);

/// Vrai si une écoute est posée, par ce Récif ou par un autre de la session.
pub fn deja_posee() -> bool {
    seule::tenue(seule::NOM)
}

/// Pose le crochet. En erreur, il n'y en a aucun, et Win+E reste à Windows ; [`io::ErrorKind::AlreadyExists`] : une autre
/// écoute est posée.
///
/// - `demander` est appelé à chaque Win+E, sur le fil du crochet : il poste la demande et rend la main. Tant qu'il
///   dure, tout le clavier du PC attend. Il n'attend jamais le fil qui lâche l'[`Ecoute`].
/// - `explorateur` ouvre l'Explorateur de Windows, si [`Ecoute::montree`] n'est pas venu en 1 s. Il a un fil à lui, ou celui du
///   crochet une fois celui-ci retiré : il peut durer, mais la fin de l'écoute ne l'attend que 2 s.
///
/// Attend que le crochet soit posé : à appeler hors du fil de l'interface. Panique sous `garde-essais`.
pub fn poser(
    ordre: Ordre,
    demander: impl Fn(Numero) + Send + 'static,
    explorateur: impl Fn() + Send + Sync + 'static,
) -> io::Result<Ecoute> {
    // Ici aussi, pour que la panique arrive à l'essai fautif et pas seulement au fil.
    #[cfg(any(test, feature = "garde-essais"))]
    reel::garde_du_clavier();
    let demandes = Demandes {
        ordre,
        demander: Box::new(demander),
        explorateur: Arc::new(explorateur),
    };
    let autre = || {
        let texte = "une autre écoute de Win+E est posée";
        io::Error::new(io::ErrorKind::AlreadyExists, texte)
    };
    let seule = Seule::prendre(seule::NOM)?.ok_or_else(autre)?;
    let mut ecoute = lancer(reel::Windows, demandes)?;
    ecoute._seule = Some(seule);
    Ok(ecoute)
}

impl Ecoute {
    /// La fenêtre demandée se voit : l'Explorateur ne s'ouvrira pas à sa place. Faux si l'écoute s'est arrêtée : il
    /// faut alors en poser une neuve.
    #[must_use = "faux : l'écoute est arrêtée, en poser une neuve"]
    pub fn montree(&self, n: Numero) -> bool {
        self.poster(Signal::Montree(n))
    }

    /// Retire le crochet et en pose un neuf, au cas où Windows l'aurait retiré sans le dire. Rend la main aussitôt.
    /// Pendant qu'un E avalé est tenu, la relève attend qu'il soit relâché. Faux si l'écoute s'est arrêtée : il faut
    /// alors en poser une neuve.
    #[must_use = "faux : l'écoute est arrêtée, en poser une neuve"]
    pub fn reposer(&self) -> bool {
        self.poster(Signal::Relever)
    }

    fn poster(&self, signal: Signal) -> bool {
        // Un fil qui finit garde un instant sa file, où un message se perdrait.
        let vivant = self.fil.as_ref().is_some_and(|fil| !fil.is_finished());
        vivant && boucle::poster(self.numero_du_fil, signal)
    }
}

impl Drop for Ecoute {
    fn drop(&mut self) {
        let Some(fil) = self.fil.take() else { return };
        // L'envoi n'échoue que fil fini, ou file pleine : elle se vide alors, et l'essai suivant passe.
        while !fil.is_finished() && !boucle::poster(self.numero_du_fil, Signal::Fin) {
            thread::sleep(Duration::from_millis(1));
        }
        let retire = self
            .retire
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner);
        // Sans borne : tant que le crochet est là, il faut l'attendre. En erreur, tout est déjà fini.
        let _ = retire.recv();
        if retire.recv_timeout(self.borne) == Err(RecvTimeoutError::Timeout) {
            signaler(
                "L'Explorateur demandé par Win+E ne rend pas la main : Récif ne l'attend plus",
            );
            return;
        }
        let _ = fil.join();
    }
}

/// Le fil du crochet, sur `systeme`. Rend la main une fois le crochet posé, ou refusé.
fn lancer<S: Systeme + Send + 'static>(systeme: S, demandes: Demandes) -> io::Result<Ecoute> {
    let (envoi, reception) = mpsc::channel();
    let (retire, fin) = mpsc::channel();
    let fil = thread::Builder::new()
        .name("recif-win-e".into())
        .spawn(move || mener(&systeme, demandes, &envoi, retire))?;
    let pose = reception.recv().unwrap_or_else(|_| {
        Err(io::Error::other(
            "le fil de Win+E s'est arrêté avant de poser son crochet",
        ))
    });
    match pose {
        Ok(numero_du_fil) => Ok(Ecoute {
            numero_du_fil,
            fil: Some(fil),
            retire: Mutex::new(fin),
            borne: BORNE,
            _seule: None,
        }),
        Err(e) => {
            let _ = fil.join();
            Err(e)
        }
    }
}

/// Le fil : sa file de messages, le crochet, annoncé par `pret`, puis les signaux jusqu'à [`Signal::Fin`].
fn mener<S: Systeme>(
    systeme: &S,
    demandes: Demandes,
    pret: &mpsc::Sender<io::Result<u32>>,
    retire: mpsc::Sender<()>,
) {
    let numero_du_fil = boucle::ouvrir_la_file();
    ETAT.with(|etat| {
        // Son `Drop` retire le crochet et sert la demande qui reste, même si la suite panique.
        let mut suite = match Suite::poser(etat, systeme, demandes, retire) {
            Ok(suite) => suite,
            Err(e) => {
                let _ = pret.send(Err(e));
                return;
            }
        };
        let _ = pret.send(Ok(numero_du_fil));
        loop {
            match boucle::attendre() {
                Ok(Signal::Fin) => return,
                Ok(signal) => suite.traiter(signal),
                Err(e) => {
                    signaler(format_args!("Écoute de Win+E arrêtée : {e}"));
                    return;
                }
            }
        }
    });
}
