//! Les lignes des menus, telles que Slint les reçoit.

use recif_core::citation::citer;
use slint::{Model, SharedString};

use super::*;

#[test]
fn un_separateur_du_menu_n_est_que_cela() {
    let lignes = vues_des_lignes(&lignes_du_plus(&Contexte::default()));
    let separateurs: Vec<bool> = lignes.iter().map(|l| l.separateur).collect();
    let rangs = (0..lignes.len()).filter(|&rang| separateurs[rang]);
    assert_eq!(rangs.collect::<Vec<_>>(), [1, 6, 12]);
    assert_eq!(lignes[0].action, ActionUi::Annuler);
    assert_eq!(lignes[0].raccourci, "Ctrl+Z");
    assert!(!lignes[0].active);
    assert!(lignes[7].active, "Copier le chemin");
    assert_eq!(lignes[1].libelle, "");
    assert!(!lignes[1].active);
}

#[test]
fn un_nom_cite_dans_une_ligne_du_menu_s_abrege() {
    // « Annuler le renommage de « nom » » : sans délimiteurs à l'écran, et avec ses formes
    // abrégées au milieu (R167) ; un libellé sans nom cité n'en a pas.
    let nom = "Rapport annuel de la direction financière 2026 version définitive.docx";
    let c = Contexte {
        annulable: Some(format!("le renommage de {}", citer(nom))),
        ..Contexte::default()
    };
    let lignes = vues_des_lignes(&lignes_du_plus(&c));
    let annuler = &lignes[0];
    assert_eq!(
        annuler.libelle,
        format!("Annuler le renommage de « {nom} »")
    );
    let formes: Vec<SharedString> = annuler.abreges.iter().collect();
    assert!(formes.len() > 2, "{formes:?}");
    assert_eq!(
        formes.last().map(SharedString::as_str),
        Some(annuler.libelle.as_str())
    );
    assert!(formes[0].starts_with("Annuler le renommage de « ") && formes[0].contains('…'));
    assert_eq!(lignes[2].abreges.row_count(), 0, "Nouveau fichier texte");
}

#[test]
fn chaque_picto_du_menu_est_embarque() {
    // Les pictogrammes que `Actions.picto` choisit sont déclarés (`pictos_utilises`) : le
    // test de `recif-core` vérifie que leurs fichiers existent.
    let slint = include_str!("../../../ui/menu-actions.slint");
    let embarques: Vec<&str> = recif_core::famille::pictos_utilises().collect();
    let noms: Vec<&str> = slint
        .split("@image-url(\"../icones/lucide/")
        .skip(1)
        .filter_map(|reste| reste.split(".svg\"").next())
        .collect();
    assert!(noms.len() >= 17, "{noms:?}");
    for nom in noms {
        assert!(embarques.contains(&nom), "{nom} n'est pas déclaré");
    }
}
