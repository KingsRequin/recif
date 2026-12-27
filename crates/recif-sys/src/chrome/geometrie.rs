//! La taille et la place de la fenêtre : son client (la barre de titre rendue au client, le
//! retrait des barres des tâches masquées quand elle est agrandie), ses bornes (fenêtre agrandie
//! posée sur la zone de travail de son écran, position comprise, au cadre de son DPI ; tailles
//! absurdes écartées) et la relecture des barres des tâches.

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect,
    MonitorFromWindow,
};
use windows::Win32::UI::HiDpi::{
    GetDpiForMonitor, GetDpiForWindow, GetSystemMetricsForDpi, MDT_EFFECTIVE_DPI,
};
use windows::Win32::UI::Shell::DefSubclassProc;
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetWindowRect, IsZoomed, SIZE_MAXIMIZED, SM_CXMAXTRACK, SM_CXPADDEDBORDER,
    SM_CYFRAME, SM_CYMAXTRACK, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SendMessageW, SetWindowPos, WINDOWPOS, WM_SIZE,
};
use windows::core::PCWSTR;

use super::BarreDeTitre;
use super::barres::{Bord, Retrait, retrait};
use crate::incidents::signaler;

/// Épaisseur du cadre de redimensionnement au DPI de la fenêtre (cadre et bordure ajoutée), en
/// pixels physiques.
pub(super) fn epaisseur_cadre(hwnd: HWND) -> i32 {
    // SAFETY: lecture sans effet de bord.
    cadre_au_dpi(unsafe { GetDpiForWindow(hwnd) })
}

/// Épaisseur du cadre de redimensionnement au DPI `dpi`.
pub(super) fn cadre_au_dpi(dpi: u32) -> i32 {
    // SAFETY: lectures sans effet de bord.
    unsafe {
        GetSystemMetricsForDpi(SM_CYFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
    }
}

/// La place d'une fenêtre agrandie : la zone de travail de son écran, débordée de l'épaisseur
/// du cadre de chaque côté (le cadre invisible sort de l'écran, comme pour toute fenêtre).
fn rect_agrandi(travail: RECT, cadre: i32) -> RECT {
    RECT {
        left: travail.left - cadre,
        top: travail.top - cadre,
        right: travail.right + cadre,
        bottom: travail.bottom + cadre,
    }
}

/// Les rectangles de l'écran `moniteur` (`None` s'il est illisible).
fn infos_de(moniteur: HMONITOR) -> Option<MONITORINFO> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: lecture dans une structure locale complète.
    unsafe { GetMonitorInfoW(moniteur, &mut info) }
        .as_bool()
        .then_some(info)
}

/// Le moteur logiciel compte les pixels sur 16 bits (`PhysicalSize<i16>`) : au-delà, la taille
/// est absurde.
pub(super) const TAILLE_ABSURDE: i32 = i16::MAX as i32;

/// La plus grande taille acceptée : ce qui écarte les tailles absurdes, jamais une vraie place.
pub(super) fn taille_max(hwnd: HWND) -> (i32, i32) {
    // SAFETY: lectures sans effet de bord ; `info` est une structure locale complète.
    unsafe {
        let dpi = GetDpiForWindow(hwnd);
        let bureau = (
            GetSystemMetricsForDpi(SM_CXMAXTRACK, dpi),
            GetSystemMetricsForDpi(SM_CYMAXTRACK, dpi),
        );
        let ecran = infos_de(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST))
            .map_or_else(RECT::default, |info| info.rcMonitor);
        borne_de_taille(bureau, ecran, epaisseur_cadre(hwnd))
    }
}

/// Jamais moins que le bureau entier et son cadre (`ptMaxTrackSize` par défaut de Windows), ni
/// que l'écran de la fenêtre débordé de son cadre de chaque côté (la place d'une fenêtre
/// agrandie, quel que soit le DPI), ni plus que ce que le moteur logiciel sait compter.
fn borne_de_taille(bureau: (i32, i32), ecran: RECT, cadre: i32) -> (i32, i32) {
    let agrandie = (
        ecran.right - ecran.left + 2 * cadre,
        ecran.bottom - ecran.top + 2 * cadre,
    );
    (
        bureau.0.max(agrandie.0).min(TAILLE_ABSURDE),
        bureau.1.max(agrandie.1).min(TAILLE_ABSURDE),
    )
}

