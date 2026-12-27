//! « Fichiers cachés » (R827) : un seul réglage pour toutes les fenêtres et tous leurs onglets, sur le
//! fil de l'interface, jusqu'à l'arrêt de Récif. Chaque demande faite à un ouvrier porte sa valeur du
//! moment.

use std::cell::Cell;

thread_local! {
    static MONTRES: Cell<bool> = const { Cell::new(false) };
}

/// Les listes, les menus du chemin et les comptes montrent les éléments cachés.
pub fn montres() -> bool {
    MONTRES.get()
}

/// Ce que lira la prochaine lecture ; ce qui est montré ne se relit pas pour autant.
pub fn montrer(voir: bool) {
    MONTRES.set(voir);
}
