//! La souris sur la fenêtre : le test de position (`WM_NCHITTEST` : bande de titre, bouton
//! Agrandir rendu à Windows pour Snap Layouts, bord haut), le bouton Agrandir en zone non
//! cliente, et les boutons Précédent et Suivant.

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FAPPCOMMAND_MASK, HTCAPTION, HTCLIENT, HTLEFT, HTMAXBUTTON, HTRIGHT, HTTOP, HTTOPLEFT,
    HTTOPRIGHT, PostMessageW, SC_MAXIMIZE, SC_RESTORE, WM_SYSCOMMAND, XBUTTON1, XBUTTON2,
};

use recif_core::chrome::{Zone, zone_au_point};

use super::geometrie::{epaisseur_cadre, est_agrandie};
use super::{BarreDeTitre, Sens};
use crate::incidents::signaler;

/// Un bord gauche ou droit de Windows qui touche le haut devient un coin : le haut du cadre
/// appartient au client, Windows ne le voit donc plus. Agrandie, la fenêtre n'a pas de bord.
fn coin_haut(ht: u32, y: i32, agrandie: bool, bord: i32) -> u32 {
    if agrandie || y >= bord {
        ht
    } else if ht == HTLEFT {
        HTTOPLEFT
    } else if ht == HTRIGHT {
        HTTOPRIGHT
    } else {
        ht
    }
}

fn code_de(zone: Zone) -> u32 {
    match zone {
        Zone::Client => HTCLIENT,
        Zone::Deplacer => HTCAPTION,
        Zone::Agrandir => HTMAXBUTTON,
        Zone::BordHaut => HTTOP,
    }
}

/// Agrandit ou rétablit la fenêtre, comme le bouton de Windows.
pub(super) fn basculer_agrandissement(hwnd: HWND) {
    let commande = if est_agrandie(hwnd) {
        SC_RESTORE
    } else {
        SC_MAXIMIZE
    };
    // SAFETY: message posté à notre propre fenêtre.
    if let Err(e) = unsafe {
        PostMessageW(
            Some(hwnd),
            WM_SYSCOMMAND,
            WPARAM(commande as usize),
            LPARAM(0),
        )
    } {
        signaler(format_args!("Bascule de l'agrandissement refusée : {e}"));
    }
}

/// Demande `WM_NCMOUSELEAVE` quand la souris quittera la zone non cliente.
pub(super) fn suivre_sortie_non_cliente(hwnd: HWND) {
    let mut suivi = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE | TME_NONCLIENT,
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    // SAFETY: structure locale complète. Un échec laisse seulement le survol allumé jusqu'au
    // prochain mouvement.
    let _ = unsafe { TrackMouseEvent(&mut suivi) };
}

/// Le point d'un message de souris, en pixels physiques du client : `lparam` le donne tel quel,
/// ou en coordonnées d'écran (`de_l_ecran`) pour un message de la zone non cliente.
pub(super) fn point_du_client(hwnd: HWND, lparam: LPARAM, de_l_ecran: bool) -> (i32, i32) {
    let mut p = POINT {
        x: (lparam.0 & 0xFFFF) as u16 as i16 as i32,
        y: ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32,
    };
    if de_l_ecran {
        // SAFETY: fenêtre valide, point local.
        let _ = unsafe { ScreenToClient(hwnd, &mut p) };
    }
    (p.x, p.y)
}

/// Le sens d'un bouton X de la souris (`WM_XBUTTON*` et `WM_NCXBUTTON*` : le bouton est dans le
/// mot haut de wParam).
pub(super) fn sens_du_bouton(wparam: WPARAM) -> Option<Sens> {
    match (wparam.0 >> 16) as u16 {
        XBUTTON1 => Some(Sens::Precedent),
        XBUTTON2 => Some(Sens::Suivant),
        _ => None,
    }
}

/// Le sens d'une commande `WM_APPCOMMAND` (`GET_APPCOMMAND_LPARAM` : le mot haut de lParam,
/// sans ses 4 bits d'appareil).
pub(super) fn sens_de_la_commande(lparam: LPARAM) -> Option<Sens> {
    // APPCOMMAND_BROWSER_BACKWARD et APPCOMMAND_BROWSER_FORWARD (winuser.h).
    const PRECEDENT: u32 = 1;
    const SUIVANT: u32 = 2;
    match ((lparam.0 >> 16) as u32 & 0xFFFF) & !FAPPCOMMAND_MASK {
        PRECEDENT => Some(Sens::Precedent),
        SUIVANT => Some(Sens::Suivant),
        _ => None,
    }
}

pub(super) fn tester_zone(
    barre: &BarreDeTitre,
    hwnd: HWND,
    defaut: LRESULT,
    lparam: LPARAM,
) -> LRESULT {
    let (x, y) = point_du_client(hwnd, lparam, true);
    let (agrandie, bord) = (est_agrandie(hwnd), epaisseur_cadre(hwnd));
    let ht = defaut.0 as u32;
    let code = if ht == HTCLIENT {
        // SAFETY: lecture du DPI de notre fenêtre.
        let echelle = unsafe { GetDpiForWindow(hwnd) } as f32 / 96.0;
        let zone = zone_au_point(&barre.zones.borrow(), echelle, x, y, agrandie, bord);
        code_de(zone)
    } else {
        // Bords de Windows, hors du client.
        coin_haut(ht, y, agrandie, bord)
    };
    LRESULT(code as isize)
}

#[cfg(test)]
mod tests {
    use super::*;

    use windows::Win32::UI::WindowsAndMessaging::HTBOTTOM;

    #[test]
    fn coin_haut_des_bords_gauche_et_droit() {
        assert_eq!(coin_haut(HTLEFT, 3, false, 8), HTTOPLEFT);
        assert_eq!(coin_haut(HTRIGHT, 3, false, 8), HTTOPRIGHT);
    }

    #[test]
    fn coin_haut_ni_agrandie_ni_plus_bas() {
        assert_eq!(coin_haut(HTLEFT, 3, true, 8), HTLEFT);
        assert_eq!(coin_haut(HTRIGHT, 3, true, 8), HTRIGHT);
        assert_eq!(coin_haut(HTLEFT, 20, false, 8), HTLEFT);
        assert_eq!(coin_haut(HTRIGHT, 20, false, 8), HTRIGHT);
        assert_eq!(coin_haut(HTBOTTOM, 3, false, 8), HTBOTTOM);
    }
}
