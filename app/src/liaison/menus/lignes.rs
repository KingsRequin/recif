//! Les lignes d'un menu d'actions et les boutons de la barre du bas, telles que Slint les dessine.

use recif_core::citation::{abreges, sans_delimiteurs};
use recif_ui::LigneAction;
use slint::{ModelRc, SharedString, VecModel};

use super::sous_menus::sous_menu_de;
use crate::actions::LigneMenu;
use crate::liaison::actions::vers_ui;

/// Les lignes qui se choisissent au clavier : ni séparateur ni éteinte.
pub(super) fn actives(vues: &[LigneAction]) -> Vec<bool> {
    vues.iter().map(|v| v.active && !v.separateur).collect()
}

/// Des lignes d'actions (barre du bas ou menu), telles que Slint les dessine. Un libellé qui
/// cite un nom (« Annuler le renommage de « … » ») vient avec ses formes abrégées au milieu
/// (R167) ; les autres n'en ont pas, et restent égaux d'une fois à l'autre (`poser`).
pub(in crate::liaison) fn vues_des_lignes(lignes: &[Option<LigneMenu>]) -> Vec<LigneAction> {
    lignes
        .iter()
        .map(|ligne| match ligne {
            Some(l) => LigneAction {
                action: vers_ui(l.action),
                libelle: sans_delimiteurs(&l.libelle).into(),
                abreges: formes_abregees(&l.libelle),
                raccourci: l.raccourci.texte().into(),
                active: l.active,
                pourquoi: l.pourquoi.into(),
                danger: l.danger,
                retire: l.retire,
                oublie: l.oublie,
                masque: l.masque,
                vise_un_dossier: l.vise_un_dossier,
                sous_menu: sous_menu_de(l.action),
                separateur: false,
                defaut: false,
            },
            None => LigneAction {
                separateur: true,
                ..LigneAction::default()
            },
        })
        .collect()
}

/// Les formes de `libelle` où son nom cité raccourcit ; aucune s'il n'a pas de nom à abréger.
fn formes_abregees(libelle: &str) -> ModelRc<SharedString> {
    let formes = abreges(libelle);
    if formes.len() < 2 {
        return ModelRc::default();
    }
    ModelRc::new(VecModel::from(
        formes
            .into_iter()
            .map(SharedString::from)
            .collect::<Vec<_>>(),
    ))
}
