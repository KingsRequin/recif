//! Les messages du fil appelant, par trois crochets posés sur lui seul.

use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::GetClipboardFormatNameW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CWPRETSTRUCT, CWPSTRUCT, CallNextHookEx, GetClassNameW, HC_ACTION, HHOOK, HOOKPROC, MSG,
    PM_REMOVE, SetWindowsHookExW, UnhookWindowsHookEx, WH_CALLWNDPROC, WH_CALLWNDPROCRET,
    WH_GETMESSAGE, WINDOWS_HOOK_ID,
};

/// Un message et la fenêtre qu'il vise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Message {
    pub numero: u32,
    pub fenetre: isize,
}

/// Ce qui arrive aux messages du fil.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moment {
    /// Une procédure de fenêtre reçoit un message envoyé, peut-être pendant un autre.
    Debut(Message),
    /// Elle l'a traité.
    Fin(Message),
    /// Le fil prend un message de sa file, et va le traiter. Windows ne dit pas quand il a fini.
    Pris(Message),
}

/// Les messages courants, par leur numéro (WinUser.h).
const NOMS: [(u32, &str); 34] = [
    (0x0000, "WM_NULL"),
    (0x0003, "WM_MOVE"),
    (0x0005, "WM_SIZE"),
    (0x0006, "WM_ACTIVATE"),
    (0x000D, "WM_GETTEXT"),
    (0x000F, "WM_PAINT"),
    (0x0014, "WM_ERASEBKGND"),
    (0x0015, "WM_SYSCOLORCHANGE"),
    (0x001A, "WM_SETTINGCHANGE"),
    (0x001C, "WM_ACTIVATEAPP"),
    (0x0020, "WM_SETCURSOR"),
    (0x003D, "WM_GETOBJECT"),
    (0x0046, "WM_WINDOWPOSCHANGING"),
    (0x0047, "WM_WINDOWPOSCHANGED"),
    (0x007E, "WM_DISPLAYCHANGE"),
    (0x007F, "WM_GETICON"),
    (0x0083, "WM_NCCALCSIZE"),
    (0x0084, "WM_NCHITTEST"),
    (0x0085, "WM_NCPAINT"),
    (0x0086, "WM_NCACTIVATE"),
    (0x00AE, "WM_NCUAHDRAWCAPTION"),
    (0x00AF, "WM_NCUAHDRAWFRAME"),
    (0x00FF, "WM_INPUT"),
    (0x0113, "WM_TIMER"),
    (0x0200, "WM_MOUSEMOVE"),
    (0x0219, "WM_DEVICECHANGE"),
    (0x02E0, "WM_DPICHANGED"),
    (0x0317, "WM_PRINT"),
    (0x0318, "WM_PRINTCLIENT"),
    (0x031A, "WM_THEMECHANGED"),
    (0x031D, "WM_CLIPBOARDUPDATE"),
    (0x031E, "WM_DWMCOMPOSITIONCHANGED"),
    (0x0320, "WM_DWMCOLORIZATIONCOLORCHANGED"),
    (0x0400, "WM_USER"),
];

impl Message {
    /// Son nom, à défaut son numéro ; celui d'un message enregistré est le nom que son programme lui a donné.
    pub fn nom(self) -> Cow<'static, str> {
        if let Some((_, nom)) = NOMS.iter().find(|(numero, _)| *numero == self.numero) {
            return Cow::Borrowed(nom);
        }
        let mut tampon = [0u16; 128];
        let lus = if (0xC000..=0xFFFF).contains(&self.numero) {
            // SAFETY: tampon local. Messages enregistrés et formats du presse-papiers ont la même table.
            unsafe { GetClipboardFormatNameW(self.numero, &mut tampon) }
        } else {
            0
        };
        if lus > 0 {
            return Cow::Owned(String::from_utf16_lossy(&tampon[..lus as usize]));
        }
        Cow::Owned(format!("message 0x{:04X}", self.numero))
    }

    /// La classe de la fenêtre visée, à demander avant qu'elle ne se détruise.
    pub fn classe(self) -> String {
        if self.fenetre == 0 {
            return "le fil".to_owned();
        }
        let mut tampon = [0u16; 128];
        // SAFETY: tampon local ; une fenêtre détruite ne rend rien.
        let lus = unsafe { GetClassNameW(HWND(self.fenetre as *mut _), &mut tampon) };
        if lus > 0 {
            String::from_utf16_lossy(&tampon[..lus as usize])
        } else {
            "fenêtre détruite".to_owned()
        }
    }
}

type Rappel = Rc<dyn Fn(Moment)>;

thread_local! {
    static RAPPEL: RefCell<Option<Rappel>> = const { RefCell::new(None) };
}

