//! Le crochet CBT et la file des barres préparées : chaque fenêtre de notre classe prend, à sa
//! création (`HCBT_CREATEWND`), la plus ancienne barre en attente, et se fait sous-classer avant
//! son premier `WM_NCCALCSIZE`.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ffi::c_void;
use std::rc::Rc;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Shell::SetWindowSubclass;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetClassNameW, HCBT_CREATEWND, HHOOK, SetWindowsHookExW, UnhookWindowsHookEx,
    WH_CBT,
};

use super::{BarreDeTitre, CLASSE_FENETRE, ID_SOUS_CLASSE, procedure};
use crate::incidents::signaler;

thread_local! {
    /// Les barres préparées, servies dans l'ordre de création des fenêtres de notre classe.
    static EN_ATTENTE: RefCell<VecDeque<Rc<BarreDeTitre>>> =
        const { RefCell::new(VecDeque::new()) };
    /// Le crochet CBT, posé tant que des barres attendent leur fenêtre (0 : pas de crochet).
    pub(super) static CROCHET: Cell<isize> = const { Cell::new(0) };
}

/// Met `barre` en file pour la prochaine fenêtre de notre classe, et pose le crochet.
pub(super) fn attendre(barre: Rc<BarreDeTitre>) {
    EN_ATTENTE.with(|e| e.borrow_mut().push_back(barre));
    poser_crochet();
}

/// Retire `barre` de la file ; le crochet part si la file se vide.
pub(super) fn abandonner(barre: &Rc<BarreDeTitre>) {
    let vide = EN_ATTENTE.with(|e| {
        let mut e = e.borrow_mut();
        e.retain(|b| !Rc::ptr_eq(b, barre));
        e.is_empty()
    });
    if vide {
        retirer_crochet();
    }
}

fn poser_crochet() {
    CROCHET.with(|c| {
        if c.get() != 0 {
            return;
        }
        // SAFETY: crochet local au fil courant ; `crochet_cbt` est une procédure
        // `extern "system"` qui vit autant que le programme.
        match unsafe { SetWindowsHookExW(WH_CBT, Some(crochet_cbt), None, GetCurrentThreadId()) } {
            Ok(h) => c.set(h.0 as isize),
            Err(e) => signaler(format_args!(
                "Crochet CBT refusé, pas de barre de titre maison : {e}"
            )),
        }
    });
}

/// Le crochet ne sert qu'entre `preparer` et la création : il part quand la file se vide, et
/// revient au prochain `preparer`.
fn retirer_crochet() {
    let h = CROCHET.with(|c| c.replace(0));
    if h != 0 {
        // SAFETY: crochet posé par `poser_crochet` sur ce fil ; Windows accepte qu'on le
        // retire pendant son propre appel.
        if let Err(e) = unsafe { UnhookWindowsHookEx(HHOOK(h as *mut c_void)) } {
            signaler(format_args!("UnhookWindowsHookEx a échoué : {e}"));
        }
    }
}

fn est_notre_classe(hwnd: HWND) -> bool {
    let mut tampon = [0u16; 64];
    // SAFETY: tampon local, sa longueur passe par la tranche.
    let n = unsafe { GetClassNameW(hwnd, &mut tampon) };
    n > 0 && String::from_utf16_lossy(&tampon[..n as usize]) == CLASSE_FENETRE
}

unsafe extern "system" fn crochet_cbt(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let hwnd = HWND(wparam.0 as *mut c_void);
    let notre_fenetre = code == HCBT_CREATEWND as i32 && est_notre_classe(hwnd);
    // Le crochet n'existe que si la file n'est pas vide : elle a donc une barre à servir.
    if notre_fenetre && let Some(barre) = EN_ATTENTE.with(|e| e.borrow_mut().pop_front()) {
        installer(hwnd, barre);
    }
    // SAFETY: transmission normale au crochet suivant ; sa réponse peut annuler la création,
    // elle est rendue telle quelle.
    let reponse = unsafe {
        CallNextHookEx(
            Some(HHOOK(CROCHET.with(Cell::get) as *mut c_void)),
            code,
            wparam,
            lparam,
        )
    };
    if notre_fenetre && EN_ATTENTE.with(|e| e.borrow().is_empty()) {
        retirer_crochet();
    }
    reponse
}

fn installer(hwnd: HWND, barre: Rc<BarreDeTitre>) {
    barre.hwnd.set(hwnd.0 as isize);
    let donnees = Box::into_raw(Box::new(barre));
    // SAFETY: `donnees` vit jusqu'à WM_NCDESTROY, où la procédure le libère.
    let ok = unsafe { SetWindowSubclass(hwnd, Some(procedure), ID_SOUS_CLASSE, donnees as usize) };
    if !ok.as_bool() {
        signaler("SetWindowSubclass a échoué : pas de barre de titre maison");
        // SAFETY: le sous-classement a échoué, rien d'autre ne tient `donnees`.
        let barre = unsafe { Box::from_raw(donnees) };
        barre.hwnd.set(0);
    }
}
