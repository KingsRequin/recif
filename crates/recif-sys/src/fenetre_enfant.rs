//! Une fenêtre enfant d'une fenêtre de Récif, où un autre dessine : la sortie vidéo de mpv, ou
//! l'aperçu d'Office (R277). Elle ne montre d'elle-même que son fond uni.
//!
//! Éteinte (`WS_DISABLED`), elle laisse à Récif la souris et le clavier, comme tout ce qu'elle porte.
//!
//! Elle vit sur le fil de l'interface, celui de son parent. Ce qu'elle porte appartient à un autre
//! fil ou à un autre processus : `DestroyWindow` l'attendrait. Elle ne se détruit donc qu'une fois
//! cela libéré (R295).

use std::cell::Cell;
use std::ffi::c_void;
use std::io;
use std::rc::Rc;

use windows::Win32::Foundation::{
    COLORREF, ERROR_CLASS_ALREADY_EXISTS, HWND, LPARAM, LRESULT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CreateSolidBrush, DeleteObject, FillRect, HDC, InvalidateRect,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetActiveWindow, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetClientRect,
    GetForegroundWindow, GetWindowLongPtrW, RegisterClassExW, SW_HIDE, SW_SHOWNA, SWP_NOACTIVATE,
    SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, ShowWindow, WINDOW_EX_STYLE, WM_ERASEBKGND,
    WM_NCCREATE, WM_NCDESTROY, WNDCLASSEXW, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS,
    WS_DISABLED,
};
use windows::core::{PCWSTR, w};

use crate::erreurs::erreur_io;
use crate::incidents::signaler;

const CLASSE: PCWSTR = w!("Recif.Enfant");

/// Ce que la procédure sait de sa fenêtre.
struct Etat {
    fond: Cell<COLORREF>,
    /// Faux une fois la fenêtre détruite, par nous ou avec son parent : son numéro peut alors
    /// désigner celle d'un autre.
    vivante: Cell<bool>,
}

/// La fenêtre enfant ; son `Drop` la détruit. Ni `Send` ni `Sync` (`Rc`) : elle reste sur son fil.
pub struct FenetreEnfant {
    hwnd: HWND,
    /// Partagé avec la procédure, qui n'en tient que l'adresse : il vit plus longtemps que la fenêtre.
    etat: Rc<Etat>,
}

