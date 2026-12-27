//! Le thème du cadre : ce que Windows dit du sien, et ce que l'appli veut pour la fenêtre.
//!
//! La teinte du cadre est à l'appli ([`BarreDeTitre::habiller`]). winit n'apprend aucun `WM_SETTINGCHANGE` : à
//! chacun, winit 0.30.13 repose le thème de la fenêtre (`SetWindowTheme`), celui de Windows, même s'il
//! est le même ; après chacun, uxtheme redemande en plus le calcul du cadre (`SWP_FRAMECHANGED`). Un changement
//! de la couleur d'accent annonce une dizaine de fois « ImmersiveColorSet » à toutes les fenêtres du bureau, qui
//! se redessinent ensemble : chaque calcul attend les autres. Mesuré sur un même changement : le fil de la
//! fenêtre s'arrête 556 ms, 378 sans le thème de winit, 65 sans aucun calcul du cadre.

use std::ffi::c_void;

use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{CreateSolidBrush, DeleteObject, FillRect, GetDC, ReleaseDC};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::WindowsAndMessaging::{
    IsWindowVisible, SPI_GETHIGHCONTRAST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW, WINDOWPOS,
};
use windows::core::{BOOL, PCWSTR, w};

use super::{BarreDeTitre, rappel};
use crate::fenetre_enfant::couleur;
use crate::incidents::signaler;
use crate::menu_windows;

/// Ce que l'appli veut du cadre d'une fenêtre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Habit {
    /// Les bords et l'ombre de Windows, dans sa teinte sombre.
    pub sombre: bool,
    /// Le fond (`0xRRVVBB`) de ce qu'un agrandissement découvre, avant l'image à sa taille.
    pub fond: u32,
}

/// Ce que Windows dit du thème des applis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModeDesApplis {
    pub clair: bool,
    pub contraste_eleve: bool,
}

impl ModeDesApplis {
    /// Celui de Windows en ce moment ; clair et sans contraste élevé s'il ne se lit pas.
    pub fn lire() -> Self {
        let mut clair = 1u32;
        let mut octets = size_of::<u32>() as u32;
        let mut contraste = HIGHCONTRASTW {
            cbSize: size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        // SAFETY: lectures seules dans des variables locales, chacune avec sa taille.
        unsafe {
            let _ = RegGetValueW(
                HKEY_CURRENT_USER,
                w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
                w!("AppsUseLightTheme"),
                RRF_RT_REG_DWORD,
                None,
                Some((&raw mut clair).cast()),
                Some(&mut octets),
            );
            let _ = SystemParametersInfoW(
                SPI_GETHIGHCONTRAST,
                contraste.cbSize,
                Some((&raw mut contraste).cast()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            );
        }
        Self {
            clair: clair != 0,
            contraste_eleve: contraste.dwFlags.contains(HCF_HIGHCONTRASTON),
        }
    }
}

impl BarreDeTitre {
    /// Appelle `rappel` quand le mode clair ou sombre des applis change dans Windows : une fois par
    /// changement, quel que soit le nombre d'annonces. Comme les autres rappels, il est appelé depuis la
    /// procédure de fenêtre : il n'écrit rien dans Slint directement. À lui de lire le mode ([`ModeDesApplis::lire`])
    /// au moment où il s'en sert.
    pub fn au_changement_de_mode(&self, rappel: Box<dyn Fn()>) {
        *self.changement_de_mode.borrow_mut() = Some(rappel.into());
    }

    /// Donne au cadre la teinte et le fond de `habit`, dès sa création si la fenêtre n'est pas née. Avec le
    /// contraste élevé de Windows, le cadre garde les couleurs de celui-ci.
    pub fn habiller(&self, habit: Habit) {
        if self.habit.replace(Some(habit)) == Some(habit) {
            return;
        }
        if let Some(hwnd) = self.hwnd() {
            teindre_le_cadre(self, HWND(hwnd as *mut c_void));
            self.image_d_avant.set(true);
        }
    }

    /// Vrai si la fenêtre a changé d'habit depuis sa dernière image : cachée puis montrée telle quelle, elle
    /// paraîtrait un instant dans l'autre thème.
    pub fn a_une_image_d_avant(&self) -> bool {
        self.image_d_avant.get()
    }
}

/// Pour les essais de l'appli, dont les fenêtres ne sont pas à Windows : aucun message ne leur arrive.
#[cfg(any(test, feature = "garde-essais"))]
impl BarreDeTitre {
    /// Ce que fait l'annonce d'un changement de mode.
    pub fn feindre_un_changement_de_mode(&self) {
        if let Some(rappel) = rappel(&self.changement_de_mode) {
            rappel();
        }
    }

    /// Ce que laisse un changement d'habit, avant l'image suivante.
    pub fn feindre_une_image_d_avant(&self) {
        self.image_d_avant.set(true);
    }

    pub fn habit(&self) -> Option<Habit> {
        self.habit.get()
    }

    pub fn est_voilee(&self) -> bool {
        self.voilee.get()
    }

    /// Ce que fait sa première image.
    pub fn feindre_une_peinture(&self) {
        self.voilee.set(false);
        self.image_d_avant.set(false);
    }
}

/// Pose la teinte que l'appli veut sur le cadre de Windows ; rien si elle n'en veut aucune.
pub(super) fn teindre_le_cadre(barre: &BarreDeTitre, hwnd: HWND) {
    let Some(habit) = barre.habit.get() else {
        return;
    };
    let sombre = BOOL::from(habit.sombre && !barre.mode.get().contraste_eleve);
    // SAFETY: notre fenêtre ; `sombre` vit pendant l'appel, à sa taille.
    let fait = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const sombre).cast(),
            size_of::<BOOL>() as u32,
        )
    };
    if let Err(e) = fait {
        signaler(format_args!("Teinte du cadre refusée : {e}"));
    }
}

