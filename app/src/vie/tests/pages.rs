//! Les pages suivent ce que Récif déplace, jusqu'à son arrêt.

use std::time::Duration;

use recif_core::pages::{Element, IdPage, lire};

use super::session::Banc;
use super::*;
use crate::actions::chantier::Suite;
use crate::pages;

/// Une instance dont la page Projets a ces dossiers, écrits dans `pages.json`.
struct AvecPages(Banc);

impl Drop for AvecPages {
    fn drop(&mut self) {
        pages::lacher();
    }
}

impl AvecPages {
    fn sur(noms: &[&str]) -> Self {
        let b = Self(Banc::vide());
        pages::charger(Some(b.0.chemin("pages.json")), true);
        let elements = noms.iter().map(|n| Element::nouveau(b.0.chemin(n), true));
        pages::changer(|p| p.ajouter(&IdPage::projets(), elements)).unwrap();
        assert_eq!(b.ecrits(), noms);
        b
    }

    /// Les dossiers de Projets dans le fichier, une fois l'écrivain passé.
    fn ecrits(&self) -> Vec<String> {
        assert!(pages::vider(Duration::from_secs(60)));
        self.dans_le_fichier()
    }

    fn dans_le_fichier(&self) -> Vec<String> {
        let lues = lire(&self.0.chemin("pages.json")).pages;
        let page = lues.page(&IdPage::projets()).unwrap();
        let racine = self.0.chemin("");
        let relatif = |e: &Element| {
            e.chemin
                .strip_prefix(&racine)
                .unwrap()
                .display()
                .to_string()
        };
        page.elements.iter().map(relatif).collect()
    }
}

#[test]
fn un_parent_renomme_puis_ctrl_z_emmene_et_ramene_ses_elements() {
    let b = AvecPages::sur(&[r"a\projet", "b"]);
    b.0.deplacer(&[("a", "z")]);
    assert_eq!(b.ecrits(), [r"z\projet", "b"]);
    b.0.deplacer(&[("z", "a")]);
    assert_eq!(b.ecrits(), [r"a\projet", "b"]);
}

#[test]
fn un_dossier_mis_a_la_corbeille_garde_son_element() {
    let b = AvecPages::sur(&[r"a\projet", "b"]);
    let chemins = vec![b.0.chemin("a"), b.0.chemin("b")];
    liaison::actions::appliquer(vec![Suite::Disparus { chemins }]);
    assert_eq!(b.ecrits(), [r"a\projet", "b"]);
}

/// Un gros lot vient de finir, ses déplacements attendent leur tour, et Récif s'arrête : le fichier est à
/// jour dès que l'arrêt rend la main.
fn un_gros_lot_puis(arreter: fn(&Banc)) {
    let b = AvecPages::sur(&[r"a\projet"]);
    let noms: Vec<_> = (0..1_500)
        .map(|i| (format!("ici{i}"), format!("la{i}")))
        .collect();
    let mut lot = vec![("a", "z")];
    lot.extend(noms.iter().map(|(a, n)| (a.as_str(), n.as_str())));
    b.0.deplacer(&lot);
    assert_eq!(b.ecrits(), [r"a\projet"], "le tour n'est pas venu");
    arreter(&b.0);
    assert_eq!(b.dans_le_fichier(), [r"z\projet"]);
}

#[test]
fn la_fin_de_session_ecrit_les_pages_avant_de_rendre_la_main() {
    un_gros_lot_puis(|_| fin_de_session());
}

/// Windows ferme la session pendant que la vie est prise (une boîte de Windows ouverte par elle).
#[test]
fn la_fin_de_session_attend_les_pages_meme_la_vie_prise() {
    un_gros_lot_puis(|_| {
        VIE.with(|vie| {
            let _prise = vie.borrow_mut();
            fin_de_session();
        })
    });
}

#[test]
fn quitter_ecrit_les_pages() {
    un_gros_lot_puis(|b| {
        b.vie(Vie::quitter);
        slint::platform::update_timers_and_animations();
        pages::lacher();
    });
}
