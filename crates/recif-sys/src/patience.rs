//! Un appel de Windows qui peut ne jamais revenir (un partage muet), borné dans le temps (R2224).
//!
//! Chaque appel sur un partage se fait sur un fil à lui. Passé sa patience, Récif demande à Windows de l'annuler
//! (`CancelSynchronousIo`), puis rend la main : l'annulation est une demande, pas une promesse, et l'appel peut finir
//! quand même, ou plus tard. Un fil qui ne revient pas reste compté : [`FILS_AU_PLUS`] par partage, et tant qu'ils y
//! sont, le suivant est refusé. Un appel qui avance (une longue liste) n'est pas muet : chaque lot rendu relance sa
//! patience.

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::io;
use std::ops::ControlFlow;
use std::os::windows::io::AsRawHandle;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::IO::CancelSynchronousIo;
use windows::Win32::System::Threading::{INFINITE, WaitForSingleObject};

use recif_core::chemin::lettre_du_chemin;

use crate::disques::designe;
pub use crate::erreurs::{dit_introuvable, dit_muet};
use crate::incidents::signaler;

/// Ce qu'un appel de Windows peut prendre avant d'être annulé. Windows, seul, en met vingt et une
/// à dire une adresse injoignable (mesuré).
pub const PATIENCE: Duration = Duration::from_secs(10);

/// Les fils d'un même partage dans un appel de Windows, au plus.
pub const FILS_AU_PLUS: usize = 2;

/// Après la demande d'annulation, le temps laissé à l'appel pour revenir avant d'abandonner son fil.
const SURSIS: Duration = Duration::from_millis(500);

/// Une demande d'annulation faite entre deux appels du même fil n'annule rien : elle se répète à ce pas.
const RELANCE: Duration = Duration::from_millis(20);

/// Les lots qui attendent leur lecteur, au plus.
const LOTS_EN_ATTENTE: usize = 4;

/// Un partage, quel que soit le chemin qui y mène : `\\machine\partage`, en minuscules.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Partage(String);

impl Partage {
    /// La découverte du voisinage ne vise encore aucun partage. Même limite de fils, sous
    /// une clé distincte de tous les chemins UNC.
    pub(crate) fn voisinage() -> Self {
        Self("Réseau".into())
    }

    fn nouveau(machine: &str, partage: &str) -> Self {
        Self(format!(r"\\{machine}\{partage}").to_lowercase())
    }

    /// Celui que désigne une lettre, d'après ce que dit `QueryDosDeviceW` : `\Device\…\;Z:…\machine\partage` pour un
    /// lecteur réseau, `\??\UNC\machine\partage\…` pour un `subst`.
    fn de_l_appareil(cible: &str) -> Option<Self> {
        let mut noms = nom_de_l_appareil(cible)?
            .split('\\')
            .filter(|nom| !nom.is_empty());
        Some(Self::nouveau(noms.next()?, noms.next()?))
    }
}

/// `machine\partage`, et le dossier du partage où mène la lettre s'il y en a un.
fn nom_de_l_appareil(cible: &str) -> Option<&str> {
    match cible.strip_prefix(r"\??\UNC\") {
        Some(reste) => Some(reste),
        None => Some(cible.rsplit_once(r"\;")?.1.split_once('\\')?.1),
    }
}

