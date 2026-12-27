//! Un arrêt, ou une erreur, à l'appel au disque qu'on veut : les essais s'arrêtent après chacun, puis reprennent.
//!
//! Coupé, le fil remonte jusqu'à [`essayer`] ; ce que les `Drop` voudraient encore écrire ne s'écrit pas, comme dans un
//! processus tué. Une écriture coupée laisse la moitié de ses octets.

use std::cell::{Cell, RefCell};
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accident {
    Arret,
    /// L'erreur de Windows que rend cet appel ; les suivants marchent.
    Erreur(i32),
}

struct Plan {
    /// Le rang de l'appel visé, à partir de 0.
    quand: usize,
    accident: Accident,
    faits: usize,
    mort: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Fin<T> {
    Coupee,
    /// Avec le nombre d'appels : le plan n'a servi que s'il est plus petit.
    Entiere(T, usize),
}

struct Coupe;

thread_local! {
    static PLAN: RefCell<Option<Plan>> = const { RefCell::new(None) };
    static PLACE: Cell<Option<u64>> = const { Cell::new(None) };
}

/// Fait `action`, avec cet accident au `quand`-ième appel.
pub fn essayer<T>(quand: usize, accident: Accident, action: impl FnOnce() -> T) -> Fin<T> {
    PLAN.set(Some(Plan {
        quand,
        accident,
        faits: 0,
        mort: false,
    }));
    let fin = catch_unwind(AssertUnwindSafe(action));
    let plan = PLAN.take();
    match fin {
        Ok(valeur) => Fin::Entiere(valeur, plan.map_or(0, |plan| plan.faits)),
        Err(charge) if charge.is::<Coupe>() => Fin::Coupee,
        Err(charge) => resume_unwind(charge),
    }
}

/// Avant chaque appel qui change quelque chose ; `partiel` fait ce qu'un appel coupé au milieu aurait laissé.
pub fn passer(partiel: impl FnOnce()) -> io::Result<()> {
    enum Quoi {
        Rien,
        Mort,
        Accident(Accident),
    }
    let quoi = PLAN.with_borrow_mut(|plan| {
        let Some(plan) = plan else {
            return Quoi::Rien;
        };
        if plan.mort {
            return Quoi::Mort;
        }
        let vise = plan.faits == plan.quand;
        plan.faits += 1;
        if !vise {
            return Quoi::Rien;
        }
        plan.mort = plan.accident == Accident::Arret;
        Quoi::Accident(plan.accident)
    });
    match quoi {
        Quoi::Rien => Ok(()),
        Quoi::Mort => Err(io::Error::other("le processus est arrêté")),
        Quoi::Accident(Accident::Arret) => {
            partiel();
            resume_unwind(Box::new(Coupe))
        }
        Quoi::Accident(Accident::Erreur(code)) => {
            partiel();
            Err(io::Error::from_raw_os_error(code))
        }
    }
}

/// La place libre que tout disque de ce fil annoncera.
pub fn poser_la_place(libre: Option<u64>) {
    PLACE.set(libre);
}

pub(crate) fn place() -> Option<u64> {
    PLACE.get()
}
