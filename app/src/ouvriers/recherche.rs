//! La recherche par Everything : un seul fil pour tout Récif, né à la première demande (d'ordinaire les
//! tailles du premier dossier ouvert), qui dort quand personne ne demande rien. Il garde le même
//! [`Client`] d'une frappe à l'autre : une requête nouvelle arrête alors l'ancienne chez Everything (R1027).
//! Il demande aussi la taille des dossiers montrés ([`mesurer`]), quand aucune recherche n'attend. Quand
//! Everything ne peut pas répondre, « Ici » lit les sous-dossiers lui-même (`super::parcours`), à chaque
//! demande de nouveau : revenu, la suivante le reprend.

mod conduite;
mod file;
mod lancement;
mod pannes;
mod tailles;

use std::cell::Cell;
use std::fmt;
use std::fs;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use recif_core::entree::Entree;
use recif_core::requete::{Endroit, Portee, Recherche};
use recif_core::tri::Tri;
use recif_sys::everything::Client;
use recif_sys::liste::chemin_etendu;
use recif_sys::ouvrir::everything_installe;

use super::fils::Fils;
use super::parcours::BilanDuParcours;
use super::{Retour, lancer};
use crate::incidents::signaler;
pub(super) use conduite::Filtre;
use conduite::servir;
use file::{Attente, File};
pub use lancement::lancer_everything;
use pannes::Pannes;
pub use tailles::{DemandeTailles, Tailles};

/// Un étage ne rend pas plus de résultats.
pub const LIMITE: u32 = 10_000;

/// Ce qu'un onglet cherche.
#[derive(Debug, Clone)]
pub struct DemandeRecherche {
    /// Le numéro de l'onglet : une demande y remplace la précédente.
    pub onglet: u64,
    /// Le numéro du fil qui lit ses dossiers : le même d'une recherche à l'autre de l'onglet.
    pub fil: u64,
    pub generation: u64,
    /// Redemander à Everything même s'il vient de rester muet.
    pub insister: bool,
    /// La génération en cours de l'onglet : dès qu'elle n'est plus celle de la demande (onglet fermé,
    /// recherche quittée), la recherche s'arrête et ne rend plus rien.
    pub courante: Arc<AtomicU64>,
    pub recherche: Recherche,
    /// Le dossier montré, tel que l'onglet l'écrit : l'ouvrier en lit le chemin réel. Toujours là en
    /// « Ici » ; `None` quand la liste n'est celle d'aucun dossier.
    pub dossier: Option<PathBuf>,
    pub voir_caches: bool,
    pub tri: Tri,
}

/// Ce qu'une recherche rend à son onglet. La dernière réponse est un étage `finie`, un parcours fini ou un
/// échec, ou [`Trouvailles::Sans`] pour « Partout » ; une demande remplacée ou abandonnée n'en a pas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouvailles {
    Etage {
        onglet: u64,
        generation: u64,
        endroit: Endroit,
        /// Tout ce qui correspond, même au-delà de [`LIMITE`].
        total: u32,
        /// Triées selon la demande ; leur nom est un chemin, depuis le dossier montré pour « Ici »,
        /// entier pour « Partout ».
        entrees: Vec<Entree>,
        /// Aucun autre étage ne suit.
        finie: bool,
    },
    /// Everything ne répond pas à cette demande. « Ici », le parcours des sous-dossiers suit, et refait
    /// les étages déjà rendus ; « Partout », rien ne suit.
    Sans {
        onglet: u64,
        generation: u64,
        sans: Sans,
    },
    /// Ce que le parcours vient de trouver, trié selon la demande, chaque élément à son étage.
    Lot {
        onglet: u64,
        generation: u64,
        entrees: Vec<Entree>,
    },
    /// Le parcours est fini : ses lots sont tous partis.
    Parcouru {
        onglet: u64,
        generation: u64,
        bilan: BilanDuParcours,
    },
    /// La suite ne viendra pas ; ce qui est déjà rendu reste juste.
    Echec {
        onglet: u64,
        generation: u64,
        echec: Echec,
    },
}

impl Trouvailles {
    pub fn generation(&self) -> u64 {
        match self {
            Trouvailles::Etage { generation, .. }
            | Trouvailles::Sans { generation, .. }
            | Trouvailles::Lot { generation, .. }
            | Trouvailles::Parcouru { generation, .. }
            | Trouvailles::Echec { generation, .. } => *generation,
        }
    }
}

