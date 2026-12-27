//! La place d'une fenêtre sur les écrans : lue et posée par `GetWindowPlacement` et
//! `SetWindowPlacement` (essai E1, piège 5), jamais par les tailles de Slint, que winit compte
//! avec une barre de titre que la fenêtre n'a pas. Le choix de la place est pur :
//! `recif_core::place`.

use std::io;

use recif_core::place::{Ecran, Place, Rect};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST,
    MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MONITORINFOEXW, MonitorFromPoint, MonitorFromRect,
    MonitorFromWindow,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetForegroundWindow, GetWindowPlacement, GetWindowRect, SW_HIDE,
    SW_SHOWMAXIMIZED, SW_SHOWMINIMIZED, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOZORDER,
    SetWindowPlacement, SetWindowPos, ShowWindow, WINDOWPLACEMENT, WPF_RESTORETOMAXIMIZED,
};
use windows::core::BOOL;

use crate::erreurs::erreur_io;

fn vers_rect(r: RECT) -> Rect {
    Rect {
        gauche: r.left,
        haut: r.top,
        droite: r.right,
        bas: r.bottom,
    }
}

fn hwnd(fenetre: isize) -> HWND {
    HWND(fenetre as *mut std::ffi::c_void)
}

/// Vrai si `fenetre` est celle où va le clavier.
pub fn au_premier_plan(fenetre: isize) -> bool {
    // SAFETY: simple lecture.
    hwnd(fenetre) == unsafe { GetForegroundWindow() }
}

/// Les points par pouce de l'écran `moniteur` ; 96 (100 %) si Windows ne les dit pas.
fn dpi_de_l_ecran(moniteur: HMONITOR) -> u32 {
    let (mut dpi, mut dpi_y) = (0, 0);
    // SAFETY: écran rendu par Windows, sorties locales.
    let lu = unsafe { GetDpiForMonitor(moniteur, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y) };
    if lu.is_ok() { dpi } else { 96 }
}

/// Les points par pouce auxquels la fenêtre `fenetre` se dessine ; 0 si elle n'existe plus.
pub fn dpi_de(fenetre: isize) -> u32 {
    // SAFETY: simple lecture ; une fenêtre détruite rend 0.
    unsafe { GetDpiForWindow(hwnd(fenetre)) }
}

/// L'écran `moniteur` : son nom de périphérique, son rectangle et sa zone de travail.
fn ecran(moniteur: HMONITOR) -> Option<Ecran> {
    let mut info = MONITORINFOEXW {
        monitorInfo: MONITORINFO {
            cbSize: size_of::<MONITORINFOEXW>() as u32,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: structure locale complète, dont la taille annoncée est celle de MONITORINFOEXW.
    let lu = unsafe { GetMonitorInfoW(moniteur, &mut info as *mut MONITORINFOEXW as *mut _) };
    if !lu.as_bool() {
        return None;
    }
    let fin = info
        .szDevice
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(info.szDevice.len());
    Some(Ecran {
        nom: String::from_utf16_lossy(&info.szDevice[..fin]),
        rect: vers_rect(info.monitorInfo.rcMonitor),
        travail: vers_rect(info.monitorInfo.rcWork),
        dpi: dpi_de_l_ecran(moniteur),
    })
}

/// Tous les écrans présents.
pub fn ecrans() -> Vec<Ecran> {
    unsafe extern "system" fn un_ecran(
        moniteur: HMONITOR,
        _: HDC,
        _: *mut RECT,
        liste: LPARAM,
    ) -> BOOL {
        // SAFETY: `liste` est le vecteur passé à EnumDisplayMonitors, vivant pendant l'appel.
        let liste = unsafe { &mut *(liste.0 as *mut Vec<Ecran>) };
        liste.extend(ecran(moniteur));
        true.into()
    }
    let mut liste: Vec<Ecran> = Vec::new();
    // SAFETY: rappel appelé pendant l'énumération seulement ; `liste` vit jusqu'au bout.
    let _ = unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(un_ecran),
            LPARAM(&mut liste as *mut Vec<Ecran> as isize),
        )
    };
    liste
}

/// La souris, en pixels physiques du bureau ; `None` si elle est illisible (bureau sécurisé).
pub fn pointeur() -> Option<(i32, i32)> {
    let mut point = POINT::default();
    // SAFETY: point local.
    unsafe { GetCursorPos(&mut point) }.ok()?;
    Some((point.x, point.y))
}

/// L'écran de la souris : celui où l'utilisateur travaille, où s'ouvre une fenêtre.
pub fn ecran_courant() -> Option<Ecran> {
    ecran_au_point(pointeur().map(|(x, y)| POINT { x, y }))
}

