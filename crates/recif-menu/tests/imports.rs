//! La DLL se charge sur un Windows neuf : elle ne demande aucune bibliothèque de Visual C++.

use commun::Dll;

mod commun;
#[path = "../../../app/tests/commun/imports.rs"]
mod imports;

#[test]
fn le_menu_ne_demande_aucune_bibliotheque_de_visual_cpp() {
    let dll = Dll::posee();
    imports::verifier_sans_visual_cpp(&dll.dossier.path().join("recif-menu-essai.dll"));
    dll.enlever();
}
