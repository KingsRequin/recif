//! `recif.exe` démarre sur un Windows neuf : il ne demande aucune bibliothèque de Visual C++.

use std::path::Path;

#[path = "commun/imports.rs"]
mod imports;

#[test]
fn recif_ne_demande_aucune_bibliotheque_de_visual_cpp() {
    imports::verifier_sans_visual_cpp(Path::new(env!("CARGO_BIN_EXE_recif")));
}

#[test]
fn recif_ne_charge_ses_bibliotheques_que_de_system32() {
    imports::verifier_les_dll_du_systeme(Path::new(env!("CARGO_BIN_EXE_recif")));
}
