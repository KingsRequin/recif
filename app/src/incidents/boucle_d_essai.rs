//! La boucle d'un essai : Slint n'en a qu'une par processus, et les essais ont chacun leur fil.

use std::cell::RefCell;
use std::sync::mpsc::{self, Receiver, Sender};

pub type Travail = Box<dyn FnOnce() + Send>;

thread_local! {
    static DU_FIL: RefCell<Option<Sender<Travail>>> = const { RefCell::new(None) };
}

/// Ce que ce fil, et les ouvriers qu'il lance, remettent à la boucle va désormais au `Receiver` rendu.
pub fn tenir() -> Receiver<Travail> {
    let (envoi, reception) = mpsc::channel();
    DU_FIL.set(Some(envoi));
    reception
}

pub fn du_fil() -> Option<Sender<Travail>> {
    // Une fenêtre se détruit parfois avec le fil, après ses variables.
    DU_FIL.try_with(|b| b.borrow().clone()).ok().flatten()
}

/// `travail`, à faire sur un fil neuf qui a la même boucle que celui-ci.
pub fn transmise(travail: impl FnOnce() + Send) -> impl FnOnce() + Send {
    let boucle = du_fil();
    move || {
        adopter(boucle);
        travail();
    }
}

/// Ce fil, né sans [`transmise`], remet désormais à `boucle`.
pub fn adopter(boucle: Option<Sender<Travail>>) {
    DU_FIL.set(boucle);
}
