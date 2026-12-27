//! Les hôtes de Windows (`prevhost.exe`), qui chargent la DLL d'un gestionnaire d'aperçu à la place de
//! Récif (`.msg`). L'Explorateur en a du même nom, et Windows peut donner le même aux deux : le nôtre se
//! reconnaît à la fenêtre qu'il a mise dans la fenêtre enfant. Avant elle, rien ne le dit, et rien ne
//! s'arrête.
//!
//! Sans document, il ne finit pas de lui-même (plus de 10 min, 96 Mo) : né de l'aperçu, il est arrêté quand
//! Récif lâche ses documents. Il ne fait que lire : rien ne s'y perd.

use std::ffi::c_void;
use std::mem;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Threading::TerminateProcess;

use super::fenetres::{enfants, premier_rang, processus_de};
use super::garde::Programme;
use super::processus::{Ouvert, ProcessusVu, processus};
use super::serveurs;

/// Un hôte arrêté finit en quelques millisecondes ; sur un processeur saturé, en plus de 4 s (mesuré).
const DEPART: Duration = Duration::from_secs(1);

/// Un hôte né de l'aperçu ; sa poignée tient son numéro.
struct Ne {
    nom: String,
    pid: u32,
    ouvert: Ouvert,
}

static NES: Mutex<Vec<Ne>> = Mutex::new(Vec::new());
/// Les hôtes arrêtés qui tardent à finir.
static PARTANTS: Mutex<Vec<(String, Ouvert)>> = Mutex::new(Vec::new());
static DEMANDES: Mutex<Demandes> = Mutex::new(Demandes(Vec::new()));

/// Par nom d'hôte, l'heure de la première demande depuis le dernier congé d'un tel hôte. Celui qu'un message
/// refusé a fait naître n'a pas de fenêtre ; il sert le suivant, qui le fait reconnaître.
#[derive(Default)]
pub(super) struct Demandes(Vec<(String, u64)>);

impl Demandes {
    /// Un hôte `nom` est demandé à cette `heure` ; rend celle de la première demande.
    pub fn demander(&mut self, nom: &str, heure: u64) -> u64 {
        if let Some((_, premiere)) = self.0.iter().find(|(connu, _)| connu == nom) {
            return *premiere;
        }
        self.0.push((nom.into(), heure));
        heure
    }

    /// Un hôte `nom` est congédié : le suivant naîtra d'une autre demande.
    pub fn oublier(&mut self, nom: &str) {
        self.0.retain(|(connu, _)| connu != nom);
    }
}

fn prendre<T>(etat: &Mutex<T>) -> MutexGuard<'_, T> {
    etat.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Un hôte `nom` est demandé à cette `heure` ; rend celle avant laquelle il n'est pas né de l'aperçu.
pub(super) fn demander(nom: &str, heure: u64) -> u64 {
    prendre(&DEMANDES).demander(nom, heure)
}

/// Retient l'hôte qui sert le document à l'instant, s'il est né de l'aperçu.
pub(super) fn reperer(programme: &Programme) {
    let Some(enfant) = programme.hote_dans else {
        return;
    };
    let mut nes = prendre(&NES);
    nes.retain(|ne| !ne.ouvert.attendre(Duration::ZERO));
    for (pid, ouvert) in les_notres(&programme.nom, enfant) {
        let ne_de_nous = ouvert.naissance().is_some_and(|ne| ne >= programme.depuis);
        if ne_de_nous && nes.iter().all(|connu| connu.pid != pid) {
            let nom = programme.nom.clone();
            nes.push(Ne { nom, pid, ouvert });
        }
    }
}

/// Arrête les hôtes nés de l'aperçu, sauf ceux qui dessinent chez un autre : le prochain congé les reverra.
/// `libre` dit, avant chacun, si plus aucun document ne se montre.
pub(super) fn congedier(libre: impl Fn() -> bool) {
    let mut nes = prendre(&NES);
    let restent = mem::take(&mut *nes).into_iter().filter_map(|ne| {
        if ne.ouvert.attendre(Duration::ZERO) {
            return None;
        }
        // Sa fenêtre reste parfois dans la nôtre, vide.
        if !ne_sert_que(std::process::id(), &porteurs(ne.pid)) || !libre() {
            return Some(ne);
        }
        let Ne { nom, pid, ouvert } = ne;
        let refuse = arreter_celui(&nom, ouvert).err()?;
        Some(Ne {
            nom,
            pid,
            ouvert: refuse,
        })
    });
    *nes = restent.collect();
}