/// Pourquoi Everything ne répond pas à une demande.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sans {
    /// Il ne tourne pas ; `installe` : Récif peut le lancer.
    Arrete { installe: bool },
    /// Il lit encore son index.
    EnChargement,
    /// Il tourne, mais n'a pas voulu répondre, pas à temps, ou pas clairement.
    Muet,
    /// Son index n'a pas le disque du dossier : une clé, un partage, un disque exFAT.
    HorsIndex,
    /// Le chemin réel du dossier ne se lit pas, ou ne s'écrit pas dans une requête.
    DossierInconnu,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Echec {
    /// « Partout » n'a que lui pour chercher : voir [`Sans`].
    Everything,
    /// Le dossier montré ne se lit plus.
    Dossier,
    /// Une panique, ou un fil qui n'a pas pu naître : le journal dit laquelle (R313).
    Interne,
}

/// Cherche ce que demande un onglet, 50 ms après sa dernière demande. Une demande remplace celle du même
/// onglet, même en cours ; celles des autres onglets sont servies tour à tour. `retour` est appelé sur
/// l'ouvrier.
///
/// Parle au vrai Everything : aucun essai ne passe par ici.
pub fn chercher(demande: DemandeRecherche, retour: Retour<Trouvailles>) {
    OUVRIER.chercher(demande, retour);
}

/// Demande les tailles que veut un panneau, dès qu'aucune recherche n'attend. Une demande remplace celle du
/// même panneau, même en cours. Elle a toujours une réponse, vide si rien ne se sait, sauf remplacée ou
/// abandonnée. `retour` est appelé sur l'ouvrier, ou sur le fil d'un dossier.
///
/// Parle au vrai Everything : aucun essai ne passe par ici.
pub fn mesurer(demande: DemandeTailles, retour: Retour<Tailles>) {
    OUVRIER.mesurer(demande, retour);
}

static OUVRIER: LazyLock<Ouvrier> = LazyLock::new(|| Ouvrier::nouveau(Acces::default()));

struct Ouvrier(Arc<Partage>);

struct Partage {
    etat: Mutex<Etat>,
    reveil: Condvar,
    acces: Acces,
    fils: Arc<Fils>,
    pannes: Pannes,
}

type LireLeCheminReel = dyn Fn(&Path) -> io::Result<PathBuf> + Send + Sync;

/// Ce que l'ouvrier prend au PC ; un essai met le sien.
struct Acces {
    ouvrir: Box<dyn Fn() -> io::Result<Client> + Send + Sync>,
    maintenant: Box<dyn Fn() -> Instant + Send + Sync>,
    chemin_reel: Box<LireLeCheminReel>,
    /// Everything est installé sur ce PC : le registre, puis le disque.
    installe: Box<dyn Fn() -> bool + Send + Sync>,
    signaler: Box<dyn Fn(fmt::Arguments) + Send + Sync>,
}

impl Default for Acces {
    fn default() -> Self {
        Self {
            ouvrir: Box::new(Client::new),
            maintenant: Box::new(Instant::now),
            chemin_reel: Box::new(|chemin| fs::canonicalize(chemin_etendu(chemin))),
            installe: Box::new(|| everything_installe().is_some()),
            signaler: Box::new(|incident| signaler(incident)),
        }
    }
}

#[derive(Default)]
struct Etat {
    file: File,
    tailles: tailles::File,
    ne: bool,
    arret: bool,
}

impl Etat {
    /// Vrai tant que l'onglet attend la réponse de `demande`, et d'aucune plus récente. La réponse vaut tant
    /// que l'état est tenu : une demande plus récente ne se pose pas entre-temps.
    fn a_jour(&self, demande: &DemandeRecherche) -> bool {
        demande.courante.load(Ordering::Relaxed) == demande.generation
            && !self.arret
            && !self.file.attend(demande.onglet)
    }
}

/// Ce que l'ouvrier a pris dans ses files.
enum Prise {
    Recherche(Attente),
    Tailles(tailles::Attente),
}

impl Ouvrier {
    fn nouveau(acces: Acces) -> Self {
        Self(Arc::new(Partage {
            etat: Mutex::default(),
            reveil: Condvar::new(),
            acces,
            fils: Arc::default(),
            pannes: Pannes::default(),
        }))
    }

    fn chercher(&self, demande: DemandeRecherche, retour: Retour<Trouvailles>) {
        let (echec, au_demandeur) = (demande.echec(Echec::Interne), retour.clone());
        let pose = self.deposer(|etat, maintenant| etat.file.poser(demande, retour, maintenant));
        if pose.is_err() {
            au_demandeur(echec);
        }
    }

    /// Pose une demande et réveille le fil, qui naît à la première ; une erreur, déjà notée, s'il ne le
    /// peut pas.
    fn deposer(&self, poser: impl FnOnce(&mut Etat, Instant)) -> io::Result<()> {
        let mut etat = self.0.etat();
        if !etat.ne {
            let partage = Arc::clone(&self.0);
            if let Err(e) = lancer("recif-recherche", move || servir(&partage)) {
                drop(etat);
                signaler(format_args!(
                    "Le fil de la recherche n'a pas pu naître : {e}"
                ));
                return Err(e);
            }
            etat.ne = true;
        }
        poser(&mut etat, (self.0.acces.maintenant)());
        drop(etat);
        self.0.reveil.notify_all();
        Ok(())
    }
}

