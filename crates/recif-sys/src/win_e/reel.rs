//! Le vrai clavier : le crochet de Windows, l'état des touches, l'appli de devant.

use std::cell::Cell;
use std::ffi::c_void;
use std::io;

use windows::Win32::Foundation::{CloseHandle, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_CONTROL, VK_E, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetForegroundWindow, GetWindowThreadProcessId, HC_ACTION, HHOOK,
    KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLKHF_UP, SetWindowsHookExW, UnhookWindowsHookEx,
    WH_KEYBOARD_LL,
};
use windows::core::PWSTR;

use super::ETAT;
use super::boucle::{self, Minuterie, Signal};
use super::juger::Modificateurs;
use super::rappel::{Brut, E, Systeme, recevoir};
use crate::erreurs::erreur_io;

const _: () = assert!(E == VK_E.0 as u32);

/// Un code virtuel que Windows n'attribue à aucune touche.
const TOUCHE_NEUTRE: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);

thread_local! {
    /// Le crochet posé par ce fil ; 0, aucun.
    static CROCHET: Cell<isize> = const { Cell::new(0) };
}

/// Le clavier du PC. Son crochet appartient au fil qui le pose.
pub(super) struct Windows;

/// Arrête un essai qui écouterait ou simulerait le vrai clavier.
#[cfg(any(test, feature = "garde-essais"))]
#[track_caller]
pub(super) fn garde_du_clavier() {
    #[cfg(test)]
    if ACCORD.load(std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    panic!("garde-essais : un essai allait écouter ou simuler le vrai clavier");
}

/// Levé par le seul essai du vrai clavier (`tests/reel.rs`), que l'utilisateur a accepté.
#[cfg(test)]
pub(super) static ACCORD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn tenue(touche: VIRTUAL_KEY) -> bool {
    // SAFETY: simple lecture. Refusée (fenêtre d'administrateur devant), elle rend 0 : la touche Windows n'est alors
    // pas tenue non plus, et E passe.
    unsafe { GetAsyncKeyState(touche.0.into()) < 0 }
}

impl Systeme for Windows {
    fn poser(&self) -> io::Result<()> {
        #[cfg(any(test, feature = "garde-essais"))]
        garde_du_clavier();
        // SAFETY: le module de l'exe, qui vit autant que le processus ; `rappel` ne vise que ce fil, qui sert ses
        // messages.
        let crochet = unsafe {
            let module = GetModuleHandleW(None).map_err(erreur_io)?;
            SetWindowsHookExW(WH_KEYBOARD_LL, Some(rappel), Some(module.into()), 0)
        }
        .map_err(erreur_io)?;
        CROCHET.set(crochet.0 as isize);
        Ok(())
    }

    fn retirer(&self) {
        let crochet = CROCHET.take();
        if crochet != 0 {
            // En échec, Windows l'avait déjà retiré : c'est ce que la relève répare.
            // SAFETY: crochet posé par ce fil, retiré une fois.
            let _ = unsafe { UnhookWindowsHookEx(HHOOK(crochet as *mut c_void)) };
        }
    }

    fn restant(&self) -> Option<Signal> {
        boucle::restant()
    }

    fn envoyer_la_touche_neutre(&self) {
        #[cfg(any(test, feature = "garde-essais"))]
        garde_du_clavier();
        let touche = |drapeaux: KEYBD_EVENT_FLAGS| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: TOUCHE_NEUTRE,
                    dwFlags: drapeaux,
                    ..Default::default()
                },
            },
        };
        let entrees = [touche(KEYBD_EVENT_FLAGS(0)), touche(KEYEVENTF_KEYUP)];
        // Refusée, Démarrer s'ouvrira en plus : rien d'autre à faire.
        // SAFETY: deux entrées complètes, de la taille annoncée.
        unsafe { SendInput(&entrees, size_of::<INPUT>() as i32) };
    }

    fn tenues(&self) -> Modificateurs {
        Modificateurs {
            windows: tenue(VK_LWIN) || tenue(VK_RWIN),
            ctrl: tenue(VK_CONTROL),
            maj: tenue(VK_SHIFT),
            alt: tenue(VK_MENU),
            e: tenue(VK_E),
        }
    }

    fn exe_de_devant(&self, place: &mut [u16]) -> usize {
        let mut processus = 0;
        // SAFETY: simples lectures ; sans fenêtre devant, le numéro reste 0.
        unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut processus)) };
        if processus == 0 {
            return 0;
        }
        // SAFETY: numéro que Windows vérifie ; la poignée est fermée ci-dessous.
        let Ok(poignee) =
            (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, processus) })
        else {
            return 0;
        };
        let mut longueur = place.len() as u32;
        // SAFETY: `place` a la longueur annoncée ; poignée ouverte à l'instant, fermée une fois.
        let lu = unsafe {
            let debut = PWSTR(place.as_mut_ptr());
            let lu = QueryFullProcessImageNameW(poignee, PROCESS_NAME_WIN32, debut, &mut longueur);
            let _ = CloseHandle(poignee);
            lu
        };
        if lu.is_ok() { longueur as usize } else { 0 }
    }

    fn maintenant(&self) -> u32 {
        // SAFETY: simple lecture.
        unsafe { GetTickCount() }
    }

    fn poster(&self, signal: Signal) -> bool {
        boucle::poster_ici(signal)
    }

    fn armer(&self, minuterie: Minuterie, ms: u32) -> bool {
        boucle::armer(minuterie, ms)
    }

    fn desarmer(&self, minuterie: Minuterie) {
        boucle::desarmer(minuterie);
    }
}

/// Appelée par Windows à chaque touche du PC, avant toute appli, et avant qu'il ne change l'état des touches.
unsafe extern "system" fn rappel(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: pour `HC_ACTION`, lParam pointe un `KBDLLHOOKSTRUCT` valide pendant l'appel.
        let evenement = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let brut = Brut {
            touche: evenement.vkCode,
            relachement: evenement.flags.contains(LLKHF_UP),
            simule: evenement.flags.contains(LLKHF_INJECTED),
            heure: evenement.time,
        };
        if ETAT.with(|etat| recevoir(etat, &Windows, &brut)) {
            return LRESULT(1);
        }
    }
    // SAFETY: arguments reçus de Windows, transmis tels quels.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}
