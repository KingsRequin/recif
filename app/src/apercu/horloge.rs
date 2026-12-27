//! L'horloge de l'aperçu (R297) : ce qui dépend du temps (l'image d'un GIF animé) la lit, jamais
//! `Instant` directement. Dans l'appli, le temps écoulé depuis sa première lecture ; le rendu hors
//! écran pose la sienne (celle que ses gestes `attendre` avancent), les tests une horloge fixe.
//! Elle est propre au fil de l'interface, seul à la lire.

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Une horloge : le temps écoulé depuis son origine.
pub type Horloge = Rc<dyn Fn() -> Duration>;

thread_local! {
    static POSEE: RefCell<Option<Horloge>> = const { RefCell::new(None) };
    static DUREE_DES_DESSINS: Cell<Option<u32>> = const { Cell::new(None) };
    static ORIGINE: OnceCell<Instant> = const { OnceCell::new() };
}

/// Pose l'horloge que lit l'aperçu sur ce fil, à la place de celle de l'appli.
pub fn poser(horloge: Horloge) {
    POSEE.with(|posee| *posee.borrow_mut() = Some(horloge));
}

/// L'heure de l'horloge de l'aperçu.
pub fn maintenant() -> Duration {
    let posee = POSEE.with(|posee| posee.borrow().clone());
    match posee {
        Some(horloge) => horloge(),
        None => ORIGINE.with(|origine| origine.get_or_init(Instant::now).elapsed()),
    }
}

/// Pose le temps que prend chaque dessin d'un modèle 3D, en millisecondes, à la place du temps
/// mesuré : le rendu hors écran donne la même image sur un poste lent et sur un rapide.
pub fn poser_la_duree_des_dessins(ms: u32) {
    DUREE_DES_DESSINS.with(|posee| posee.set(Some(ms)));
}

/// Le temps d'un dessin qui en a pris `mesuree`, en millisecondes : celui qui est posé, sinon le
/// mesuré.
pub fn duree_d_un_dessin(mesuree: u32) -> u32 {
    DUREE_DES_DESSINS.with(Cell::get).unwrap_or(mesuree)
}
