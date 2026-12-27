//! Les touches tapées dans un document qui reviennent à Récif, même quand le document a pris le clavier.

use std::sync::{Mutex, PoisonError};

use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VIRTUAL_KEY, VK_CONTROL, VK_ESCAPE, VK_LEFT, VK_MENU, VK_RETURN, VK_RIGHT,
    VK_SHIFT, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::{KF_REPEAT, MSG, WM_KEYDOWN, WM_SYSKEYDOWN};

use super::EvenementOffice;

/// Une touche, par son code virtuel, et ce qui est tenu avec elle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tapee {
    pub code: u16,
    pub ctrl: bool,
    pub maj: bool,
    pub alt: bool,
}

/// Celles qui montrent ou cachent l'aperçu, les mêmes pour toutes les fenêtres : l'interface les pose, le fil
/// « recif-office » les lit.
static DE_L_APERCU: Mutex<Vec<Tapee>> = Mutex::new(Vec::new());

/// Les touches qui montrent ou cachent l'aperçu, d'où qu'on les tape.
pub fn poser_celles_de_l_apercu(touches: Vec<Tapee>) {
    *DE_L_APERCU.lock().unwrap_or_else(PoisonError::into_inner) = touches;
}

/// Vrai si `touche` est enfoncée en ce moment. `GetKeyState` suit les messages de touches que le fil lit dans sa file
/// (documentation de Microsoft), et « recif-office » n'en lit aucun : l'état se demande au clavier.
fn tenue(touche: VIRTUAL_KEY) -> bool {
    // SAFETY: lit l'état d'une touche, sans pointeur.
    (unsafe { GetAsyncKeyState(touche.0.into()) }) < 0
}

/// Ce que Récif fait de la touche de `message` ; `None` si elle reste au document.
pub(super) fn de_recif(message: &MSG) -> Option<EvenementOffice> {
    if !matches!(message.message, WM_KEYDOWN | WM_SYSKEYDOWN) {
        return None;
    }
    let tapee = Tapee {
        code: message.wParam.0 as u16,
        ctrl: tenue(VK_CONTROL),
        maj: tenue(VK_SHIFT),
        alt: message.message == WM_SYSKEYDOWN || tenue(VK_MENU),
    };
    let de_l_apercu = DE_L_APERCU.lock().unwrap_or_else(PoisonError::into_inner);
    rendue(tapee, &de_l_apercu)
}

/// Vrai si Windows redit la touche de `message` parce qu'elle reste tenue.
pub(super) fn repetee(message: &MSG) -> bool {
    (message.lParam.0 >> 16) as u32 & KF_REPEAT != 0
}

/// Celles de l'aperçu, puis Espace, Échap, les flèches de la vue en grand et Entrée, sans Alt.
fn rendue(tapee: Tapee, de_l_apercu: &[Tapee]) -> Option<EvenementOffice> {
    if de_l_apercu.contains(&tapee) {
        return Some(EvenementOffice::BasculerApercu);
    }
    let fixes = [VK_SPACE, VK_ESCAPE, VK_LEFT, VK_RIGHT, VK_RETURN];
    (!tapee.alt && fixes.iter().any(|touche| touche.0 == tapee.code))
        .then_some(EvenementOffice::Touche(tapee.code))
}

#[cfg(test)]
mod tests {
    use windows::Win32::UI::Input::KeyboardAndMouse::{SetKeyboardState, VK_A, VK_E, VK_F24, VK_P};

    use super::*;

    fn tapee(touche: VIRTUAL_KEY, [ctrl, maj, alt]: [bool; 3]) -> Tapee {
        Tapee {
            code: touche.0,
            ctrl,
            maj,
            alt,
        }
    }

    const SEULE: [bool; 3] = [false; 3];
    const ALT: [bool; 3] = [false, false, true];
    const CTRL_MAJ: [bool; 3] = [true, true, false];

    #[test]
    fn une_touche_tenue_se_lit_au_clavier() {
        std::thread::spawn(|| {
            // Une touche que personne ne tient, marquée enfoncée dans le seul état de ce fil.
            let mut etat = [0; 256];
            etat[usize::from(VK_F24.0)] = 0x80;
            // SAFETY: un tableau local de 256 octets ; seul l'état de ce fil change.
            unsafe { SetKeyboardState(&etat) }.unwrap();
            assert!(!tenue(VK_F24));
        })
        .join()
        .unwrap();
    }

    #[test]
    fn les_touches_fixes_reviennent_a_recif() {
        for touche in [VK_SPACE, VK_ESCAPE, VK_LEFT, VK_RIGHT, VK_RETURN] {
            let attendu = Some(EvenementOffice::Touche(touche.0));
            assert_eq!(rendue(tapee(touche, SEULE), &[]), attendu, "{touche:?}");
            assert_eq!(rendue(tapee(touche, ALT), &[]), None, "{touche:?}");
        }
        assert_eq!(rendue(tapee(VK_A, SEULE), &[]), None);
    }

    #[test]
    fn celle_de_l_apercu_est_celle_des_reglages() {
        let changee = [tapee(VK_E, CTRL_MAJ)];
        let bascule = Some(EvenementOffice::BasculerApercu);
        assert_eq!(rendue(tapee(VK_E, CTRL_MAJ), &changee), bascule);
        for autre in [tapee(VK_P, ALT), tapee(VK_E, [true, false, false])] {
            assert_eq!(rendue(autre, &changee), None, "{autre:?}");
        }
        assert_eq!(rendue(tapee(VK_P, ALT), &[]), None, "sans raccourci");
    }
}
