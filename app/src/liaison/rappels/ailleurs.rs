//! Les rappels des lieux distants : la section « Ailleurs », et ce qu'un onglet distant propose à la place de sa liste.

use recif_ui::{FenetrePrincipale, Panneaux, SectionAilleurs};
use slint::ComponentHandle;

use super::{agir_dans, rang};
use crate::liaison::agir;

pub(super) fn brancher(ui: &FenetrePrincipale, numero: u64) {
    crate::liaison::boites::telephone::brancher(ui, numero);
    ui.global::<SectionAilleurs>().on_ouvrir(move |i, nouvel| {
        if let Some(i) = rang(i) {
            agir(numero, move |l| l.ouvrir_l_hote(i, nouvel));
        }
    });
    ui.global::<SectionAilleurs>().on_menu(move |i, x, y| {
        if let Some(i) = rang(i) {
            agir(numero, move |l| l.menu_de_l_hote(i, x, y));
        }
    });
    let panneaux = ui.global::<Panneaux>();
    panneaux.on_agir_ailleurs(move |cote, bouton| {
        agir_dans(numero, cote, move |l| l.agir_ailleurs(&bouton));
    });
    panneaux.on_choisir_telephone(move |cote, i| {
        if let Some(i) = rang(i) {
            agir_dans(numero, cote, move |l| l.choisir_le_telephone(i));
        }
    });
}