/// L'écran du point ; sans point (pointeur illisible : bureau sécurisé de l'ouverture de
/// session, session verrouillée), l'écran principal, dont le coin est l'origine du bureau.
fn ecran_au_point(point: Option<POINT>) -> Option<Ecran> {
    let point = point.unwrap_or_default();
    // SAFETY: simple recherche de l'écran d'un point.
    ecran(unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTOPRIMARY) })
}

/// L'écran où se tient la fenêtre `fenetre` (le plus proche, si elle est hors de tout écran).
pub fn ecran_de(fenetre: isize) -> Option<Ecran> {
    // SAFETY: simple recherche de l'écran d'une fenêtre ; une fenêtre détruite donne le plus
    // proche du point zéro.
    ecran(unsafe { MonitorFromWindow(hwnd(fenetre), MONITOR_DEFAULTTONEAREST) })
}

/// Les coordonnées de `WINDOWPLACEMENT` (d'une fenêtre qui n'est pas un outil) sont celles de
/// l'espace de travail : elles partent du coin de la zone de travail de l'écran où tombe le
/// rectangle. Constaté sur Windows 11 : sous une barre posée en haut d'un écran, Windows décale de
/// la hauteur de cette barre, différente d'un écran à l'autre ; Chromium et ReactOS comptent de même.
/// Rend ce décalage, à ajouter pour avoir des coordonnées d'écran. Les deux repères ne diffèrent
/// que de quelques dizaines de pixels : `rect` peut être compté dans l'un ou l'autre.
fn decalage_travail(rect: &Rect) -> (i32, i32) {
    let r = RECT {
        left: rect.gauche,
        top: rect.haut,
        right: rect.droite,
        bottom: rect.bas,
    };
    // SAFETY: simple recherche de l'écran d'un rectangle local.
    ecran(unsafe { MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST) })
        .map_or((0, 0), |e| e.decalage_travail())
}

/// La place que donne l'état `montree` d'une fenêtre (`showCmd` de `GetWindowPlacement`), son
/// rectangle rétabli `normal` (espace de travail de son écran, décalé de `decalage`) et son
/// rectangle à l'écran `fenetre`. Réduite, elle est agrandie si elle doit le redevenir
/// (`revient_agrandie`) ; sinon `None` : ancrée ou non, on ne sait plus où elle était.
///
/// Rétablie, sa place est `fenetre` : ancrée par Snap (Win+←, dispositions d'ancrage), elle
/// reste `SW_SHOWNORMAL` et Windows ne met pas `normal` à jour, qui la rouvrirait à sa place
/// d'avant l'ancrage. Chromium fait de même. Agrandie, sa place est `normal`, ramené en
/// coordonnées d'écran.
fn place_lue(
    montree: u32,
    revient_agrandie: bool,
    normal: Rect,
    fenetre: Rect,
    decalage: (i32, i32),
) -> Option<Place> {
    let reduite = montree == SW_SHOWMINIMIZED.0 as u32;
    if reduite && !revient_agrandie {
        None
    } else if reduite || montree == SW_SHOWMAXIMIZED.0 as u32 {
        Some(Place {
            rect: normal.decale(decalage.0, decalage.1),
            agrandie: true,
        })
    } else {
        Some(Place {
            rect: fenetre,
            agrandie: false,
        })
    }
}

/// La place de la fenêtre : son rectangle rétabli, en coordonnées d'écran, et son
/// agrandissement (voir [`place_lue`]).
pub fn lire_place(fenetre: isize) -> Option<Place> {
    let h = hwnd(fenetre);
    let mut placement = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    let mut rect = RECT::default();
    // SAFETY: structure et rectangle locaux, la taille de la structure est donnée.
    unsafe {
        GetWindowPlacement(h, &mut placement).ok()?;
        GetWindowRect(h, &mut rect).ok()?;
    }
    let normal = vers_rect(placement.rcNormalPosition);
    place_lue(
        placement.showCmd,
        placement.flags.contains(WPF_RESTORETOMAXIMIZED),
        normal,
        vers_rect(rect),
        decalage_travail(&normal),
    )
}

