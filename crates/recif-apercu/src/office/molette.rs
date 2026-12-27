//! La molette dans le document. La fenêtre enfant est éteinte : la souris et le clavier restent à
//! Récif, qui rend la molette au document, par des messages postés, sans jamais l'attendre.
//!
//! Word et PowerPoint défilent à `WM_MOUSEWHEEL`. Excel l'ignore tant qu'il n'a pas le clavier : ce
//! sont les flèches de ses barres de défilement qui reçoivent un clic, trois par cran.

use std::ffi::c_void;

use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
use windows::Win32::UI::WindowsAndMessaging::{
    CWP_SKIPINVISIBLE, CWP_SKIPTRANSPARENT, ChildWindowFromPointEx, EnumChildWindows,
    GetClientRect, IsWindowVisible, PostMessageW, WHEEL_DELTA, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL,
};

use super::Defilement;
use super::fenetres::{ajouter, classe};

/// Un tableau d'Excel, et une barre de défilement d'Office : sa fenêtre porte celle qui la dessine.
pub(super) const TABLEAU: &str = "EXCEL7";
const BARRE: &str = "NUIScrollbar";
/// Le bouton gauche tenu, dans un message de la souris.
const BOUTON_GAUCHE: usize = 1;
/// Les lignes d'un cran, comme Windows d'origine, et ce qu'un seul message peut en porter.
const LIGNES_PAR_CRAN: i32 = 3;
const LIGNES_AU_PLUS: i32 = 30;

/// Fait défiler ce qui est montré dans la fenêtre enfant `hwnd`.
pub(super) fn defiler(hwnd: isize, defilement: Defilement) {
    let enfant = HWND(hwnd as *mut c_void);
    let (x, y) = defilement.point;
    let mut ecran = POINT { x, y };
    // SAFETY: point local ; une fenêtre partie le laisse tel quel, et rien n'est trouvé dessous.
    let _ = unsafe { ClientToScreen(enfant, &mut ecran) };
    let Some(cible) = la_plus_profonde(enfant, ecran) else {
        return;
    };
    if classe(cible) == TABLEAU {
        cliquer_la_barre(cible, defilement);
        return;
    }
    let (message, delta) = if defilement.en_largeur {
        // Windows compte à l'inverse en largeur : positif vers la droite.
        (WM_MOUSEHWHEEL, -defilement.delta)
    } else {
        (WM_MOUSEWHEEL, defilement.delta)
    };
    let delta = delta.clamp(i16::MIN.into(), i16::MAX.into()) as i16;
    poster(
        cible,
        message,
        usize::from(delta as u16) << 16,
        (ecran.x, ecran.y),
    );
}

/// La fenêtre visible la plus profonde sous le point `ecran`, dans `enfant` ; aucune, il est vide.
fn la_plus_profonde(enfant: HWND, ecran: POINT) -> Option<HWND> {
    let mut ici = enfant;
    loop {
        let mut point = ecran;
        // SAFETY: point local ; ces appels ne parlent pas à la fenêtre.
        let dessous = unsafe {
            let _ = ScreenToClient(ici, &mut point);
            ChildWindowFromPointEx(ici, point, CWP_SKIPINVISIBLE | CWP_SKIPTRANSPARENT)
        };
        if dessous.is_invalid() || dessous == ici {
            return (ici != enfant).then_some(ici);
        }
        ici = dessous;
    }
}

/// Clique les flèches de la barre de défilement de `tableau`.
fn cliquer_la_barre(tableau: HWND, defilement: Defilement) {
    let mut dedans: Vec<HWND> = Vec::new();
    // SAFETY: `ajouter` n'écrit que dans `dedans`, qui vit pendant l'énumération.
    let _ = unsafe {
        EnumChildWindows(
            Some(tableau),
            Some(ajouter),
            LPARAM(&raw mut dedans as isize),
        )
    };
    let barre = dedans.windows(2).find_map(|voisines| {
        let [barre, dessin] = voisines else {
            return None;
        };
        let (largeur, hauteur) = taille(*dessin);
        // SAFETY: sans pointeur.
        let visible = unsafe { IsWindowVisible(*barre) }.as_bool();
        let la_bonne = visible && (largeur > hauteur) == defilement.en_largeur;
        (classe(*barre) == BARRE && la_bonne).then_some((*dessin, largeur, hauteur))
    });
    let Some((dessin, largeur, hauteur)) = barre else {
        return;
    };
    let lignes = lignes(defilement.delta);
    let au_debut = lignes > 0;
    // Le milieu de la flèche, carrée, d'un bout ou de l'autre.
    let point = if defilement.en_largeur {
        let bout = hauteur / 2;
        (if au_debut { bout } else { largeur - bout }, bout)
    } else {
        let bout = largeur / 2;
        (bout, if au_debut { bout } else { hauteur - bout })
    };
    for _ in 0..lignes.abs() {
        poster(dessin, WM_MOUSEMOVE, 0, point);
        poster(dessin, WM_LBUTTONDOWN, BOUTON_GAUCHE, point);
        poster(dessin, WM_LBUTTONUP, 0, point);
    }
}

/// Les lignes que vaut `delta`, au moins une.
pub(super) fn lignes(delta: i32) -> i32 {
    let lignes = delta.saturating_mul(LIGNES_PAR_CRAN) / WHEEL_DELTA as i32;
    let lignes = if lignes == 0 { delta.signum() } else { lignes };
    lignes.clamp(-LIGNES_AU_PLUS, LIGNES_AU_PLUS)
}

fn taille(hwnd: HWND) -> (i32, i32) {
    let mut zone = RECT::default();
    // SAFETY: sortie locale ; une fenêtre partie n'a pas de taille.
    let _ = unsafe { GetClientRect(hwnd, &mut zone) };
    (zone.right, zone.bottom)
}

fn poster(hwnd: HWND, message: u32, wparam: usize, (x, y): (i32, i32)) {
    // Chaque moitié est un `i16` : un écran à gauche du principal a des x négatifs.
    let point = (u32::from(y as u16) << 16) | u32::from(x as u16);
    // SAFETY: posté, sans attente ; une fenêtre partie rend une erreur.
    let _ = unsafe {
        PostMessageW(
            Some(hwnd),
            message,
            WPARAM(wparam),
            LPARAM(point as i32 as isize),
        )
    };
}