pub(super) fn est_agrandie(hwnd: HWND) -> bool {
    // SAFETY: lecture d'état.
    unsafe { IsZoomed(hwnd) }.as_bool()
}

/// `WM_NCCALCSIZE` : la barre de titre est rendue au client ; agrandie, la fenêtre laisse en
/// plus le retrait des barres des tâches masquées.
///
/// # Safety
/// Arguments d'un `WM_NCCALCSIZE` en cours de traitement pour `hwnd`.
pub(super) unsafe fn calculer_client(
    barre: &BarreDeTitre,
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // wParam vrai : NCCALCSIZE_PARAMS, dont rgrc[0] est le premier champ ; wParam faux :
    // un RECT. Dans les deux cas, le premier RECT devient la zone client.
    let rect = lparam.0 as *mut RECT;
    // SAFETY: le RECT pointé par lParam vit pendant tout le message.
    unsafe {
        let haut = (*rect).top;
        let reponse = DefSubclassProc(hwnd, msg, wparam, lparam);
        // Le client monte jusqu'au haut de la fenêtre ; gauche, droite et bas restent
        // à Windows.
        (*rect).top = haut;
        if est_agrandie(hwnd) {
            // Agrandie, la fenêtre dépasse de l'écran de l'épaisseur du cadre ; le
            // client laisse en plus 1 px du côté d'une barre des tâches masquée.
            let r = retrait_de(barre, hwnd);
            (*rect).left += r.gauche;
            (*rect).top += epaisseur_cadre(hwnd) + r.haut;
            (*rect).right -= r.droite;
            (*rect).bottom -= r.bas;
        }
        reponse
    }
}

/// `WM_WINDOWPOSCHANGING` : écarte les tailles absurdes, et ramène à sa place une fenêtre
/// agrandie qui en déborde (voir [`ramener_agrandie`]). winit répond sans `DefWindowProc`, qui
/// bornerait la taille au bureau : un `SetWindowPos` venu d'un autre programme passerait tel
/// quel, et le dessin suivant arrêterait l'appli (image de softbuffer impossible à créer, ou plus
/// de 32 767 px pour le moteur logiciel, qui compte sur 16 bits).
///
/// # Safety
/// Arguments d'un `WM_WINDOWPOSCHANGING` en cours de traitement pour `hwnd`.
pub(super) unsafe fn borner_position(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: message de notre fenêtre ; lParam pointe un WINDOWPOS valide pendant tout
    // le message.
    unsafe {
        let reponse = DefSubclassProc(hwnd, msg, wparam, lparam);
        let pos = &mut *(lparam.0 as *mut WINDOWPOS);
        if !pos.flags.contains(SWP_NOSIZE) {
            let (largeur, hauteur) = taille_max(hwnd);
            pos.cx = pos.cx.min(largeur);
            pos.cy = pos.cy.min(hauteur);
            if est_agrandie(hwnd) {
                ramener_agrandie(hwnd, pos);
            }
        }
        reponse
    }
}