/// Pose le rectangle rétabli `rect` (coordonnées d'écran) d'une fenêtre cachée, qui le reste.
/// Son agrandissement se demande ensuite à Slint : winit le pose sans montrer la fenêtre.
pub fn poser_cachee(fenetre: isize, rect: &Rect) -> io::Result<()> {
    let (dx, dy) = decalage_travail(rect);
    let normal = rect.decale(-dx, -dy);
    let placement = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        showCmd: SW_HIDE.0 as u32,
        ptMinPosition: POINT { x: -1, y: -1 },
        ptMaxPosition: POINT { x: -1, y: -1 },
        rcNormalPosition: RECT {
            left: normal.gauche,
            top: normal.haut,
            right: normal.droite,
            bottom: normal.bas,
        },
        ..Default::default()
    };
    let h = hwnd(fenetre);
    // SAFETY: fenêtre cachée du processus ; lecture de son DPI ; structure complète, vivante
    // pendant l'appel.
    unsafe {
        // Sans effet sur une fenêtre cachée, sinon de consommer le premier `ShowWindow` du
        // processus, qui prendrait l'état de son lancement (STARTUPINFO, piège 11 de E1).
        let _ = ShowWindow(h, SW_HIDE);
        let dpi = GetDpiForWindow(h);
        SetWindowPlacement(h, &placement).map_err(erreur_io)?;
        // Passer sur un écran d'une autre échelle fait redimensionner la fenêtre par winit
        // (même taille logique) : posée une seconde fois, sur le bon écran, la place est
        // exacte.
        if GetDpiForWindow(h) != dpi {
            SetWindowPlacement(h, &placement).map_err(erreur_io)?;
        }
    }
    Ok(())
}

/// Pose une fenêtre cachée pour que son cadre visible tombe au pixel sur `visible` (coordonnées
/// d'écran) : celui que DWM compose (`DWMWA_EXTENDED_FRAME_BOUNDS`), sans le cadre de
/// redimensionnement invisible que Windows garde à gauche, à droite et en bas (9 px à 144 dpi,
/// dont DWM montre une bordure de 2 px). Posée une première fois sur `visible`, sur son écran et
/// à son DPI, puis élargie de ce que DWM y dit invisible. DWM le sait déjà d'une fenêtre cachée.
/// Pour la fenêtre d'essai (`--place`, R325).
pub fn poser_cachee_au_cadre_visible(fenetre: isize, visible: &Rect) -> io::Result<()> {
    poser_cachee(fenetre, visible)?;
    let h = hwnd(fenetre);
    let (mut rect, mut compose) = (RECT::default(), RECT::default());
    // SAFETY: fenêtre du processus ; sorties locales, à leur taille.
    unsafe {
        GetWindowRect(h, &mut rect).map_err(erreur_io)?;
        DwmGetWindowAttribute(
            h,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut compose as *mut RECT as *mut std::ffi::c_void,
            size_of::<RECT>() as u32,
        )
        .map_err(erreur_io)?;
    }
    let elargie = Rect {
        gauche: visible.gauche - (compose.left - rect.left),
        haut: visible.haut - (compose.top - rect.top),
        droite: visible.droite + (rect.right - compose.right),
        bas: visible.bas + (rect.bottom - compose.bottom),
    };
    poser_cachee(fenetre, &elargie)
}

/// Le côté d'une fenêtre rapetissée (voir [`rapetisser`]), en pixels physiques : son image ne
/// garde plus que quelques centaines de kilo-octets.
pub const COTE_RAPETISSEE: i32 = 256;

/// Rapetisse la fenêtre à [`COTE_RAPETISSEE`] de côté (ou à sa taille minimale), sans l'activer,
/// et rend son rectangle d'avant. Pour une fenêtre masquée par DWM sur le point d'être cachée :
/// peinte à cette taille, elle rend l'image de sa taille d'avant (31 Mo pour un écran 4K), que
/// le moteur logiciel ne remplace qu'en peignant, et rien ne se peint dans une fenêtre cachée.
/// Le carré reste dans son écran (voir [`coin_rapetisse`]). Une fois cachée, elle reprend son
/// rectangle avec [`reprendre_sa_taille`].
pub fn rapetisser(fenetre: isize) -> io::Result<Rect> {
    let h = hwnd(fenetre);
    let mut avant = RECT::default();
    // SAFETY: fenêtre du processus, rectangle local.
    unsafe { GetWindowRect(h, &mut avant) }.map_err(erreur_io)?;
    let avant = vers_rect(avant);
    let (x, y) = match ecran_de(fenetre) {
        Some(ecran) => coin_rapetisse(&avant, &ecran.rect),
        None => (avant.gauche, avant.haut),
    };
    // SAFETY: fenêtre du processus ; sans activation.
    unsafe {
        SetWindowPos(
            h,
            None,
            x,
            y,
            COTE_RAPETISSEE,
            COTE_RAPETISSEE,
            SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE,
        )
    }
    .map_err(erreur_io)?;
    Ok(avant)
}

