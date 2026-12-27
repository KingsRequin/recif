//! La fenêtre où mpv dessine répond-elle ? Son fil ne fait que servir ses messages : il ne se tait
//! que figé, par exemple par le pilote graphique.

use std::ffi::c_void;
use std::time::Duration;

use windows::Win32::Foundation::{ERROR_TIMEOUT, GetLastError, HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    GW_CHILD, GW_HWNDNEXT, GetWindow, GetWindowThreadProcessId, SMTO_NORMAL, SendMessageTimeoutW,
    WM_NULL,
};

/// Large : une machine chargée ne passe pas pour une fenêtre figée.
const REPONSE_EN_MS: u32 = 1_000;
/// Un seul silence peut venir d'un pilote qui redémarre, ou d'un PC qui se réveille.
const SILENCES: u32 = 2;
/// Entre deux battements, bien plus qu'un pas et une réponse attendue : le PC dormait.
const VEILLE: Duration = Duration::from_secs(10);

/// Les battements d'un processus.
#[derive(Default)]
pub(super) struct Battements {
    silences: u32,
    dernier: Duration,
}

impl Battements {
    /// Un battement de plus, fini à `maintenant` depuis le premier : vrai si l'affichage est figé.
    pub(super) fn figee(&mut self, maintenant: Duration, repond: bool) -> bool {
        let veille = maintenant.saturating_sub(self.dernier) > VEILLE;
        self.dernier = maintenant;
        self.silences = if repond || veille {
            0
        } else {
            self.silences + 1
        };
        self.silences >= SILENCES
    }
}

/// Faux si la fenêtre du processus `numero`, sous `wid`, ne répond plus ; vrai si elle n'est pas, ou
/// plus, là. Attend sa réponse : jamais sur le fil de l'interface.
pub(super) fn repond(wid: isize, numero: u32) -> bool {
    let Some(fenetre) = portee(wid, numero) else {
        return true;
    };
    // SAFETY: un numéro de fenêtre, que Windows vérifie ; un message vide, sans pointeur.
    unsafe {
        let rendu = SendMessageTimeoutW(
            fenetre,
            WM_NULL,
            WPARAM(0),
            LPARAM(0),
            SMTO_NORMAL,
            REPONSE_EN_MS,
            None,
        );
        rendu.0 != 0 || GetLastError() != ERROR_TIMEOUT
    }
}

/// La fenêtre du processus `numero` que porte `wid`. Celle d'un processus tué, qui finit encore, peut
/// y être aussi.
pub(super) fn portee(wid: isize, numero: u32) -> Option<HWND> {
    // SAFETY: des numéros de fenêtre, que Windows vérifie ; une place locale.
    unsafe {
        let mut fenetre = GetWindow(HWND(wid as *mut c_void), GW_CHILD).ok()?;
        loop {
            let mut processus = 0;
            GetWindowThreadProcessId(fenetre, Some(&mut processus));
            if processus == numero {
                return Some(fenetre);
            }
            fenetre = GetWindow(fenetre, GW_HWNDNEXT).ok()?;
        }
    }
}