impl Drop for Ouvrier {
    /// Le fil abandonne sa recherche et s'arrête.
    fn drop(&mut self) {
        self.0.etat().arret = true;
        self.0.reveil.notify_all();
    }
}

impl Partage {
    fn etat(&self) -> MutexGuard<'_, Etat> {
        self.etat.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Attend une demande prête ; `None` à l'arrêt. Des tailles ne partent que si aucune recherche n'attend.
    fn prendre(&self) -> Option<Prise> {
        let mut etat = self.etat();
        loop {
            if etat.arret {
                return None;
            }
            etat = match etat.file.reste((self.acces.maintenant)()) {
                None => {
                    if let Some(attente) = etat.tailles.prendre() {
                        return Some(Prise::Tailles(attente));
                    }
                    let attente = self.reveil.wait(etat);
                    attente.unwrap_or_else(PoisonError::into_inner)
                }
                Some(reste) if reste.is_zero() => {
                    return etat.file.prendre().map(Prise::Recherche);
                }
                Some(reste) => {
                    let attente = self.reveil.wait_timeout(etat, reste);
                    attente.unwrap_or_else(PoisonError::into_inner).0
                }
            };
        }
    }

    /// Voir [`Etat::a_jour`].
    fn a_jour(&self, demande: &DemandeRecherche) -> bool {
        self.etat().a_jour(demande)
    }

    /// Fait `travail`, qui rend les réponses de `demande`, et rend l'échec s'il échoue ou panique.
    fn repondre(
        &self,
        demande: &DemandeRecherche,
        retour: &Retour<Trouvailles>,
        travail: impl FnOnce(&dyn Fn() -> bool, &dyn Fn(Trouvailles)) -> Result<(), Echec>,
    ) {
        let finie = Cell::new(false);
        let rendre = |trouvailles: Trouvailles| {
            finie.set(match &trouvailles {
                Trouvailles::Etage { finie, .. } => *finie,
                Trouvailles::Sans { .. } => !demande.ici(),
                Trouvailles::Lot { .. } => false,
                Trouvailles::Parcouru { .. } | Trouvailles::Echec { .. } => true,
            });
            retour(trouvailles);
        };
        let a_jour = || self.a_jour(demande);
        let fait = catch_unwind(AssertUnwindSafe(|| {
            if let Err(echec) = travail(&a_jour, &rendre)
                && a_jour()
            {
                rendre(demande.echec(echec));
            }
        }));
        if fait.is_err() && !finie.get() && a_jour() {
            signaler("Recherche : panique, elle s'arrête");
            // Le rappel a pu paniquer, et recommencer : ce fil sert encore.
            let _ = catch_unwind(AssertUnwindSafe(|| rendre(demande.echec(Echec::Interne))));
        }
    }

    /// Fait `travail`, qui lira `chemin` pour `demande`, sur le fil de son onglet pour ce disque.
    fn confier(
        self: &Arc<Self>,
        chemin: &Path,
        demande: DemandeRecherche,
        retour: Retour<Trouvailles>,
        travail: impl FnOnce(&Arc<Partage>, DemandeRecherche, Retour<Trouvailles>) + Send + 'static,
    ) {
        let (partage, fil) = (Arc::clone(self), demande.fil);
        let (sans_fil, au_demandeur) = (demande.echec(Echec::Interne), retour.clone());
        let travail = move || travail(&partage, demande, retour);
        if let Err(e) = self.fils.confier(fil, chemin, travail) {
            signaler(format_args!(
                "Recherche : le fil d'un dossier n'a pas pu naître : {e}"
            ));
            au_demandeur(sans_fil);
        }
    }
}

impl DemandeRecherche {
    /// Le dossier d'une recherche « Ici ».
    pub(super) fn dossier(&self) -> &Path {
        self.dossier.as_deref().unwrap_or(Path::new(""))
    }

    fn ici(&self) -> bool {
        self.recherche.portee == Portee::Ici
    }

    fn etage(
        &self,
        endroit: Endroit,
        total: u32,
        entrees: Vec<Entree>,
        finie: bool,
    ) -> Trouvailles {
        Trouvailles::Etage {
            onglet: self.onglet,
            generation: self.generation,
            endroit,
            total,
            entrees,
            finie,
        }
    }

    fn echec(&self, echec: Echec) -> Trouvailles {
        Trouvailles::Echec {
            onglet: self.onglet,
            generation: self.generation,
            echec,
        }
    }
}

#[cfg(test)]
mod tests;
