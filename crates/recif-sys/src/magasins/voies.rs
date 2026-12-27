//! Lire plusieurs disques à la fois sans qu'aucun ne retienne les autres : un fil par disque. Un lien se suit pas à
//! pas, et ce qu'il désigne se lit sur le fil de sa cible : le suivre d'un coup bloquerait le disque du lien
//! derrière celui de la cible.
//!
//! Un disque qui se tait trop longtemps est abandonné : son fil finit seul, quand Windows répond enfin, et rien
//! d'autre ne lui est demandé d'ici là, même par une autre recherche.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

use recif_core::chemin::sans_prefixe_etendu;

use super::fichiers::Fichiers;

/// Au plus ces liens de suite, comme Windows.
const LIENS_MAX: usize = 63;

/// Ce que la recherche `C` fait d'une lecture, sur son propre fil.
type Suite<C> = Box<dyn FnOnce(&mut C) + Send>;
/// La lecture d'un chemin dont les liens ont été suivis, sur le fil de son disque.
type Lecture<C> = Box<dyn FnOnce(&dyn Fichiers, &Path) -> Suite<C> + Send>;

pub(super) struct Demande<C> {
    numero: u64,
    chemin: PathBuf,
    liens: usize,
    lire: Lecture<C>,
}

/// Ce qu'un disque répond.
pub(super) enum Fait<C> {
    /// Un lien mène à un autre disque.
    Ailleurs(Demande<C>),
    Lu(u64, Suite<C>),
    /// La lecture de ce numéro a paniqué.
    Panique(u64),
}

/// Ce qu'une attente donne.
pub(super) enum Suivant<C> {
    Fait(Fait<C>),
    /// Rien ne vient, mais il faut attendre encore.
    Tarde,
    /// Ce qui est en cours ne répondra plus.
    Abandon,
}

/// Ce qui arrive ensuite à une recherche.
pub(super) enum Evenement<C, P> {
    Lu(Suite<C>),
    /// Le disque se tait ; voici ce qui se perd.
    Muet(P),
    /// La lecture a paniqué ; voici ce qui se perd.
    Panique(P),
    /// Un disque tarde : c'est le moment de montrer ce que les autres ont dit.
    Tarde,
}

/// Les fils en vie, de toutes les recherches.
#[derive(Default)]
pub(super) struct Voies(Mutex<Vec<Arc<Voie>>>);

struct Voie {
    disque: OsString,
    /// Plus personne n'attend ce fil, que Windows retient.
    abandonnee: AtomicBool,
}

impl Voies {
    fn vivantes(&self) -> MutexGuard<'_, Vec<Arc<Voie>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Une voie neuve pour ce disque ; `None` si un fil abandonné y est encore retenu.
    fn ouvrir(&self, disque: &OsString) -> Option<Arc<Voie>> {
        let mut vivantes = self.vivantes();
        let retenu = |voie: &Arc<Voie>| voie.disque == *disque && voie.est_abandonnee();
        if vivantes.iter().any(retenu) {
            return None;
        }
        let voie = Arc::new(Voie {
            disque: disque.clone(),
            abandonnee: AtomicBool::new(false),
        });
        vivantes.push(Arc::clone(&voie));
        Some(voie)
    }

    fn fermer(&self, voie: &Arc<Voie>) {
        self.vivantes().retain(|autre| !Arc::ptr_eq(autre, voie));
    }

    #[cfg(test)]
    pub(super) fn nombre(&self) -> usize {
        self.vivantes().len()
    }
}

impl Voie {
    fn est_abandonnee(&self) -> bool {
        self.abandonnee.load(Ordering::Relaxed)
    }
}

/// Un fil et sa place parmi [`Voies`], rendue à sa fin, même par une panique.
struct Place {
    voies: Arc<Voies>,
    voie: Arc<Voie>,
}

impl Drop for Place {
    fn drop(&mut self) {
        self.voies.fermer(&self.voie);
    }
}

/// Le fil d'un disque, et comment lui parler.
struct Ligne<C> {
    voie: Arc<Voie>,
    demandes: Sender<Demande<C>>,
}

/// Une demande sans réponse : son disque, et ce qui se perd s'il se tait.
pub(super) struct Attendue<P> {
    disque: OsString,
    perte: P,
}