/// Une fenêtre agrandie à qui l'on propose au moins sa place, en largeur ou en hauteur, est
/// posée exactement à sa place, position comprise : la zone de travail de l'écran où tombe la
/// proposition, débordée du cadre au DPI de cet écran. Une borne de sûreté : Windows agrandit
/// déjà ainsi quand `WM_GETMINMAXINFO` lui est laissé. Une place agrandie donnée pour l'écran
/// de la fenêtre, et non pour le principal comme le veut ce message, était encore agrandie par
/// Windows de l'écart entre les deux : la fenêtre née discrète (outil) sur un écran plus grand que
/// le principal débordait de cet écart (constaté sur Windows 11), et son image prenait le double de
/// mémoire. Et l'écran entier proposé sans réponse à ce message (piège de l'essai E1) devient la
/// zone de travail : bornée en taille seulement, la fenêtre couvrirait une barre posée en haut et
/// laisserait une bande vide en bas.
/// Une taille plus petite dans les deux sens (la fenêtre rapetissée pour sa réserve, voir
/// `place::rapetisser`) passe telle quelle, et un simple déplacement (`SWP_NOSIZE`) aussi,
/// comme pour toute fenêtre de Windows.
fn ramener_agrandie(hwnd: HWND, pos: &mut WINDOWPOS) {
    let (x, y) = if pos.flags.contains(SWP_NOMOVE) {
        let mut actuel = RECT::default();
        // SAFETY: fenêtre valide, rectangle local.
        if unsafe { GetWindowRect(hwnd, &mut actuel) }.is_err() {
            return;
        }
        (actuel.left, actuel.top)
    } else {
        (pos.x, pos.y)
    };
    let proposee = RECT {
        left: x,
        top: y,
        right: x + pos.cx,
        bottom: y + pos.cy,
    };
    let Some(place) = place_agrandie(&proposee) else {
        return;
    };
    let (largeur, hauteur) = (place.right - place.left, place.bottom - place.top);
    if pos.cx < largeur && pos.cy < hauteur {
        return;
    }
    (pos.x, pos.y, pos.cx, pos.cy) = (place.left, place.top, largeur, hauteur);
    pos.flags &= !SWP_NOMOVE;
}

/// La place agrandie sur l'écran qui porte la plus grande part de `rect` : la zone de travail
/// de l'écran visé y tient tout entière, l'excédent n'en déborde que d'une partie. `None` si
/// l'écran est illisible.
fn place_agrandie(rect: &RECT) -> Option<RECT> {
    // SAFETY: rectangle local.
    let moniteur = unsafe { MonitorFromRect(rect, MONITOR_DEFAULTTONEAREST) };
    let info = infos_de(moniteur)?;
    let (mut dpi, mut dpi_y) = (0, 0);
    // SAFETY: écran rendu par Windows, sorties locales.
    unsafe { GetDpiForMonitor(moniteur, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y) }.ok()?;
    Some(rect_agrandi(info.rcWork, cadre_au_dpi(dpi)))
}

