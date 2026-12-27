//! Les sessions ouvertes chez les hôtes distants, et ce que l'appli en sait. Chaque hôte a la sienne pour naviguer, et une par
//! [`Usage`] : un gros fichier que lit l'aperçu ne retient pas un dossier qu'on ouvre. Chaque copie ouvre aussi la sienne (R2320).
//!
//! Chaque session a son fil, où ses demandes se suivent : un hôte muet ne retient que les siennes. Rien ne s'ouvre avant
//! la première, et une session sans demande depuis [`REPOS`] se ferme.

pub mod adresse;
pub mod apercus;
#[cfg(test)]
pub mod essai_reel;
pub mod meme_hote;
pub mod noms_portes;
pub mod ouverts;
pub mod places;
pub mod recensement;
pub mod tenus;
#[cfg(test)]
mod tests;
pub mod vignettes;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SendError, Sender};
use std::time::{Duration, Instant};

use recif_core::apercu::Jeton;
use recif_core::distant::{Alias, Hote, Panne};
use recif_distant::{Annuaire, Lointain};

use crate::exterieur::{self, Exterieur};
use crate::incidents::signaler;
use crate::journal;
use crate::ouvriers::lancer;
use places::Places;

/// Aucun dossier ne naît à la racine d'un lieu, ni n'y arrive : rien ne l'en ôterait d'ici (R2357).
pub const PAS_A_LA_RACINE: &str = "Pas à la racine : Récif ne pourrait plus renommer ni effacer ce dossier. Ouvre d'abord un dossier";

/// Sans demande depuis ce temps, une session se ferme (R2207).
pub const REPOS: Duration = Duration::from_secs(60);

/// Ce qui se fait chez un hôte, sur le fil de sa session.
type Travail = Box<dyn FnOnce(&mut Session) + Send>;

/// Un travail, et quand il a été demandé.
struct Demande {
    depuis: Instant,
    travail: Travail,
}

impl Demande {
    fn nouvelle(travail: impl FnOnce(&mut Session) + Send + 'static) -> Self {
        Self {
            depuis: Instant::now(),
            travail: Box::new(travail),
        }
    }
}

/// La session qui regarde un hôte, ouverte ou à ouvrir.
pub struct Session {
    annuaire: Arc<dyn Annuaire>,
    hote: Hote,
    ouverte: Option<Box<dyn Lointain>>,
    /// Quand le travail en cours a été demandé.
    demandee: Instant,
    /// La dernière connexion, si elle n'a pas abouti : quand, et pourquoi.
    echec: Option<(Instant, Panne)>,
    /// Vrai tant qu'elle est ouverte, pour qui la regarde d'un autre fil.
    jointe: Arc<AtomicBool>,
    places: Arc<Places>,
}

impl Session {
    fn nouvelle(annuaire: Arc<dyn Annuaire>, hote: Hote) -> Self {
        Self {
            annuaire,
            hote,
            ouverte: None,
            demandee: Instant::now(),
            echec: None,
            jointe: Arc::default(),
            places: Arc::default(),
        }
    }

    /// Ce que son hôte lit à la fois, toutes sessions comprises.
    pub fn places(&self) -> &Arc<Places> {
        &self.places
    }

    /// Vrai si elle sert depuis une demande d'avant : l'hôte a pu la couper sans qu'elle le sache.
    pub fn est_ouverte(&self) -> bool {
        self.ouverte.is_some()
    }

    /// Fait `f` chez l'hôte, la session ouverte s'il le faut. Une panne qui la ferme l'emporte, une panique aussi : la
    /// demande suivante en ouvrira une autre.
    pub fn faire<R>(
        &mut self,
        jeton: &Jeton,
        f: impl FnOnce(&mut dyn Lointain) -> Result<R, Panne>,
    ) -> Result<R, Panne> {
        // Personne n'attend plus la réponse : pas de connexion pour rien.
        if jeton.perime() {
            return Err(Panne::Arretee);
        }
        let mut lointain = match self.ouverte.take() {
            Some(lointain) => lointain,
            None => self.ouvrir(jeton)?,
        };
        let rendu = f(&mut *lointain);
        match &rendu {
            Err(panne) if panne.ferme_la_session() => self.jointe.store(false, Ordering::Relaxed),
            _ => self.ouverte = Some(lointain),
        }
        rendu
    }