/// Les demandes sans réponse.
pub(super) type EnCours<P> = HashMap<u64, Attendue<P>>;

/// Comment attendre la réponse suivante.
pub(super) type Attendre<'a, C, P> =
    &'a mut dyn FnMut(&Receiver<Fait<C>>, &EnCours<P>) -> Suivant<C>;

/// Les lectures d'une recherche `C`. `P` dit ce qui se perd avec l'une d'elles.
pub(super) struct Lecteurs<C, P> {
    voies: Arc<Voies>,
    fichiers: Arc<dyn Fichiers>,
    /// `None` : ce disque est muet.
    lignes: HashMap<OsString, Option<Ligne<C>>>,
    envoi: Sender<Fait<C>>,
    faits: Receiver<Fait<C>>,
    en_cours: EnCours<P>,
    perdues: Vec<P>,
    dernier: u64,
}

impl<C: 'static, P> Lecteurs<C, P> {
    pub(super) fn nouveaux(voies: Arc<Voies>, fichiers: Arc<dyn Fichiers>) -> Self {
        let (envoi, faits) = mpsc::channel();
        Self {
            voies,
            fichiers,
            lignes: HashMap::new(),
            envoi,
            faits,
            en_cours: HashMap::new(),
            perdues: Vec::new(),
            dernier: 0,
        }
    }

    /// Fait lire `chemin` par `lire`, sur le fil du disque où il mène.
    pub(super) fn demander(
        &mut self,
        chemin: PathBuf,
        perte: P,
        lire: impl FnOnce(&dyn Fichiers, &Path) -> Suite<C> + Send + 'static,
    ) {
        self.dernier += 1;
        let demande = Demande {
            numero: self.dernier,
            chemin,
            liens: 0,
            lire: Box::new(lire),
        };
        self.confier(demande, perte);
    }

    fn confier(&mut self, demande: Demande<C>, perte: P) {
        let disque = self.fichiers.disque(&demande.chemin);
        let numero = demande.numero;
        let ligne = (self.lignes.entry(disque.clone()))
            .or_insert_with(|| ouvrir(&self.voies, &self.fichiers, &disque, &self.envoi));
        let confiee = (ligne.as_ref()).is_some_and(|ligne| ligne.demandes.send(demande).is_ok());
        if confiee {
            self.en_cours.insert(numero, Attendue { disque, perte });
        } else {
            self.perdues.push(perte);
        }
    }

    /// Ce qui se perdrait si rien ne répondait plus.
    pub(super) fn pertes_en_cours(&self) -> impl Iterator<Item = &P> {
        self.en_cours.values().map(|attendue| &attendue.perte)
    }

    /// Ce qui arrive ensuite ; `None` une fois toutes les demandes finies.
    pub(super) fn prochain(&mut self, attendre: Attendre<'_, C, P>) -> Option<Evenement<C, P>> {
        loop {
            if let Some(perte) = self.perdues.pop() {
                return Some(Evenement::Muet(perte));
            }
            if self.en_cours.is_empty() {
                return None;
            }
            match attendre(&self.faits, &self.en_cours) {
                Suivant::Fait(Fait::Lu(numero, suite)) => {
                    if self.en_cours.remove(&numero).is_some() {
                        return Some(Evenement::Lu(suite));
                    }
                }
                Suivant::Fait(Fait::Ailleurs(demande)) => {
                    if let Some(attendue) = self.en_cours.remove(&demande.numero) {
                        self.confier(demande, attendue.perte);
                    }
                }
                Suivant::Fait(Fait::Panique(numero)) => {
                    if let Some(attendue) = self.en_cours.remove(&numero) {
                        return Some(Evenement::Panique(attendue.perte));
                    }
                }
                Suivant::Tarde => return Some(Evenement::Tarde),
                Suivant::Abandon => self.abandonner(),
            }
        }
    }

    /// Tout ce qui est en cours est perdu, et ces disques sont muets.
    fn abandonner(&mut self) {
        for (_, attendue) in self.en_cours.drain() {
            if let Some(Some(ligne)) = self.lignes.insert(attendue.disque, None) {
                ligne.voie.abandonnee.store(true, Ordering::Relaxed);
            }
            self.perdues.push(attendue.perte);
        }
    }
}