/// L'écoute du fil : elle cesse quand elle est lâchée, sur ce même fil.
pub struct Ecoute {
    crochets: Vec<HHOOK>,
}

/// Appelle `rappel` à chaque message du fil appelant, jusqu'à la fin de l'écoute rendue. Il n'envoie aucun
/// message et ne panique pas. Une nouvelle écoute remplace le rappel de la précédente.
pub fn ecouter(rappel: impl Fn(Moment) + 'static) -> windows::core::Result<Ecoute> {
    let mut ecoute = Ecoute {
        crochets: Vec::new(),
    };
    let poses: [(WINDOWS_HOOK_ID, HOOKPROC); 3] = [
        (WH_CALLWNDPROC, Some(envoye)),
        (WH_CALLWNDPROCRET, Some(traite)),
        (WH_GETMESSAGE, Some(pris)),
    ];
    for (lequel, procedure) in poses {
        // SAFETY: crochets du seul fil appelant ; leurs procédures vivent autant que le programme.
        let crochet = unsafe { SetWindowsHookExW(lequel, procedure, None, GetCurrentThreadId()) }?;
        ecoute.crochets.push(crochet);
    }
    RAPPEL.set(Some(Rc::new(rappel)));
    Ok(ecoute)
}

impl Drop for Ecoute {
    fn drop(&mut self) {
        for crochet in self.crochets.drain(..) {
            // SAFETY: posé par `ecouter`, retiré une seule fois.
            let _ = unsafe { UnhookWindowsHookEx(crochet) };
        }
        RAPPEL.take();
    }
}

fn dire(moment: Moment) {
    let rappel = RAPPEL.try_with(|r| r.borrow().clone()).ok().flatten();
    if let Some(rappel) = rappel {
        rappel(moment);
    }
}

fn message(numero: u32, fenetre: HWND) -> Message {
    Message {
        numero,
        fenetre: fenetre.0 as isize,
    }
}

unsafe extern "system" fn envoye(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: lParam d'un crochet WH_CALLWNDPROC.
        let recu = unsafe { &*(lparam.0 as *const CWPSTRUCT) };
        dire(Moment::Debut(message(recu.message, recu.hwnd)));
    }
    // SAFETY: transmission normale au crochet suivant.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn traite(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: lParam d'un crochet WH_CALLWNDPROCRET.
        let recu = unsafe { &*(lparam.0 as *const CWPRETSTRUCT) };
        dire(Moment::Fin(message(recu.message, recu.hwnd)));
    }
    // SAFETY: transmission normale au crochet suivant.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn pris(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && wparam.0 as u32 & PM_REMOVE.0 != 0 {
        // SAFETY: lParam d'un crochet WH_GETMESSAGE.
        let recu = unsafe { &*(lparam.0 as *const MSG) };
        dire(Moment::Pris(message(recu.message, recu.hwnd)));
    }
    // SAFETY: transmission normale au crochet suivant.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, HWND_MESSAGE, PeekMessageW, PostMessageW, SendMessageW,
        WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_NULL,
    };
    use windows::core::w;

    use super::*;

    #[test]
    fn veille_les_messages_du_fil_se_disent_et_plus_rien_ensuite() {
        // SAFETY: une fenêtre de messages, jamais visible, d'une classe de Windows.
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                None,
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
        }
        .unwrap();
        let vus = Rc::new(RefCell::new(Vec::new()));
        let ecoute = ecouter({
            let vus = Rc::clone(&vus);
            move |moment| vus.borrow_mut().push(moment)
        })
        .unwrap();
        // SAFETY (tout l'essai): la fenêtre de ce fil, des messages sans pointeur.
        let envoyer = || unsafe { SendMessageW(hwnd, WM_NULL, None, None) };
        envoyer();
        let poste = WM_APP + 1;
        unsafe { PostMessageW(Some(hwnd), poste, WPARAM(0), LPARAM(0)) }.unwrap();
        let mut msg = MSG::default();
        assert!(unsafe { PeekMessageW(&mut msg, Some(hwnd), poste, poste, PM_REMOVE) }.as_bool());
        let (nul, a_nous) = (message(WM_NULL, hwnd), message(poste, hwnd));
        let attendus = [Moment::Debut(nul), Moment::Fin(nul), Moment::Pris(a_nous)];
        assert_eq!(*vus.borrow(), attendus);

        drop(ecoute);
        envoyer();
        assert_eq!(vus.borrow().len(), 3);
        assert_eq!(
            (nul.nom().as_ref(), nul.classe().as_str()),
            ("WM_NULL", "Static")
        );
        assert_eq!(a_nous.nom(), "message 0x8001");
        unsafe { DestroyWindow(hwnd) }.unwrap();
        assert_eq!(nul.classe(), "fenêtre détruite");
    }
}