    fn ouvrir(&mut self, jeton: &Jeton) -> Result<Box<dyn Lointain>, Panne> {
        // Demandé pendant que l'hôte refusait : la réponse vaut aussi pour lui. Un geste d'après réessaie.
        if let Some((quand, panne)) = self.echec
            && self.demandee < quand
        {
            return Err(panne);
        }
        let debut = Instant::now();
        let ouverte = self.annuaire.ouvrir(&self.hote, jeton);
        journal::debug(format_args!(
            "Connexion à {} : {}, en {} ms",
            self.hote.genre(),
            match &ouverte {
                Ok(_) => "ouverte",
                Err(panne) => panne.phrase(),
            },
            debut.elapsed().as_millis()
        ));
        self.echec = match &ouverte {
            // Quitté ou arrêté : cela ne dit rien de l'hôte.
            Ok(_) | Err(Panne::Arretee) => None,
            Err(panne) => Some((Instant::now(), *panne)),
        };
        self.jointe.store(ouverte.is_ok(), Ordering::Relaxed);
        ouverte
    }

    fn travailler(&mut self, demande: Demande) {
        self.demandee = demande.depuis;
        if catch_unwind(AssertUnwindSafe(|| (demande.travail)(self))).is_err() {
            signaler(format_args!(
                "Une demande à {} a paniqué",
                self.hote.genre()
            ));
        }
        self.jointe.store(self.est_ouverte(), Ordering::Relaxed);
    }

    fn fermer(&mut self) {
        self.ouverte = None;
        self.jointe.store(false, Ordering::Relaxed);
        journal::debug(format_args!(
            "Session fermée chez {} : plus rien ne lui est demandé",
            self.hote.genre()
        ));
    }
}