/// Le coin de la fenêtre `fenetre` rapetissée : le sien, ramené dans `ecran`, l'écran où elle se
/// tient, pour que le carré y tienne entier. Sinon, un coin sur un autre écran (le cadre d'une
/// fenêtre agrandie déborde, une fenêtre peut chevaucher deux écrans) la ferait changer d'écran,
/// et d'échelle si les deux n'ont pas la même.
fn coin_rapetisse(fenetre: &Rect, ecran: &Rect) -> (i32, i32) {
    (
        fenetre
            .gauche
            .min(ecran.droite - COTE_RAPETISSEE)
            .max(ecran.gauche),
        fenetre
            .haut
            .min(ecran.bas - COTE_RAPETISSEE)
            .max(ecran.haut),
    )
}

/// Rend à la fenêtre rapetissée, cachée, le rectangle `rect` qu'elle avait (voir
/// [`rapetisser`]) : agrandie, elle le reste, et se montrera à sa taille. Sans activation ; une
/// fenêtre cachée le reste.
pub fn reprendre_sa_taille(fenetre: isize, rect: &Rect) -> io::Result<()> {
    // SAFETY: fenêtre du processus ; ni ordre ni activation.
    unsafe {
        SetWindowPos(
            hwnd(fenetre),
            None,
            rect.gauche,
            rect.haut,
            rect.largeur(),
            rect.hauteur(),
            SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE,
        )
    }
    .map_err(erreur_io)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::essais::jamais_au_premier_plan;

    use windows::Win32::Foundation::{LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, SHOW_WINDOW_CMD,
        SW_SHOWNORMAL, WINDOW_EX_STYLE, WNDCLASSW, WS_OVERLAPPEDWINDOW,
    };
    use windows::core::w;

    unsafe extern "system" fn procedure_essai(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        // SAFETY: procédure par défaut, arguments reçus de Windows.
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    /// Une fenêtre cachée de premier niveau, avec le cadre que winit demande.
    fn fenetre_cachee() -> HWND {
        // SAFETY: inscription d'une classe d'essai (un échec « déjà inscrite » est sans effet)
        // puis création d'une fenêtre sur le fil du test.
        unsafe {
            let module = GetModuleHandleW(None).expect("module");
            let classe = WNDCLASSW {
                lpfnWndProc: Some(procedure_essai),
                hInstance: module.into(),
                lpszClassName: w!("Recif.Essai.Place"),
                ..Default::default()
            };
            RegisterClassW(&classe);
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("Recif.Essai.Place"),
                w!("essai"),
                WS_OVERLAPPEDWINDOW,
                100,
                100,
                800,
                600,
                None,
                None,
                Some(module.into()),
                None,
            )
            .expect("fenêtre d'essai")
        }
    }

    #[test]
    fn coin_rapetisse_ramene_dans_l_ecran() {
        let r = |gauche, haut, droite, bas| Rect {
            gauche,
            haut,
            droite,
            bas,
        };
        // Un écran 4K, à gauche du principal.
        let ecran = r(-3840, 0, 0, 2160);
        // Dedans : le coin de la fenêtre.
        assert_eq!(
            coin_rapetisse(&r(-2904, 660, -1904, 1660), &ecran),
            (-2904, 660)
        );
        // Agrandie : son cadre déborde de 11 px à gauche.
        assert_eq!(coin_rapetisse(&r(-3851, 49, 11, 2171), &ecran), (-3840, 49));
        // Le coin à droite et en bas : le carré reste entier dans l'écran.
        assert_eq!(
            coin_rapetisse(&r(-104, 2060, 696, 2660), &ecran),
            (-COTE_RAPETISSEE, 2160 - COTE_RAPETISSEE)
        );
    }

    #[test]
    fn rapetissee_sans_bouger_puis_rendue_a_sa_taille() {
        // Fenêtre rétablie ; l'agrandie, avec la barre de titre et un vrai `SW_MAXIMIZE`, est
        // essayée dans `chrome::tests`.
        let h = fenetre_cachee();
        let rect = |h| {
            let mut r = RECT::default();
            // SAFETY: fenêtre créée par ce fil ; rectangle local.
            unsafe { GetWindowRect(h, &mut r) }.expect("rectangle");
            vers_rect(r)
        };
        let avant = rect(h);
        assert_eq!(rapetisser(h.0 as isize).expect("rapetissée"), avant);
        jamais_au_premier_plan("rapetissée");
        let r = rect(h);
        assert_eq!(
            (r.gauche, r.haut),
            (avant.gauche, avant.haut),
            "pas déplacée"
        );
        assert_eq!(
            (r.largeur(), r.hauteur()),
            (COTE_RAPETISSEE, COTE_RAPETISSEE)
        );
        reprendre_sa_taille(h.0 as isize, &avant).expect("taille rendue");
        jamais_au_premier_plan("rendue à sa taille");
        assert_eq!(rect(h), avant);
        // SAFETY: fenêtre créée par ce fil.
        unsafe { DestroyWindow(h) }.expect("destruction");
    }

    #[test]
    fn place_lue_selon_l_etat_de_la_fenetre() {
        // Le rectangle rétabli, dans l'espace de travail d'un écran sous une barre des tâches
        // de 48 px à gauche et une barre d'appli de 60 px en haut.
        let normal = Rect {
            gauche: 100,
            haut: 50,
            droite: 900,
            bas: 650,
        };
        // Ancrée par Snap sur la moitié gauche : Windows n'a pas mis `normal` à jour.
        let ancree = Rect {
            gauche: 41,
            haut: 60,
            droite: 1007,
            bas: 1080,
        };
        let lue = |montree: SHOW_WINDOW_CMD, revient_agrandie| {
            let montree = montree.0 as u32;
            place_lue(montree, revient_agrandie, normal, ancree, (48, 60))
        };
        let agrandie = Some(Place {
            rect: normal.decale(48, 60),
            agrandie: true,
        });
        assert_eq!(lue(SW_SHOWMAXIMIZED, false), agrandie);
        // Rétablie (ancrée ou non) : là où elle est à l'écran, quoi que Windows garde de son dernier
        // passage dans la barre des tâches.
        let retablie = Some(Place {
            rect: ancree,
            agrandie: false,
        });
        assert_eq!(lue(SW_SHOWNORMAL, false), retablie);
        assert_eq!(lue(SW_SHOWNORMAL, true), retablie);
        // Agrandie puis réduite, elle revient agrandie ; réduite autrement, on ne sait pas.
        assert_eq!(lue(SW_SHOWMINIMIZED, true), agrandie);
        assert_eq!(lue(SW_SHOWMINIMIZED, false), None);
    }

    /// Sur chaque écran, la place posée est celle que la fenêtre prend : les coordonnées de
    /// `WINDOWPLACEMENT` partent de la zone de travail de l'écran du rectangle. Le décalage ne
    /// s'essaie que si un écran a une barre en haut ou à gauche.
    #[test]
    fn place_posee_au_pixel_pres_sur_chaque_ecran() {
        // Comme l'appli (manifeste PerMonitorV2) : des coordonnées physiques sur chaque écran.
        // SAFETY: réglage du fil du test, avant ses fenêtres.
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        let ecrans = ecrans();
        assert!(!ecrans.is_empty());
        for ecran in ecrans {
            let h = fenetre_cachee();
            let t = ecran.travail;
            let rect = Rect {
                gauche: t.gauche + 50,
                haut: t.haut + 40,
                droite: t.gauche + 50 + 600,
                bas: t.haut + 40 + 400,
            };
            poser_cachee(h.0 as isize, &rect).expect("place posée");
            jamais_au_premier_plan(&ecran.nom);
            let mut reelle = RECT::default();
            // SAFETY: fenêtre créée par ce fil ; rectangle local.
            unsafe { GetWindowRect(h, &mut reelle) }.expect("rectangle");
            assert_eq!(
                vers_rect(reelle),
                rect,
                "{} (décalage du travail {:?})",
                ecran.nom,
                ecran.decalage_travail()
            );
            assert_eq!(lire_place(h.0 as isize).map(|p| p.rect), Some(rect));
            // SAFETY: fenêtre créée par ce fil.
            unsafe { DestroyWindow(h) }.expect("destruction");
        }
    }

    #[test]
    fn sans_pointeur_l_ecran_principal() {
        // Pointeur illisible (bureau sécurisé, session verrouillée) : l'écran principal, celui
        // dont le coin est l'origine du bureau.
        let ecran = ecran_au_point(None).expect("écran principal");
        assert!(ecran.nom.starts_with(r"\\.\"), "{}", ecran.nom);
        assert_eq!((ecran.rect.gauche, ecran.rect.haut), (0, 0));
        assert!(ecran.rect.largeur() > 0 && ecran.travail.hauteur() > 0);
        // Un point de l'écran principal donne le même.
        assert_eq!(ecran_au_point(Some(POINT { x: 10, y: 10 })), Some(ecran));
    }
}