/// Un `WM_SETTINGCHANGE` : relit le mode des applis ; vrai s'il n'a pas changé. Sinon l'appli l'apprend, et le
/// contraste élevé change le cadre et les menus.
pub(super) fn relire(barre: &BarreDeTitre, hwnd: HWND) -> bool {
    let mode = ModeDesApplis::lire();
    let avant = barre.mode.replace(mode);
    if avant == mode {
        return true;
    }
    menu_windows::revoir_la_teinte(mode.contraste_eleve);
    if avant.contraste_eleve != mode.contraste_eleve {
        teindre_le_cadre(barre, hwnd);
    }
    if avant.clair != mode.clair
        && let Some(rappel) = rappel(&barre.changement_de_mode)
    {
        rappel();
    }
    false
}

/// Vrai si le `WM_SETTINGCHANGE` de paramètre `lparam` annonce une couleur de Windows, l'accent ou le mode des
/// applis (« ImmersiveColorSet »).
///
/// # Safety
/// `lparam` est celui d'un `WM_SETTINGCHANGE` en cours : nul, ou une chaîne terminée par 0.
pub(super) unsafe fn annonce_une_couleur(lparam: LPARAM) -> bool {
    if lparam.0 == 0 {
        return false;
    }
    // SAFETY: chaîne terminée par 0, valide pendant tout le message (contrat de l'appelant).
    let zone = unsafe { PCWSTR(lparam.0 as *const u16).to_string() };
    zone.is_ok_and(|zone| zone == "ImmersiveColorSet")
}

/// Ce qu'un client de taille `avant` découvre en passant à `apres` : une bande à droite, une en bas.
pub(super) fn decouvert(avant: (i32, i32), apres: (i32, i32)) -> [Option<RECT>; 2] {
    let bande = |left, top| RECT {
        left,
        top,
        right: apres.0,
        bottom: apres.1,
    };
    [
        (apres.0 > avant.0 && apres.1 > 0).then(|| bande(avant.0, 0)),
        (apres.1 > avant.1 && apres.0 > 0).then(|| bande(0, avant.1)),
    ]
}

/// `WM_SIZE`, après winit : ce qui vient d'être découvert prend le fond de l'habit, en attendant l'image à cette
/// taille ; sans lui, Windows y met une couleur à lui. Le reste garde l'image d'avant. Réduite (0 × 0), la fenêtre a
/// perdu la sienne : à son retour, elle est découverte tout entière.
pub(super) fn couvrir_le_decouvert(barre: &BarreDeTitre, hwnd: HWND, lparam: LPARAM) {
    let taille = lparam.0 as u32;
    let apres = ((taille & 0xFFFF) as i32, (taille >> 16) as i32);
    let avant = barre.client.replace(apres);
    let Some(habit) = barre.habit.get() else {
        return;
    };
    let bandes = decouvert(avant, apres);
    // SAFETY: simple lecture de l'état de notre fenêtre, vivante pendant son message.
    if bandes == [None; 2] || !unsafe { IsWindowVisible(hwnd) }.as_bool() {
        return;
    }
    // SAFETY: le contexte et le pinceau sont à nous, et rendus aussitôt ; les rectangles sont locaux.
    unsafe {
        let dc = GetDC(Some(hwnd));
        let pinceau = CreateSolidBrush(couleur(habit.fond));
        for bande in bandes.iter().flatten() {
            FillRect(dc, bande, pinceau);
        }
        let _ = DeleteObject(pinceau.into());
        ReleaseDC(Some(hwnd), dc);
    }
}

/// `WM_WINDOWPOSCHANGING`, reçu juste après l'annonce d'une couleur qui ne change pas le mode : le calcul du
/// cadre qu'uxtheme demande, seul, n'a pas lieu. Une demande qui place ou range la fenêtre passe entière.
///
/// # Safety
/// `lparam` est celui d'un `WM_WINDOWPOSCHANGING` en cours.
pub(super) unsafe fn sans_recalcul(lparam: LPARAM) {
    let rien_d_autre = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
    // SAFETY: lParam pointe un WINDOWPOS valide pendant tout le message.
    let position = unsafe { &mut *(lparam.0 as *mut WINDOWPOS) };
    if position.flags == rien_d_autre | SWP_FRAMECHANGED {
        position.flags = rien_d_autre;
    }
}
