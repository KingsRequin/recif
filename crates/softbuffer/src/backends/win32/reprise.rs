//! Une image qui n'a pas pu se copier en place : la fenêtre se redessine un peu plus tard, un nombre borné de
//! fois. Une fenêtre au repos garderait sinon l'image fausse, que rien d'autre ne redessine. Jamais aussitôt :
//! le dessin suivant échouerait de même, et la boucle tournerait à vide.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ptr;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi;
#[cfg(not(test))]
use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindowVisible};
use windows_sys::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

/// Entre deux redessins, en millisecondes.
const DELAI: u32 = 80;
/// Combien de redessins se demandent au plus, soit 4 s : un contexte est resté faux par moments pendant 2,3 s.
const REDESSINS: u32 = 50;
/// La minuterie, sur la fenêtre elle-même : d'un numéro que ni winit ni Récif ne prennent.
const MINUTERIE: usize = 0x5342_5231;

thread_local! {
    /// Les fenêtres de ce fil dont la dernière image n'est pas sûre, et leurs redessins demandés.
    static RATEES: RefCell<HashMap<usize, u32>> = RefCell::new(HashMap::new());
}

fn avec_les_ratees<R>(action: impl FnOnce(&mut HashMap<usize, u32>) -> R) -> R {
    RATEES.with(|ratees| action(&mut ratees.borrow_mut()))
}

static SORTIE: OnceLock<fn(&str)> = OnceLock::new();

/// Branche ce qui reçoit chaque échec de la copie d'une image à l'écran ; sans effet la seconde fois.
pub fn signaler_les_copies_ratees(sortie: fn(&str)) {
    let _ = SORTIE.set(sortie);
}

fn signaler(texte: &str) {
    if let Some(sortie) = SORTIE.get() {
        sortie(texte);
    }
}

/// Une image de `fenetre` vient de se copier, en place si `sure`.
pub(super) fn copiee(fenetre: HWND, sure: bool) {
    if sure {
        oublier(fenetre);
        return;
    }
    let demandes = avec_les_ratees(|ratees| {
        let connue = ratees.get(&(fenetre as usize)).copied();
        ratees.entry(fenetre as usize).or_insert(0);
        connue
    });
    match demandes {
        None => {
            // SAFETY: une fenêtre de ce fil ; détruite, elle refuse la minuterie.
            if unsafe { SetTimer(fenetre, MINUTERIE, DELAI, Some(echue)) } != 0 {
                signaler("Image non copiée en place à l'écran : la fenêtre se redessinera");
            } else {
                // Le prochain échec la redemandera.
                avec_les_ratees(|ratees| ratees.remove(&(fenetre as usize)));
                signaler(
                    "Image non copiée en place à l'écran, et aucune minuterie pour la redessiner",
                );
            }
        }
        Some(REDESSINS) => {
            // Une seule fois : les échecs suivants n'y changent rien.
            avec_les_ratees(|ratees| ratees.insert(fenetre as usize, REDESSINS + 1));
            signaler("Image toujours pas en place à l'écran : plus aucun redessin demandé");
        }
        Some(_) => {}
    }
}

/// La dernière image de `fenetre` est en place, ou sa surface est lâchée.
pub(super) fn oublier(fenetre: HWND) {
    let ratee = RATEES
        .try_with(|ratees| ratees.borrow_mut().remove(&(fenetre as usize)))
        .ok()
        .flatten();
    if ratee.is_some() {
        // SAFETY: ne touche qu'à notre minuterie, sur une fenêtre de ce fil.
        unsafe { KillTimer(fenetre, MINUTERIE) };
    }
}

/// Vrai si une image de `fenetre` irait à l'écran.
fn se_voit(fenetre: HWND) -> bool {
    #[cfg(test)]
    return essais::montree(fenetre);
    // SAFETY: simples lectures, d'une poignée que Windows vérifie.
    #[cfg(not(test))]
    unsafe {
        IsWindowVisible(fenetre) != 0 && IsIconic(fenetre) == 0
    }
}

/// Redemande une image. La surface dit qu'aucune n'a été présentée : elle se refait en entier. Cachée ou
/// réduite, la fenêtre n'en montrerait aucune : le compte s'oublie, et Windows la fera redessiner en la
/// montrant.
unsafe extern "system" fn echue(fenetre: HWND, _msg: u32, minuterie: usize, _heure: u32) {
    if !se_voit(fenetre) {
        return oublier(fenetre);
    }
    let encore = avec_les_ratees(|ratees| {
        let demandes = ratees.get_mut(&(fenetre as usize))?;
        *demandes += 1;
        Some(*demandes < REDESSINS)
    });
    // SAFETY: la fenêtre dont Windows remet la minuterie, sur son fil.
    unsafe {
        if encore != Some(true) {
            KillTimer(fenetre, minuterie);
        }
        if encore.is_some() {
            Gdi::InvalidateRect(fenetre, ptr::null(), 0);
        }
    }
}

#[cfg(test)]
pub(super) mod essais {
    use super::*;

    /// Les redessins que Windows ferait demander à `fenetre`, jusqu'à la fin de sa minuterie.
    pub fn redessins(fenetre: HWND) -> u32 {
        let mut faits = 0;
        while faits < 1_000 && sonner(fenetre) {
            faits += 1;
        }
        faits
    }

    pub const AU_PLUS: u32 = REDESSINS;

    /// La minuterie de `fenetre` sonne une fois ; faux si elle n'existe pas.
    pub fn sonner(fenetre: HWND) -> bool {
        // SAFETY: une fenêtre de ce fil. `KillTimer` ne réussit que si la minuterie existe.
        unsafe {
            if KillTimer(fenetre, MINUTERIE) == 0 {
                return false;
            }
            SetTimer(fenetre, MINUTERIE, DELAI, Some(echue));
            echue(fenetre, 0, MINUTERIE, 0);
        }
        true
    }

    /// Vrai si la dernière image de `fenetre` est à refaire.
    pub fn est_ratee(fenetre: HWND) -> bool {
        avec_les_ratees(|ratees| ratees.contains_key(&(fenetre as usize)))
    }

    thread_local! {
        static MONTREE: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    }

    /// Les fenêtres d'essai, jamais montrées, passent pour l'être ou non.
    pub fn montrer(montree: bool) {
        MONTREE.set(montree);
    }

    pub fn montree(_fenetre: HWND) -> bool {
        MONTREE.get()
    }
}
