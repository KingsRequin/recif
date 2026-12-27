//! Le jour dont se voient les groupes par date (R825) : celui du PC, ou celui que fixe un essai ou le
//! rendu hors écran, dont les images ne changent pas d'un jour à l'autre.

use std::cell::Cell;

use recif_core::groupes::Jour;
use recif_sys::temps;

thread_local! {
    static FIXE: Cell<Option<Jour>> = const { Cell::new(None) };
}

pub fn aujourd_hui() -> Jour {
    FIXE.get().unwrap_or_else(temps::aujourd_hui)
}

/// L'heure du PC (« 14:32 ») ; toujours celle-là quand le jour est fixé.
pub fn heure() -> String {
    let (heure, minute) = match FIXE.get() {
        Some(_) => (14, 32),
        None => {
            let locale = temps::heure_locale();
            (locale.heure, locale.minute)
        }
    };
    format!("{heure:02}:{minute:02}")
}

/// Sur ce fil, aujourd'hui sera ce jour-là.
pub fn fixer(jour: Jour) {
    FIXE.set(Some(jour));
}