impl FenetreEnfant {
    /// Crée une fenêtre cachée et sans taille sous la fenêtre `parent`, sur le fil de celle-ci, au
    /// fond `fond` (`0xRRVVBB`).
    pub fn creer(parent: isize, fond: u32) -> io::Result<FenetreEnfant> {
        // SAFETY: le module de l'exe, qui vit autant que le processus.
        let module = unsafe { GetModuleHandleW(None) }.map_err(erreur_io)?;
        let classe = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(procedure),
            hInstance: module.into(),
            lpszClassName: CLASSE,
            ..Default::default()
        };
        // SAFETY: structure complète ; le nom est une chaîne statique.
        if unsafe { RegisterClassExW(&classe) } == 0 {
            let erreur = windows::core::Error::from_thread();
            // Inscrite par une fenêtre d'avant : elle sert.
            if erreur.code() != ERROR_CLASS_ALREADY_EXISTS.to_hresult() {
                return Err(erreur_io(erreur));
            }
        }
        let etat = Rc::new(Etat {
            fond: Cell::new(couleur(fond)),
            vivante: Cell::new(true),
        });
        // SAFETY: classe inscrite pour ce module ; `etat` survit à la fenêtre (voir `Drop`).
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                CLASSE,
                PCWSTR::null(),
                WS_CHILD | WS_DISABLED | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
                0,
                0,
                0,
                0,
                Some(HWND(parent as *mut c_void)),
                None,
                Some(module.into()),
                Some(Rc::as_ptr(&etat).cast()),
            )
        }
        .map_err(erreur_io)?;
        Ok(FenetreEnfant { hwnd, etat })
    }

    pub fn hwnd(&self) -> isize {
        self.hwnd.0 as isize
    }

    /// Faux une fois détruite avec son parent.
    pub fn vit(&self) -> bool {
        self.etat.vivante.get()
    }

    /// Prend le fond `fond` (`0xRRVVBB`), que montrera sa prochaine peinture.
    pub fn poser_le_fond(&self, fond: u32) {
        let fond = couleur(fond);
        if self.etat.fond.replace(fond) != fond && self.etat.vivante.get() {
            // SAFETY: notre fenêtre, vivante, sur son fil ; elle se repeindra à son tour.
            let _ = unsafe { InvalidateRect(Some(self.hwnd), None, true) };
        }
    }

    /// La pose dans son parent, en pixels physiques, sans l'activer ni la montrer.
    pub fn placer(&self, x: i32, y: i32, largeur: i32, hauteur: i32) {
        if !self.etat.vivante.get() {
            return;
        }
        // SAFETY: notre fenêtre, vivante, sur son fil.
        let placee = unsafe {
            SetWindowPos(
                self.hwnd,
                None,
                x,
                y,
                largeur,
                hauteur,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
        if let Err(e) = placee {
            signaler(format_args!("Fenêtre enfant non placée : {e}"));
        }
    }

    /// La montre, sans l'activer, ou la cache.
    pub fn montrer(&self, oui: bool) {
        if self.etat.vivante.get() {
            // SAFETY: notre fenêtre, vivante, sur son fil.
            let _ = unsafe { ShowWindow(self.hwnd, if oui { SW_SHOWNA } else { SW_HIDE }) };
        }
    }
}

/// Vrai si `fenetre`, de ce fil, a le clavier.
pub fn a_le_clavier(fenetre: isize) -> bool {
    // SAFETY: simple lecture de l'état de ce fil.
    unsafe { GetFocus() }.0 as isize == fenetre
}

/// Rend à `fenetre`, de ce fil, le clavier qu'un autre fil lui a pris par la fenêtre enfant qu'il
/// partage avec elle. Seulement si elle est la fenêtre de premier plan : une fenêtre enfant d'un autre fil
/// lie leurs files, et la fenêtre active vue d'ici peut être celle de Word, que l'utilisateur vient d'ouvrir.
pub fn reprendre_le_clavier(fenetre: isize) {
    let hwnd = HWND(fenetre as *mut c_void);
    // SAFETY: lectures et réglages du clavier de ce fil ; une fenêtre partie rend une erreur.
    unsafe {
        if !est_a_reprendre(
            fenetre,
            GetForegroundWindow().0 as isize,
            GetFocus().0 as isize,
        ) {
            return;
        }
        if let Err(e) = SetActiveWindow(hwnd).and_then(|_| SetFocus(Some(hwnd))) {
            signaler(format_args!("Clavier non repris à l'aperçu : {e}"));
        }
    }
}

/// Vrai si `fenetre` est devant (`premier_plan`, 0 sans aucune) et n'a pas le clavier (`foyer`).
fn est_a_reprendre(fenetre: isize, premier_plan: isize, foyer: isize) -> bool {
    premier_plan == fenetre && foyer != fenetre
}

/// `0xRRVVBB`, tel que GDI le veut.
pub(crate) fn couleur(fond: u32) -> COLORREF {
    let [_, rouge, vert, bleu] = fond.to_be_bytes();
    COLORREF(u32::from_le_bytes([rouge, vert, bleu, 0]))
}

impl Drop for FenetreEnfant {
    fn drop(&mut self) {
        if !self.etat.vivante.get() {
            return;
        }
        // SAFETY: notre fenêtre, vivante, détruite sur son fil (elle n'est pas `Send`).
        if let Err(e) = unsafe { DestroyWindow(self.hwnd) } {
            signaler(format_args!("Fenêtre enfant non détruite : {e}"));
            // La procédure peut encore lire son état : il reste.
            std::mem::forget(Rc::clone(&self.etat));
        }
    }
}

unsafe extern "system" fn procedure(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        // SAFETY: `lparam` pointe le `CREATESTRUCTW` de ce message, dont le paramètre est
        // l'adresse de l'état donnée par `creer`.
        unsafe {
            let creation = &*(lparam.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, creation.lpCreateParams as isize);
        }
    }
    // SAFETY: nul avant `WM_NCCREATE` et après `WM_NCDESTROY` ; entre les deux, l'état que
    // `FenetreEnfant` garde en vie.
    let etat = unsafe { (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Etat).as_ref() };
    match (msg, etat) {
        (WM_ERASEBKGND, Some(etat)) => {
            let mut zone = RECT::default();
            // SAFETY: `wparam` est le contexte de dessin de ce message ; le pinceau est à nous, et
            // rendu aussitôt.
            unsafe {
                let _ = GetClientRect(hwnd, &mut zone);
                let pinceau = CreateSolidBrush(etat.fond.get());
                FillRect(HDC(wparam.0 as *mut c_void), &zone, pinceau);
                let _ = DeleteObject(pinceau.into());
            }
            return LRESULT(1);
        }
        (WM_NCDESTROY, Some(etat)) => {
            etat.vivante.set(false);
            // SAFETY: notre fenêtre ; son état ne se relit plus.
            unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) };
        }
        _ => {}
    }
    // SAFETY: procédure par défaut, arguments reçus de Windows.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

#[cfg(test)]
mod tests;
