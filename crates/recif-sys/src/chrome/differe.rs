//! Les travaux faits hors de tout rappel de winit ([`BarreDeTitre::faire_hors_des_rappels`]) :
//! un message posté à la fenêtre les porte. La boucle de winit le distribue à la procédure de la
//! fenêtre (`DispatchMessageW` de `dispatch_peeked_messages`), en dehors de tout appel de son
//! gestionnaire d'événements : un appel modal de Windows fait là (le glisser de `SHDoDragDrop`,
//! tâche 13) laisse winit dessiner et rendre les événements de l'appli que sa boucle distribue
//! (R222).

use std::cell::RefCell;
use std::ffi::c_void;
use std::rc::{Rc, Weak};
use std::sync::OnceLock;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, RegisterWindowMessageW};
use windows::core::w;

use super::{BarreDeTitre, en_boucle_modale};
use crate::incidents::{appeler, signaler};

/// Un travail à faire hors des rappels de winit. Il reçoit vrai s'il est fait hors de tout rappel,
/// faux s'il se fait sans la fenêtre (voir [`BarreDeTitre::faire_hors_des_rappels`]).
pub type Travail = Box<dyn FnOnce(bool)>;

thread_local! {
    /// Les barres des fenêtres de ce fil dont le message des travaux est arrivé pendant une
    /// boucle modale du shell : il leur est reposté à la fin de la dernière.
    static TRAVAUX_RETENUS: RefCell<Vec<Weak<BarreDeTitre>>> = const { RefCell::new(Vec::new()) };
}

/// Le message posté à une fenêtre pour faire ses travaux ; 0 si Windows le refuse (les travaux
/// se font alors sans la fenêtre).
pub(super) fn message_travaux() -> u32 {
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    // SAFETY: nom constant terminé par 0.
    *MESSAGE.get_or_init(|| unsafe { RegisterWindowMessageW(w!("Recif.HorsDesRappels")) })
}

impl BarreDeTitre {
    /// Fait `travail` hors de tout rappel de winit, sur le fil de la fenêtre : un message posté à
    /// la fenêtre le porte, et la boucle de winit le distribue à sa procédure hors de son
    /// gestionnaire d'événements. Rien de l'appli n'y est donc emprunté par un rappel de Slint.
    ///
    /// Chaque travail se fait une fois, dans l'ordre où il est posé : avec vrai à la réception
    /// du message ; avec faux, sans la fenêtre, si elle n'est pas née ou que Windows refuse le
    /// message (aussitôt, avec ceux qui l'attendaient), ou si elle est détruite avant (à sa
    /// destruction). Le message arrivé pendant une boucle modale du shell
    /// ([`super::BoucleModale`] : le menu de Windows, qui tourne dans un rappel de winit) attend
    /// la fin de la dernière. Comme les autres rappels, le travail n'écrit rien dans Slint
    /// directement (passer par `upgrade_in_event_loop`) ; une panique y est arrêtée et signalée.
    pub fn faire_hors_des_rappels(&self, travail: Travail) {
        let Some(h) = self.hwnd() else {
            travail(false);
            return;
        };
        self.travaux.borrow_mut().push_back(travail);
        if !poster(h) {
            faire_sans_la_fenetre(self);
        }
    }
}

/// Les travaux en attente de `barre` se font sans sa fenêtre (avec faux), dans l'ordre : son
/// message n'arrivera pas.
fn faire_sans_la_fenetre(barre: &BarreDeTitre) {
    loop {
        let travail = barre.travaux.borrow_mut().pop_front();
        let Some(travail) = travail else {
            break;
        };
        appeler("Un travail hors des rappels", || travail(false));
    }
}

/// Poste le message des travaux à la fenêtre `hwnd` ; faux si Windows le refuse (signalé).
fn poster(hwnd: isize) -> bool {
    let message = message_travaux();
    // SAFETY: simple message posté à une fenêtre de ce fil, sans paramètre.
    let poste = message != 0
        && unsafe {
            PostMessageW(
                Some(HWND(hwnd as *mut c_void)),
                message,
                WPARAM(0),
                LPARAM(0),
            )
        }
        .is_ok();
    if !poste {
        signaler("Message des travaux hors des rappels refusé : ils se font sans la fenêtre");
    }
    poste
}

/// Le message des travaux, reçu par la procédure de la fenêtre de `barre` : ses travaux se font,
/// hors de tout rappel de winit. Pendant une boucle modale du shell, ils attendent sa fin.
///
/// Un travail peut détruire la fenêtre (la boucle du glisser distribue sa destruction) : la
/// procédure tient `barre` jusqu'à son retour, et rien n'est plus transmis à la fenêtre.
pub(super) fn recu(barre: &Rc<BarreDeTitre>) {
    if en_boucle_modale() {
        TRAVAUX_RETENUS.with(|retenus| {
            let mut retenus = retenus.borrow_mut();
            if !retenus
                .iter()
                .any(|retenue| retenue.as_ptr() == Rc::as_ptr(barre))
            {
                retenus.push(Rc::downgrade(barre));
            }
        });
        return;
    }
    // Un travail peut en poser un autre, ou détruire la fenêtre : la file n'est pas tenue
    // pendant qu'il se fait.
    loop {
        let travail = barre.travaux.borrow_mut().pop_front();
        let Some(travail) = travail else {
            break;
        };
        appeler("Un travail hors des rappels", || travail(true));
    }
}

/// À la fin de la dernière boucle modale du shell : le message des travaux est reposté aux
/// fenêtres qui l'ont reçu pendant les boucles. Refusé par Windows, leurs travaux se font sans
/// elles.
pub(super) fn reposter_les_retenus() {
    for retenue in TRAVAUX_RETENUS.with(|retenus| std::mem::take(&mut *retenus.borrow_mut())) {
        let Some(barre) = retenue.upgrade() else {
            continue;
        };
        if !barre.hwnd().is_some_and(poster) {
            faire_sans_la_fenetre(&barre);
        }
    }
}

/// Le nombre de barres dont le message des travaux attend la fin des boucles modales.
#[cfg(test)]
pub(super) fn retenues() -> usize {
    TRAVAUX_RETENUS.with(|retenus| retenus.borrow().len())
}

/// `WM_NCDESTROY` : les travaux en attente se font sans la fenêtre, et elle sort des retenues.
pub(super) fn abandonner(barre: &BarreDeTitre) {
    TRAVAUX_RETENUS.with(|retenus| {
        retenus
            .borrow_mut()
            .retain(|retenue| !std::ptr::eq(retenue.as_ptr(), barre));
    });
    faire_sans_la_fenetre(barre);
}
