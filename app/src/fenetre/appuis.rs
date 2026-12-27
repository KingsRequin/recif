//! Les appuis de la souris, numérotés : un geste qui attend le disque sait si le bouton d'où il est parti est
//! toujours tenu, ou s'il a été relâché puis pressé de nouveau, ailleurs. Ceux de toutes les fenêtres se
//! suivent : il n'y a qu'une souris.

use std::cell::Cell;

thread_local! {
    static NUMERO: Cell<u64> = const { Cell::new(0) };
}

/// Un bouton vient d'être pressé ou relâché.
pub fn noter() {
    NUMERO.set(NUMERO.get().wrapping_add(1));
}

/// Le même tant qu'aucun bouton n'est pressé ni relâché.
pub fn numero() -> u64 {
    NUMERO.get()
}
