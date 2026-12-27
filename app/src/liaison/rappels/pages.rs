//! Les rappels des pages et des favoris : leurs sections dans la barre latérale et celle des lieux, « Ajouter à une
//! page », et les boîtes où une page et un favori se nomment.

use recif_ui::{
    EditionDePage, FenetrePrincipale, NomDuFavori, PagesDuMenu, SectionFavoris, SectionLieux,
    SectionPages,
};
use slint::ComponentHandle;

use super::{lire, rang};
use crate::barre_laterale::lieux;
use crate::liaison::boites::page::remplir_les_grilles;
use crate::liaison::depot::Zone;
use crate::liaison::{Liaison, agir};

pub(super) fn brancher(ui: &FenetrePrincipale, numero: u64) {
    // La page que montre ce rang maintenant : elles peuvent en changer avant que la fenêtre soit libre. La barre
    // latérale et le sous-menu suivent les pages ensemble : c'est le même rang.
    let page = move |i| lire(numero, |l: &Liaison| l.barre.pages().id(rang(i)?).cloned()).flatten();
    let section = ui.global::<SectionPages>();
    section.on_ouvrir(move |i, nouvel| {
        if let Some(id) = page(i) {
            agir(numero, move |l| l.ouvrir_la_page(id, nouvel));
        }
    });
    section.on_zone_depot(move |i, r| {
        if let Some(i) = rang(i) {
            agir(numero, move |l| l.poser_zone_de_depot(Zone::Page(i), r));
        }
    });
    section.on_menu(move |i, x, y| {
        if let Some(id) = page(i) {
            agir(numero, move |l| l.menu_de_la_page(id, x, y));
        }
    });
    section.on_nouvelle(move || agir(numero, |l| l.creer_une_page(Vec::new())));

    lieux::montrer(ui);
    let section = ui.global::<SectionLieux>();
    section.on_ouvrir(move |i, nouvel| {
        if let Some(id) = rang(i).and_then(lieux::id) {
            agir(numero, move |l| l.ouvrir_la_page(id, nouvel));
        }
    });
    section.on_zone_depot(move |i, r| {
        if let Some(i) = rang(i) {
            agir(numero, move |l| l.poser_zone_de_depot(Zone::Lieu(i), r));
        }
    });

    let menu = ui.global::<PagesDuMenu>();
    menu.on_choisir(move |i| {
        // Sans page à ce rang, le menu se ferme quand même.
        let page = page(i);
        agir(numero, move |l| l.choisir_une_page(page));
    });
    menu.on_nouvelle(move || agir(numero, Liaison::creer_une_page_avec_les_choisis));

    ui.global::<SectionFavoris>().on_menu(move |i, x, y| {
        if let Some(i) = rang(i) {
            agir(numero, move |l| l.menu_du_favori(i, x, y));
        }
    });
    let nom = ui.global::<NomDuFavori>();
    nom.on_valider(move || agir(numero, Liaison::valider_le_nom_du_favori));

    remplir_les_grilles(ui);
    let edition = ui.global::<EditionDePage>();
    edition.on_valider(move || agir(numero, Liaison::valider_la_page));
}