/// Arrête cet hôte `nom`, qui ne sert que Récif, et l'attend un peu ; refusé, le rend.
fn arreter_celui(nom: &str, ouvert: Ouvert) -> Result<(), Ouvert> {
    let arrete = oublier_une_fois_arrete(&DEMANDES, nom, || {
        // SAFETY: notre poignée, vivante ; l'hôte ne montre rien à personne d'autre.
        unsafe { TerminateProcess(ouvert.poignee(), 1) }.is_ok() || ouvert.attendre(Duration::ZERO)
    });
    if !arrete {
        return Err(ouvert);
    }
    if !ouvert.attendre(DEPART) {
        retenir_le_partant(nom, ouvert);
    }
    Ok(())
}

/// Arrête un hôte `nom` par `arret`, qui dit si c'est fait : la demande dont il est né s'oublie alors. Sans
/// cela, l'hôte d'une autre appli né depuis passerait pour le nôtre.
pub(super) fn oublier_une_fois_arrete(
    demandes: &Mutex<Demandes>,
    nom: &str,
    arret: impl FnOnce() -> bool,
) -> bool {
    let arrete = arret();
    if arrete {
        prendre(demandes).oublier(nom);
    }
    arrete
}

/// L'hôte `nom` est arrêté, et tarde à finir : le prochain document que servirait un hôte de ce nom l'attend.
pub(super) fn retenir_le_partant(nom: &str, ouvert: Ouvert) {
    prendre(&PARTANTS).push((nom.into(), ouvert));
}

/// Attend, `delai` au plus en tout, que les hôtes `nom` arrêtés aient fini : le message suivant ne doit pas
/// naître dans l'un d'eux. Passé ce délai, ils ne se font plus attendre.
pub(super) fn attendre_le_depart(nom: &str, delai: Duration) {
    let debut = Instant::now();
    // Le verrou tenu : une autre fenêtre qui demande cet hôte attend aussi.
    prendre(&PARTANTS).retain(|(connu, ouvert)| {
        if connu != nom {
            return true;
        }
        ouvert.attendre(delai.saturating_sub(debut.elapsed()));
        false
    });
}

/// Arrête l'hôte `nom` qui dessine dans la fenêtre `enfant`, s'il ne sert que Récif. Les autres documents
/// qu'il servait l'apprennent.
pub(super) fn arreter(nom: &str, enfant: isize) {
    for (pid, ouvert) in les_notres(nom, enfant) {
        // Lus avant : ses fenêtres partent avec lui.
        let servis = serveurs::servis_dans(nom, |fenetre| dans(fenetre).contains(&pid));
        if arreter_celui(nom, ouvert).is_ok() {
            serveurs::perdre(servis);
        }
    }
}

/// Les hôtes `nom` qui dessinent dans la fenêtre `enfant`, et ne servent que Récif : un seul, en général.
pub(super) fn les_notres(nom: &str, enfant: isize) -> Vec<(u32, Ouvert)> {
    let mut pids = dans(enfant);
    pids.sort_unstable();
    pids.dedup();
    // Leurs poignées d'abord : tenu, un numéro ne passe plus à un autre.
    let mut ouverts: Vec<_> = pids
        .into_iter()
        .filter_map(|pid| Some((pid, Ouvert::nouveau(pid)?)))
        .collect();
    let notres = choisir(
        nom,
        std::process::id(),
        &processus(),
        &dans(enfant),
        porteurs,
    );
    ouverts.retain(|(pid, _)| notres.contains(pid));
    ouverts
}

/// Parmi les processus `vus`, les hôtes `nom` à Récif, le processus `nous` : ils dessinent `dans` notre
/// fenêtre enfant, et leurs `porteurs` disent qu'ils ne dessinent chez personne d'autre.
pub(super) fn choisir(
    nom: &str,
    nous: u32,
    vus: &[ProcessusVu],
    dans: &[u32],
    porteurs: impl Fn(u32) -> Vec<u32>,
) -> Vec<u32> {
    vus.iter()
        .filter(|p| p.nom == nom && p.pid != nous && dans.contains(&p.pid))
        .map(|p| p.pid)
        .filter(|&pid| ne_sert_que(nous, &porteurs(pid)))
        .collect()
}

fn ne_sert_que(nous: u32, porteurs: &[u32]) -> bool {
    porteurs.iter().all(|&porteur| porteur == nous)
}

/// Les processus des fenêtres portées par `enfant`.
fn dans(enfant: isize) -> Vec<u32> {
    enfants(HWND(enfant as *mut c_void))
        .map(processus_de)
        .collect()
}

/// Les processus des fenêtres de premier rang où `pid` a mis les siennes.
fn porteurs(pid: u32) -> Vec<u32> {
    premier_rang()
        .into_iter()
        .filter(|&hwnd| enfants(hwnd).any(|enfant| processus_de(enfant) == pid))
        .map(processus_de)
        .filter(|&porteur| porteur != pid)
        .collect()
}