/// `WM_DPICHANGED`, après winit : une fenêtre agrandie qui vient de changer de DPI (envoyée
/// agrandie sur un écran d'un autre DPI, ou échelle de son écran changée) est reposée à sa place
/// exacte, la zone de travail de son écran débordée du cadre à son nouveau DPI, et la taille de
/// son client est annoncée de nouveau.
///
/// Réduite sur un écran à 96 dpi puis agrandie sur un autre à 144 dpi, Windows la place avec le
/// cadre de l'ancien DPI (une bande de 3 px du bureau reste autour), puis lui donne le nouveau sans la replacer. Et winit garde la taille du
/// client d'une fenêtre agrandie qui change d'échelle, sans l'annoncer : Slint garde la taille
/// logique comptée à l'ancienne échelle, la redemande à la nouvelle (une fois et demie plus
/// grande), et winit rétablit la fenêtre pour la lui donner. Constaté sur Windows 11 :
/// la fenêtre finissait rétablie sur l'autre écran. Annoncé de nouveau (`WM_SIZE`, agrandie), le
/// client se recompte à la nouvelle échelle avant que Slint ne compare.
pub(super) fn agrandie_a_son_nouveau_dpi(hwnd: HWND, dpi: u32) {
    if !est_agrandie(hwnd) {
        return;
    }
    // SAFETY: fenêtre valide.
    let Some(info) = infos_de(unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) }) else {
        return;
    };
    let r = rect_agrandi(info.rcWork, cadre_au_dpi(dpi));
    let (mut actuel, mut client) = (RECT::default(), RECT::default());
    // SAFETY: fenêtre valide, rectangle local.
    if unsafe { GetWindowRect(hwnd, &mut actuel) }.is_ok() && actuel != r {
        // SAFETY: notre fenêtre ; ni ordre ni activation.
        let replacee = unsafe {
            SetWindowPos(
                hwnd,
                None,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
        if let Err(e) = replacee {
            signaler(format_args!(
                "Fenêtre agrandie non replacée après son changement d'échelle : {e}"
            ));
        }
    }
    // SAFETY: fenêtre valide, rectangle local ; `WM_SIZE` ne fait que notifier.
    unsafe {
        if GetClientRect(hwnd, &mut client).is_ok() {
            let taille = (client.right as u32 & 0xFFFF) | ((client.bottom as u32 & 0xFFFF) << 16);
            SendMessageW(
                hwnd,
                WM_SIZE,
                Some(WPARAM(SIZE_MAXIMIZED as usize)),
                Some(LPARAM(taille as isize)),
            );
        }
    }
}

/// Le retrait des barres masquées de l'écran de la fenêtre.
fn retrait_de(barre: &BarreDeTitre, hwnd: HWND) -> Retrait {
    // SAFETY: lecture de l'écran d'une fenêtre valide.
    let ecran = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    retrait(&barre.barres_masquees.borrow(), ecran.0 as isize)
}

/// Vrai si un `WM_SETTINGCHANGE` peut changer les barres des tâches : les réglages de la barre
/// (« TraySettings ») ou la zone de travail (`SPI_SETWORKAREA`, lParam nul). Le thème, les
/// couleurs et les autres diffusions ne relisent rien.
///
/// # Safety
/// `lparam` est celui d'un `WM_SETTINGCHANGE` en cours de traitement.
pub(super) unsafe fn concerne_les_barres(lparam: LPARAM) -> bool {
    if lparam.0 == 0 {
        return true;
    }
    // SAFETY: pour WM_SETTINGCHANGE, un lParam non nul pointe une chaîne terminée par 0,
    // valide pendant tout le message.
    let zone = unsafe { PCWSTR(lparam.0 as *const u16).to_string() };
    zone.is_ok_and(|z| z == "TraySettings")
}

/// Pose l'état des barres des tâches masquées. Une fenêtre agrandie dont le retrait change
/// recalcule son client tout de suite, sans attendre un redimensionnement.
pub(super) fn poser_barres(barre: &BarreDeTitre, hwnd: HWND, barres: Vec<(isize, Bord)>) {
    let avant = retrait_de(barre, hwnd);
    *barre.barres_masquees.borrow_mut() = barres;
    if est_agrandie(hwnd) && retrait_de(barre, hwnd) != avant {
        // SAFETY: notre fenêtre ; ni déplacement ni taille, seulement un nouveau WM_NCCALCSIZE.
        let recalcul = unsafe {
            SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
        if let Err(e) = recalcul {
            signaler(format_args!(
                "Client de la fenêtre agrandie non recalculé : {e}"
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agrandie_deborde_la_zone_de_travail_du_cadre() {
        let travail = RECT {
            left: -3840,
            top: 40,
            right: 0,
            bottom: 2160,
        };
        let r = rect_agrandi(travail, 11);
        assert_eq!((r.left, r.top, r.right, r.bottom), (-3851, 29, 11, 2171));
        assert_eq!((r.right - r.left, r.bottom - r.top), (3862, 2142));
    }

    #[test]
    fn borne_jamais_sous_l_ecran_deborde_ni_au_dela_de_16_bits() {
        let ecran = RECT {
            left: -3840,
            top: 0,
            right: 0,
            bottom: 2160,
        };
        // Le bureau entier plus petit que l'écran agrandi débordé de son cadre (150 %) : c'est
        // l'écran qui borne.
        assert_eq!(borne_de_taille((3000, 2000), ecran, 12), (3864, 2184));
        assert_eq!(borne_de_taille((7700, 2200), ecran, 12), (7700, 2200));
        assert_eq!(
            borne_de_taille((40_000, 40_000), ecran, 12),
            (32_767, 32_767)
        );
    }
}
