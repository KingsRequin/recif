//! Les messages et les minuteries du fil du crochet. Windows n'appelle le crochet que pendant que ce fil attend un
//! message (`GetMessageW`) : il ne fait donc rien d'autre de long.

use std::cell::Cell;
use std::io;

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetMessageW, KillTimer, MSG, PM_NOREMOVE, PM_REMOVE, PeekMessageW, PostThreadMessageW,
    SetTimer, WM_APP, WM_TIMER,
};

use super::Numero;

/// Ce que le fil a à faire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Signal {
    /// Le crochet a pris un Win+E.
    WinE,
    /// La fenêtre de cette demande se voit.
    Montree(Numero),
    /// Retirer le crochet et en poser un neuf.
    Relever,
    /// Le rappel a paniqué.
    Panne,
    /// Cette minuterie a sonné ; elle est désarmée.
    Sonnerie(Minuterie),
    /// Retirer le crochet et finir.
    Fin,
}

/// Aucune ne vit au repos : elles ne s'arment qu'à un Win+E.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Minuterie {
    /// Oublier un E avalé dont le relâchement ne vient pas.
    Oubli,
    /// Ouvrir l'Explorateur à la place d'une fenêtre qui ne vient pas.
    Filet,
}

const MINUTERIES: [Minuterie; 2] = [Minuterie::Oubli, Minuterie::Filet];

const WIN_E: u32 = WM_APP + 1;
const MONTREE: u32 = WM_APP + 2;
const RELEVER: u32 = WM_APP + 3;
const PANNE: u32 = WM_APP + 4;
const FIN: u32 = WM_APP + 5;

thread_local! {
    /// Les numéros que Windows a donnés aux minuteries de ce fil ; 0, désarmée.
    static NUMEROS: [Cell<usize>; 2] = const { [Cell::new(0), Cell::new(0)] };
}

/// Prépare ce fil à recevoir des messages et le rend prioritaire ; rend son numéro, à qui les poster.
pub(super) fn ouvrir_la_file() -> u32 {
    let mut message = MSG::default();
    // SAFETY: structure locale ; l'appel crée la file du fil, sans rien en retirer. La priorité n'est que celle de ce
    // fil ; refusée, il garde l'ordinaire.
    unsafe {
        let _ = PeekMessageW(&mut message, None, WM_APP, WM_APP, PM_NOREMOVE);
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        GetCurrentThreadId()
    }
}

/// Poste `signal` au fil `numero_du_fil`. Faux si le fil est fini, ou sa file pleine. Une sonnerie ne se poste pas.
pub(super) fn poster(numero_du_fil: u32, signal: Signal) -> bool {
    let (message, valeur) = match signal {
        Signal::WinE => (WIN_E, 0),
        Signal::Montree(Numero(n)) => (MONTREE, n as usize),
        Signal::Relever => (RELEVER, 0),
        Signal::Panne => (PANNE, 0),
        Signal::Fin => (FIN, 0),
        Signal::Sonnerie(_) => return false,
    };
    // SAFETY: message à nous, sans pointeur. Le numéro ne désigne que notre fil : `Ecoute` en garde la poignée, et
    // Windows ne redonne pas le numéro d'un fil dont une poignée reste ouverte.
    unsafe { PostThreadMessageW(numero_du_fil, message, WPARAM(valeur), LPARAM(0)) }.is_ok()
}

/// [`poster`], au fil qui appelle.
pub(super) fn poster_ici(signal: Signal) -> bool {
    // SAFETY: simple lecture.
    poster(unsafe { GetCurrentThreadId() }, signal)
}

/// Arme une minuterie de ce fil, ou la fait repartir de zéro.
/// Faux si Windows la refuse ; celle d'avant, s'il y en avait une, garde son heure.
pub(super) fn armer(minuterie: Minuterie, ms: u32) -> bool {
    NUMEROS.with(|numeros| {
        let numero = &numeros[minuterie as usize];
        // SAFETY: minuterie de ce fil, sans fenêtre ni procédure : elle arrive en `WM_TIMER`. Un numéro encore armé
        // remplace la sienne ; 0 en crée une.
        let neuf = unsafe { SetTimer(None, numero.get(), ms, None) };
        if neuf != 0 {
            numero.set(neuf);
        }
        neuf != 0
    })
}

pub(super) fn desarmer(minuterie: Minuterie) {
    let numero = NUMEROS.with(|numeros| numeros[minuterie as usize].take());
    if numero != 0 {
        // SAFETY: une minuterie de ce fil, posée par `armer`.
        let _ = unsafe { KillTimer(None, numero) };
    }
}

/// Le prochain signal. Les autres messages, `WM_QUIT` compris, sont ignorés : seul [`Signal::Fin`] arrête le fil.
pub(super) fn attendre() -> io::Result<Signal> {
    let mut message = MSG::default();
    loop {
        // SAFETY: structure locale complète ; seuls les messages de ce fil se lisent.
        if unsafe { GetMessageW(&mut message, None, 0, 0) }.0 == -1 {
            return Err(io::Error::last_os_error());
        }
        if let Some(signal) = lire(&message) {
            return Ok(signal);
        }
    }
}

/// Un signal déjà dans la file de ce fil, sans attendre. Les sonneries y restent.
pub(super) fn restant() -> Option<Signal> {
    let mut message = MSG::default();
    // SAFETY: structure locale complète ; seuls les messages de ce fil se lisent.
    while unsafe { PeekMessageW(&mut message, None, WIN_E, FIN, PM_REMOVE) }.as_bool() {
        // `WM_QUIT` vient malgré les bornes : il est ignoré, comme dans `attendre`.
        if let Some(signal) = lire(&message) {
            return Some(signal);
        }
    }
    None
}

fn lire(message: &MSG) -> Option<Signal> {
    let valeur = message.wParam.0;
    Some(match message.message {
        WIN_E => Signal::WinE,
        MONTREE => Signal::Montree(Numero(valeur as u32)),
        RELEVER => Signal::Relever,
        PANNE => Signal::Panne,
        FIN => Signal::Fin,
        WM_TIMER => Signal::Sonnerie(sonnerie(valeur)?),
        _ => return None,
    })
}

/// La minuterie de ce numéro, désarmée : Windows la ferait sonner sans fin.
fn sonnerie(numero: usize) -> Option<Minuterie> {
    let minuterie = MINUTERIES
        .into_iter()
        .find(|m| numero != 0 && NUMEROS.with(|n| n[*m as usize].get()) == numero)?;
    desarmer(minuterie);
    Some(minuterie)
}