/// Le partage où mène `chemin`, par son nom ou par une lettre ; `None` pour un disque de ce PC. Ne demande rien au
/// réseau. Un lien d'un disque vers un partage ne se voit pas.
pub fn partage_de(chemin: &Path) -> Option<Partage> {
    let Some(Component::Prefix(prefixe)) = chemin.components().next() else {
        return None;
    };
    match prefixe.kind() {
        Prefix::UNC(machine, partage) | Prefix::VerbatimUNC(machine, partage) => Some(
            Partage::nouveau(&machine.to_string_lossy(), &partage.to_string_lossy()),
        ),
        Prefix::Disk(_) | Prefix::VerbatimDisk(_) => {
            // Une lettre de `subst` peut en désigner une autre, qui ne désigne qu'un disque ou un partage.
            let cible = designe(prefixe_en_lettre(prefixe.kind())?)?;
            let suite = cible.strip_prefix(r"\??\").and_then(lettre_du_chemin);
            match suite {
                Some(lettre) => Partage::de_l_appareil(&designe(lettre)?),
                None => Partage::de_l_appareil(&cible),
            }
        }
        _ => None,
    }
}

fn prefixe_en_lettre(prefixe: Prefix) -> Option<char> {
    match prefixe {
        Prefix::Disk(lettre) | Prefix::VerbatimDisk(lettre) => {
            Some(char::from(lettre).to_ascii_uppercase())
        }
        _ => None,
    }
}

/// `chemin`, écrit par le nom de son partage plutôt que par la lettre d'un lecteur réseau ; `None` s'il n'est pas sous une
/// telle lettre.
pub(crate) fn par_son_nom(chemin: &Path) -> Option<PathBuf> {
    let mut suite = chemin.components();
    let Component::Prefix(prefixe) = suite.next()? else {
        return None;
    };
    let lettre = prefixe_en_lettre(prefixe.kind())?;
    sous_l_appareil(&designe(lettre)?, suite.as_path())
}

/// `reste`, écrit par le nom de ce que désigne une lettre (voir [`Partage::de_l_appareil`]).
fn sous_l_appareil(cible: &str, reste: &Path) -> Option<PathBuf> {
    let nom = nom_de_l_appareil(cible)?.trim_end_matches('\\');
    let reste = reste.strip_prefix(r"\").unwrap_or(reste);
    Some(Path::new(&format!(r"\\{nom}\")).join(reste))
}

/// Le partage n'a pas répondu à temps, ou deux fils l'attendent déjà.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Muet;

impl fmt::Display for Muet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Ce partage ne répond pas")
    }
}

impl std::error::Error for Muet {}

impl From<Muet> for io::Error {
    fn from(muet: Muet) -> Self {
        Self::new(io::ErrorKind::TimedOut, muet)
    }
}

/// Fait `travail`, un appel de Windows sur `partage`, sur un fil à lui, et rend son résultat ; `Err` s'il dure plus de
/// `delai`, ou si le partage retient déjà assez de fils. À appeler sur un ouvrier : il attend.
pub fn borner<T: Send + 'static>(
    partage: &Partage,
    delai: Duration,
    travail: impl FnOnce() -> T + Send + 'static,
) -> Result<T, Muet> {
    suivre(
        partage,
        delai,
        move |_: &Souffle<(), T>| travail(),
        &mut |()| ControlFlow::Continue(()),
    )
}

/// [`borner`], pour un travail en plusieurs appels : chaque lot qu'il remet ([`Souffle::remettre`]) va à `recevoir`, sur
/// le fil de l'appelant, et relance la patience. `recevoir` peut arrêter le travail, dont le résultat est rendu.
pub(crate) fn suivre<L: Send + 'static, T: Send + 'static>(
    partage: &Partage,
    delai: Duration,
    travail: impl FnOnce(&Souffle<L, T>) -> T + Send + 'static,
    recevoir: &mut dyn FnMut(L) -> ControlFlow<()>,
) -> Result<T, Muet> {
    let corps = move |souffle: Souffle<L, T>| {
        let rendu = travail(&souffle);
        souffle.finir(rendu);
    };
    match mener("recif-partage", Some(partage), delai, corps, recevoir) {
        Ok((rendu, _)) => Ok(rendu),
        Err(e) => {
            if !dit_muet(&e) {
                signaler(format_args!(
                    "Un fil pour lire un partage n'a pas pu naître : {e}"
                ));
            }
            Err(Muet)
        }
    }
}

/// Mène `corps` sur un fil neuf nommé `nom`, et attend ce qu'il rend par [`Souffle::finir`] ; le fil peut continuer
/// ensuite. Sans `partage`, l'attente n'a pas de fin et rien ne se compte. Une erreur dit un partage muet ([`dit_muet`]), ou
/// un fil qui n'a pas pu naître.
pub(crate) fn mener<L: Send + 'static, T: Send + 'static>(
    nom: &str,
    partage: Option<&Partage>,
    delai: Duration,
    corps: impl FnOnce(Souffle<L, T>) + Send + 'static,
    recevoir: &mut dyn FnMut(L) -> ControlFlow<()>,
) -> io::Result<(T, JoinHandle<()>)> {
    let place = partage.map(|p| Place::prendre(p, delai)).transpose()?;
    let marche = Arc::new(Mutex::new(Marche {
        appel_depuis: place.as_ref().map(|_| Instant::now()),
        place,
        arret: false,
        renonce: false,
        muet: false,
    }));
    let (envoi, recus) = mpsc::sync_channel(LOTS_EN_ATTENTE);
    let souffle = Souffle {
        envoi: envoi.clone(),
        marche: Arc::clone(&marche),
        partage: partage.cloned(),
        delai,
    };
    let fil = thread::Builder::new().name(nom.to_owned()).spawn({
        let marche = Arc::clone(&marche);
        move || {
            let fini = catch_unwind(AssertUnwindSafe(|| corps(souffle)));
            drop(verrouiller(&marche).place.take());
            if let Err(panique) = fini {
                let _ = envoi.send(Message::Panique(panique));
            }
        }
    })?;
    let mut arrete = false;
    loop {
        let depuis = verrouiller(&marche).appel_depuis;
        let reste = depuis.map_or(delai, |d| delai.saturating_sub(d.elapsed()));
        let recu = match partage {
            Some(_) => recus.recv_timeout(reste),
            None => recus.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match recu {
            Ok(Message::Lot(lot)) => {
                if !arrete && recevoir(lot).is_break() {
                    arrete = true;
                    verrouiller(&marche).arret = true;
                }
            }
            Ok(Message::Fin(rendu)) => {
                let muet = verrouiller(&marche).muet;
                return if muet {
                    Err(Muet.into())
                } else {
                    Ok((rendu, fil))
                };
            }
            Ok(Message::Panique(panique)) => resume_unwind(panique),
            Err(RecvTimeoutError::Disconnected) => return Err(Muet.into()),
            Err(RecvTimeoutError::Timeout) => {
                if verrouiller(&marche).renoncer_apres(delai) {
                    renoncer(&fil, &marche, &recus);
                    return Err(Muet.into());
                }
            }
        }
    }
}

/// Demande à Windows de rendre l'appel en cours de `fil`, et lui laisse un sursis ; au-delà, le fil reste compté jusqu'à
/// son retour, et ce qu'il tient reste à lui.
fn renoncer<L, T>(fil: &JoinHandle<()>, marche: &Mutex<Marche>, recus: &Receiver<Message<L, T>>) {
    let fin = Instant::now() + SURSIS;
    while Instant::now() < fin {
        annuler(fil);
        match recus.recv_timeout(RELANCE) {
            Ok(Message::Lot(_)) | Err(RecvTimeoutError::Timeout) => {}
            Ok(Message::Fin(_) | Message::Panique(_)) | Err(RecvTimeoutError::Disconnected) => {
                return;
            }
        }
    }
    if let Some(place) = &mut verrouiller(marche).place {
        place.abandonner();
    }
}

/// Attend la fin de `fil`, `delai` au plus, puis le temps d'une annulation. Faux s'il ne finit pas : il est lâché, et ce
/// qu'il tient reste à lui.
pub(crate) fn rejoindre(fil: JoinHandle<()>, delai: Duration) -> bool {
    if !finit_en(&fil, delai) {
        let fin = Instant::now() + SURSIS;
        loop {
            annuler(&fil);
            if finit_en(&fil, RELANCE) {
                break;
            }
            if Instant::now() >= fin {
                return false;
            }
        }
    }
    let _ = fil.join();
    true
}

fn finit_en(fil: &JoinHandle<()>, delai: Duration) -> bool {
    let ms = u32::try_from(delai.as_millis()).unwrap_or(INFINITE - 1);
    // SAFETY: la poignée du fil est tenue par `fil` pendant l'attente.
    unsafe { WaitForSingleObject(HANDLE(fil.as_raw_handle()), ms) == WAIT_OBJECT_0 }
}

/// Demande à Windows d'annuler l'appel bloquant en cours de `fil`, sans attendre qu'il revienne.
fn annuler<T>(fil: &JoinHandle<T>) {
    // SAFETY: la poignée du fil est tenue par `fil`, avec tous les droits de celui qui l'a créé.
    let _ = unsafe { CancelSynchronousIo(HANDLE(fil.as_raw_handle())) };
}

enum Message<L, T> {
    Lot(L),
    Fin(T),
    Panique(Box<dyn std::any::Any + Send>),
}

/// Ce que l'appelant et le fil savent l'un de l'autre.
struct Marche {
    /// Depuis quand le fil est dans un appel ; `None` quand il attend une place, ou son lecteur.
    appel_depuis: Option<Instant>,
    place: Option<Place>,
    /// L'appelant ne veut plus de lots.
    arret: bool,
    /// L'appelant n'attend plus rien, pas même le résultat.
    renonce: bool,
    /// Le fil n'a plus trouvé de place entre deux appels.
    muet: bool,
}

impl Marche {
    /// Renonce si l'appel en cours dure depuis `delai`. D'un seul tenant : un fil qui finit au même moment est attendu, ou
    /// sait qu'il ne l'est plus.
    fn renoncer_apres(&mut self, delai: Duration) -> bool {
        self.renonce = (self.appel_depuis).is_some_and(|depuis| depuis.elapsed() >= delai);
        self.arret |= self.renonce;
        self.renonce
    }
}

/// Le côté du fil : par où il rend ses lots, puis son résultat.
pub(crate) struct Souffle<L, T> {
    envoi: SyncSender<Message<L, T>>,
    marche: Arc<Mutex<Marche>>,
    partage: Option<Partage>,
    delai: Duration,
}

impl<L, T> Souffle<L, T> {
    /// Remet un lot, puis laisse passer, dans l'ordre, ceux qui attendent déjà le même partage. `Break` : ne plus rien demander à Windows,
    /// personne n'attend la suite ou le partage est devenu muet.
    pub(crate) fn remettre(&self, lot: L) -> ControlFlow<()> {
        verrouiller(&self.marche).appel_depuis = None;
        if self.envoi.send(Message::Lot(lot)).is_err() {
            return ControlFlow::Break(());
        }
        let mut marche = verrouiller(&self.marche);
        if marche.arret {
            return ControlFlow::Break(());
        }
        let Some(partage) = &self.partage else {
            return ControlFlow::Continue(());
        };
        if quelqu_un_attend(partage) {
            let place = marche.place.take();
            drop(marche);
            drop(place);
            let reprise = Place::prendre(partage, self.delai);
            marche = verrouiller(&self.marche);
            match reprise {
                Ok(place) => marche.place = Some(place),
                Err(Muet) => {
                    marche.muet = true;
                    return ControlFlow::Break(());
                }
            }
            if marche.arret {
                return ControlFlow::Break(());
            }
        }
        marche.appel_depuis = Some(Instant::now());
        ControlFlow::Continue(())
    }

    /// Rend le résultat à l'appelant et la place au partage. Faux si l'appelant a renoncé : ce que le fil tient n'est
    /// plus attendu.
    pub(crate) fn finir(&self, rendu: T) -> bool {
        let mut marche = verrouiller(&self.marche);
        marche.appel_depuis = None;
        let attendu = !marche.renonce;
        let mut rendue = None;
        if attendu {
            rendue = marche.place.take();
        } else if let Some(place) = &mut marche.place {
            // Ce qu'il tient peut encore le retenir en se fermant : il compte jusqu'à sa fin, sans que personne l'attende.
            place.abandonner();
        }
        drop(marche);
        drop(rendue);
        self.envoi.send(Message::Fin(rendu)).is_ok() && attendu
    }
}

/// Un fil compté dans un partage, jusqu'à son lâcher.
pub(crate) struct Place {
    partage: Partage,
    abandonnee: bool,
}

/// Les fils d'un partage.
struct Compte {
    pris: usize,
    /// Ceux que plus personne n'attend.
    abandonnes: usize,
    /// Ceux qui attendent une place, par ordre d'arrivée.
    file: VecDeque<u64>,
    prochain: u64,
    /// La dernière fois qu'un appel y est revenu de lui-même.
    signe_de_vie: Instant,
}

#[derive(Default)]
struct Comptes {
    partages: Mutex<HashMap<Partage, Compte>>,
    change: Condvar,
}

static COMPTES: LazyLock<Comptes> = LazyLock::new(Comptes::default);

impl Comptes {
    fn verrou(&self) -> MutexGuard<'_, HashMap<Partage, Compte>> {
        self.partages.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn compte<'a>(comptes: &'a mut HashMap<Partage, Compte>, partage: &Partage) -> &'a mut Compte {
    comptes.entry(partage.clone()).or_insert_with(|| Compte {
        pris: 0,
        abandonnes: 0,
        file: VecDeque::new(),
        prochain: 0,
        signe_de_vie: Instant::now(),
    })
}

fn quelqu_un_attend(partage: &Partage) -> bool {
    (COMPTES.verrou().get(partage)).is_some_and(|compte| !compte.file.is_empty())
}

impl Place {
    /// Une place dans `partage`, à son tour. Tant que ceux qui y sont avancent, elle s'attend ; après `delai` sans que
    /// rien n'y revienne, ou si plus personne n'attend ceux qui y sont, elle est refusée.
    fn prendre(partage: &Partage, delai: Duration) -> Result<Self, Muet> {
        let debut = Instant::now();
        let mut comptes = COMPTES.verrou();
        let numero = {
            let compte = compte(&mut comptes, partage);
            compte.prochain += 1;
            compte.file.push_back(compte.prochain);
            compte.prochain
        };
        let prise = loop {
            let compte = compte(&mut comptes, partage);
            let libre = compte.pris < FILS_AU_PLUS;
            if libre && compte.file.front() == Some(&numero) {
                compte.pris += 1;
                break Ok(Self {
                    partage: partage.clone(),
                    abandonnee: false,
                });
            }
            let reste = delai.saturating_sub(compte.signe_de_vie.max(debut).elapsed());
            if compte.abandonnes >= FILS_AU_PLUS || (!libre && reste.is_zero()) {
                break Err(Muet);
            }
            // Libre, elle est à un plus ancien, qui s'éveille.
            let attente = if libre { RELANCE } else { reste };
            comptes = (COMPTES.change.wait_timeout(comptes, attente))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        };
        compte(&mut comptes, partage).file.retain(|&n| n != numero);
        drop(comptes);
        // Le suivant de la file passe en tête.
        COMPTES.change.notify_all();
        prise
    }

    /// Celle d'un fil déjà en route, que plus personne n'attend : elle compte, même en trop.
    pub(crate) fn d_un_abandon(partage: &Partage) -> Self {
        compte(&mut COMPTES.verrou(), partage).pris += 1;
        let mut place = Self {
            partage: partage.clone(),
            abandonnee: false,
        };
        place.abandonner();
        place
    }

    fn abandonner(&mut self) {
        if std::mem::replace(&mut self.abandonnee, true) {
            return;
        }
        compte(&mut COMPTES.verrou(), &self.partage).abandonnes += 1;
        COMPTES.change.notify_all();
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut comptes = COMPTES.verrou();
        let compte = compte(&mut comptes, &self.partage);
        compte.pris -= 1;
        if self.abandonnee {
            compte.abandonnes -= 1;
        } else {
            compte.signe_de_vie = Instant::now();
        }
        if compte.pris == 0 && compte.file.is_empty() {
            comptes.remove(&self.partage);
        }
        drop(comptes);
        COMPTES.change.notify_all();
    }
}

fn verrouiller(marche: &Mutex<Marche>) -> MutexGuard<'_, Marche> {
    marche.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Les fils que `partage` retient et que plus personne n'attend.
#[cfg(test)]
pub(crate) fn abandonnes(partage: &Partage) -> usize {
    (COMPTES.verrou().get(partage)).map_or(0, |compte| compte.abandonnes)
}

#[cfg(test)]
mod tests;