/// Fait naître le fil de ce disque ; `None` si un autre y est déjà retenu, ou si Windows le refuse.
fn ouvrir<C: 'static>(
    voies: &Arc<Voies>,
    fichiers: &Arc<dyn Fichiers>,
    disque: &OsString,
    envoi: &Sender<Fait<C>>,
) -> Option<Ligne<C>> {
    let voie = voies.ouvrir(disque)?;
    let place = Place {
        voies: Arc::clone(voies),
        voie: Arc::clone(&voie),
    };
    let (demandes, reception) = mpsc::channel::<Demande<C>>();
    let (fichiers, envoi) = (Arc::clone(fichiers), envoi.clone());
    let travail = move || {
        for demande in reception {
            if place.voie.est_abandonnee() {
                break;
            }
            let numero = demande.numero;
            let mene = || mener(demande, &*fichiers, &place.voie.disque);
            // Sans réponse, la recherche attendrait ce disque comme un muet. La panique va d'elle-même au journal.
            let fait = catch_unwind(AssertUnwindSafe(mene));
            if envoi.send(fait.unwrap_or(Fait::Panique(numero))).is_err() {
                break;
            }
        }
    };
    let fil = thread::Builder::new().name("recif-jeux-disque".into());
    fil.spawn(travail).ok()?;
    Some(Ligne { voie, demandes })
}

/// Suit les liens de la demande tant qu'ils restent sur ce disque, puis la lit.
fn mener<C>(mut demande: Demande<C>, fichiers: &dyn Fichiers, disque: &OsString) -> Fait<C> {
    while demande.liens < LIENS_MAX
        && let Some(cible) = premier_lien(&demande.chemin, fichiers)
    {
        demande.liens += 1;
        demande.chemin = cible;
        if fichiers.disque(&demande.chemin) != *disque {
            return Fait::Ailleurs(demande);
        }
    }
    let suite = (demande.lire)(fichiers, &demande.chemin);
    Fait::Lu(demande.numero, suite)
}

/// Où mène `chemin` une fois son premier lien suivi ; `None` s'il n'en a pas.
fn premier_lien(chemin: &Path, fichiers: &dyn Fichiers) -> Option<PathBuf> {
    let mut parcouru = PathBuf::new();
    let mut composants = chemin.components();
    while let Some(composant) = composants.next() {
        parcouru.push(composant);
        if !matches!(composant, Component::Normal(_)) {
            continue;
        }
        if let Some(cible) = fichiers.lien(&parcouru) {
            // Une cible relative part du dossier du lien.
            let cible = parcouru.parent()?.join(cible);
            let cible = sans_prefixe_etendu(&cible).unwrap_or(cible);
            let reste = composants.as_path();
            // Rien à y joindre : `join` finirait le chemin d'un fichier par une barre.
            let entier = reste.as_os_str().is_empty();
            return Some(if entier { cible } else { cible.join(reste) });
        }
    }
    None
}

/// Les disques qu'on attend encore.
#[cfg(test)]
pub(super) fn disques<P>(en_cours: &EnCours<P>) -> std::collections::HashSet<&OsString> {
    en_cours.values().map(|attendue| &attendue.disque).collect()
}

/// Vrai si Windows dit qu'il n'y a rien à ce chemin : ni l'élément, ni le disque, ni le support, ni la cible d'un
/// lien. Toute autre erreur laisse la question ouverte.
pub(super) fn dit_absent(erreur: &io::Error) -> bool {
    use windows::Win32::Foundation::{
        ERROR_CANT_RESOLVE_FILENAME, ERROR_DIRECTORY, ERROR_FILE_NOT_FOUND, ERROR_INVALID_DRIVE,
        ERROR_NOT_READY, ERROR_PATH_NOT_FOUND,
    };
    [
        ERROR_FILE_NOT_FOUND,
        ERROR_PATH_NOT_FOUND,
        ERROR_INVALID_DRIVE,
        ERROR_NOT_READY,
        ERROR_DIRECTORY,
        ERROR_CANT_RESOLVE_FILENAME,
    ]
    .iter()
    .any(|code| erreur.raw_os_error() == Some(code.0 as i32))
}