/// Le fil d'une session : ses demandes, l'une après l'autre, jusqu'à ce que plus personne ne puisse en envoyer.
/// `attendre` : la suivante, ou rien au bout de ce temps ([`Receiver::recv_timeout`]).
fn servir(
    mut session: Session,
    demandes: &Receiver<Demande>,
    attendre: impl Fn(&Receiver<Demande>, Duration) -> Result<Demande, RecvTimeoutError>,
) {
    loop {
        let suivante = match session.est_ouverte() {
            true => attendre(demandes, REPOS),
            false => (demandes.recv()).map_err(|_| RecvTimeoutError::Disconnected),
        };
        match suivante {
            Ok(demande) => session.travailler(demande),
            Err(RecvTimeoutError::Timeout) => session.fermer(),
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Le fil d'une session, vu de l'interface.
struct Regard {
    fil: Sender<Demande>,
    jointe: Arc<AtomicBool>,
}

/// À quoi sert une session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Usage {
    /// Lire un dossier, et ce qu'un geste a besoin de savoir.
    Naviguer,
    /// Lire le fichier choisi, un seul à la fois.
    Apercu,
    /// Lire les miniatures, par autant de sessions qu'il s'en lit à la fois.
    Vignettes(u8),
}

thread_local! {
    /// Celles de chaque hôte déjà joint, pour toutes les fenêtres.
    static REGARDS: RefCell<HashMap<(Hote, Usage), Regard>> = RefCell::default();
    static PLACES: RefCell<HashMap<Hote, Arc<Places>>> = RefCell::default();
    /// Les hôtes où une copie, ou une autre opération, est en cours.
    static OCCUPES: RefCell<HashSet<Hote>> = RefCell::default();
    /// Les serveurs dont la dernière lecture n'a pas trouvé Docker.
    static SANS_DOCKER: RefCell<HashSet<Alias>> = RefCell::default();
}

/// Vrai pendant qu'une opération se fait chez `hote`, ou y attend son tour.
pub fn est_occupe(hote: &Hote) -> bool {
    OCCUPES.with_borrow(|occupes| occupes.contains(hote))
}

/// Les hôtes où une opération est en cours ; vrai s'ils ont changé.
pub fn noter_les_occupes(hotes: HashSet<Hote>) -> bool {
    OCCUPES.with_borrow(|occupes| *occupes != hotes) && {
        OCCUPES.set(hotes);
        true
    }
}

/// Récif démarre. Seule l'`instance` touche à ce que ses dossiers gardent.
pub fn reprendre(instance: bool) {
    ouverts::reprendre(instance);
    if let Some(cache) = apercus::Cache::du_fil().filter(|_| instance)
        && let Err(e) = lancer("recif-menage-apercus", move || cache.faire_le_menage())
    {
        signaler(format_args!(
            "Le ménage des aperçus d'ailleurs n'a pas pu se faire : {e}"
        ));
    }
}

/// Plus aucune fenêtre ne se voit depuis un moment : ce que l'aperçu a fait venir ne reste pas sur le disque.
pub fn lacher_les_apercus() {
    if let Some(cache) = apercus::Cache::du_fil().filter(|cache| !cache.est_vide())
        && let Err(e) = lancer("recif-menage-apercus", move || cache.lacher())
    {
        signaler(format_args!(
            "Les aperçus d'ailleurs n'ont pas pu s'effacer : {e}"
        ));
    }
}

/// Récif se ferme.
pub fn finir() {
    if let Some(cache) = apercus::Cache::du_fil() {
        cache.vider();
    }
}

/// Vrai si la session qui navigue chez `hote` est ouverte. N'attend rien.
pub fn est_joint(hote: &Hote) -> bool {
    REGARDS.with_borrow(|regards| {
        (regards.get(&(hote.clone(), Usage::Naviguer)))
            .is_some_and(|regard| regard.jointe.load(Ordering::Relaxed))
    })
}

/// Fait `travail` chez `hote`, sur le fil de sa session, après ce qui lui est déjà demandé. Depuis le fil de l'interface,
/// et sur un geste seulement : la session s'ouvre s'il le faut. En échec, `travail` est lâché sans avoir rien fait.
pub fn regarder(
    hote: &Hote,
    travail: impl FnOnce(&mut Session) + Send + 'static,
) -> io::Result<()> {
    regarder_pour(hote, Usage::Naviguer, travail)
}

/// Comme [`regarder`], sur la session qui sert à cet `usage`.
pub fn regarder_pour(
    hote: &Hote,
    usage: Usage,
    travail: impl FnOnce(&mut Session) + Send + 'static,
) -> io::Result<()> {
    let mut demande = Demande::nouvelle(travail);
    let cle = (hote.clone(), usage);
    REGARDS.with_borrow_mut(|regards| {
        if let Some(regard) = regards.get(&cle) {
            match regard.fil.send(demande) {
                Ok(()) => return Ok(()),
                Err(SendError(rendue)) => demande = rendue,
            }
        }
        let mut session = Session::nouvelle(exterieur::avec(Exterieur::lieux), hote.clone());
        session.places =
            PLACES.with_borrow_mut(|places| Arc::clone(places.entry(hote.clone()).or_default()));
        let jointe = Arc::clone(&session.jointe);
        let (fil, demandes) = mpsc::channel();
        // Reçue avant que le fil naisse : s'il ne naît pas, elle est lâchée avec lui.
        let _ = fil.send(demande);
        lancer("recif-distant", move || {
            servir(session, &demandes, Receiver::recv_timeout);
        })?;
        regards.insert(cle, Regard { fil, jointe });
        Ok(())
    })
}

/// Retient, tant que l'appli vit, si ce serveur a dit ne pas avoir Docker.
pub fn noter_docker(alias: &Alias, absent: bool) {
    SANS_DOCKER.with_borrow_mut(|sans| match absent {
        true => sans.insert(alias.clone()),
        false => sans.remove(alias),
    });
}

/// Vrai si sa dernière lecture n'a pas trouvé Docker sur ce serveur.
pub fn est_sans_docker(alias: &Alias) -> bool {
    SANS_DOCKER.with_borrow(|sans| sans.contains(alias))
}

/// F5 : Docker a pu s'installer depuis.
pub fn oublier_les_sans_docker() {
    SANS_DOCKER.with_borrow_mut(HashSet::clear);
}

/// Un autre extérieur prend la place de celui dont viennent les sessions de ce fil.
#[cfg(test)]
pub fn tout_oublier() {
    REGARDS.with_borrow_mut(HashMap::clear);
    oublier_les_sans_docker();
    PLACES.with_borrow_mut(HashMap::clear);
    OCCUPES.take();
}
