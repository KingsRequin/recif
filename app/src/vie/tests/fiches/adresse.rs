//! Une page sans la barre latérale : son nom tapé dans l'adresse, et le menu de son fond.

use recif_core::pages::{Couleur, Picto};
use recif_ui::{ActionUi, GenreBoite, GenreMenuUi, SectionPages};
use slint::Model;

use super::*;
use crate::liaison::essais::dossier_montre;

impl Essai {
    fn taper_l_adresse(&self, texte: &str) {
        self.geste(|p| p.invoke_saisir(UN));
        self.geste(|p| p.invoke_valider_saisie(UN, texte.into()));
    }

    fn page_ouverte(&self) -> i32 {
        self.ui.global::<SectionPages>().get_ouverte()
    }

    /// Les deux dernières lignes du menu du fond : leur action, leur libellé, et pourquoi elles sont éteintes.
    fn fin_du_fond(&self) -> Vec<(ActionUi, String, Option<String>)> {
        self.geste(|p| p.invoke_menu_fond(UN, 10.0, 10.0, false));
        let lignes: Vec<_> = self.ui.get_menu_actions().iter().collect();
        let fin = lignes[lignes.len() - 2..].iter();
        fin.map(|l| {
            let pourquoi = (!l.active).then(|| l.pourquoi.to_string());
            (l.action, l.libelle.to_string(), pourquoi)
        })
        .collect()
    }
}

#[test]
fn le_nom_d_une_page_tape_dans_l_adresse_l_ouvre() {
    let e = Essai::neuf();
    e.creee("Été 2027");
    for (texte, rang) in [("jeux", 1), ("  PROJETS ", 0), ("ete 2027", 2)] {
        e.taper_l_adresse(texte);
        assert_eq!(e.page_ouverte(), rang, "{texte}");
        assert!(e.sur_la_page());
    }
    // Un chemin reste un chemin, même si une page en porte le nom.
    let dossier = e.banc.chemin("e");
    let nom = dossier.to_str().unwrap();
    pages::changer(|p| p.creer(nom, Picto::Livre, Couleur::Anis)).unwrap();
    e.taper_l_adresse(nom);
    let montre = dossier_montre(e.numero).unwrap();
    assert_eq!(montre.file_name(), Some("e".as_ref()));
    // Aucune page de ce nom : comme avant, un dossier que l'on ne trouve pas.
    e.taper_l_adresse("Proje");
    assert_eq!(e.page_ouverte(), -1);
}

/// Projets et Jeux s'ouvrent aussi tant que le fichier des pages ne se lit pas, comme dans la barre latérale.
#[test]
fn les_deux_pages_de_toujours_s_ouvrent_sans_leur_fichier() {
    let e = Essai::neuf();
    pages::tenues_par_un_autre();
    e.taper_l_adresse("Jeux");
    assert_eq!(e.page_ouverte(), 1);
    pages::lues(Pages::default());
}

#[test]
fn le_menu_du_fond_modifie_et_supprime_la_page() {
    let e = Essai::neuf();
    e.creee("À trier");
    let fond = |refus: Option<&str>| {
        [
            (ActionUi::ModifierLaPage, "Modifier la page…", None),
            (ActionUi::SupprimerLaPage, "Supprimer la page", refus),
        ]
        .map(|(action, libelle, pourquoi)| {
            (action, libelle.to_owned(), pourquoi.map(str::to_owned))
        })
    };
    // Celles d'origine ne se suppriment pas, même choisies.
    for page in ["Projets", "Jeux"] {
        e.taper_l_adresse(page);
        let toujours = "Projets et Jeux restent toujours";
        assert_eq!(e.fin_du_fond(), fond(Some(toujours)), "{page}");
        e.ui.invoke_choisir_action(ActionUi::SupprimerLaPage);
        e.tourner();
        assert_eq!(e.ui.global::<Boites>().get_genre(), GenreBoite::Aucune);
    }
    e.taper_l_adresse("a trier");
    assert_eq!(e.fin_du_fond(), fond(None));
    e.ui.invoke_choisir_action(ActionUi::ModifierLaPage);
    e.tourner();
    assert_eq!(e.ui.global::<Boites>().get_genre(), GenreBoite::Page);
    e.renoncer();
    e.fin_du_fond();
    e.ui.invoke_choisir_action(ActionUi::SupprimerLaPage);
    e.tourner();
    let titre = e.ui.global::<Boites>().get_titre();
    assert_eq!(titre, "Supprimer la page « À trier » ?");
    e.renoncer();
    // Partie d'ailleurs pendant qu'il est ouvert, le menu se ferme.
    e.fin_du_fond();
    pages::changer(|p| {
        let id = p.toutes().last().unwrap().id.clone();
        p.supprimer(&id)
    })
    .unwrap();
    e.tourner();
    assert_eq!(e.ui.get_menu_genre(), GenreMenuUi::Aucun);
}

/// Le fond d'un dossier, et celui de « Partout » depuis une page, n'ont rien d'une page.
#[test]
fn ailleurs_le_menu_du_fond_ne_change_pas() {
    let e = Essai::neuf();
    let sans = |e: &Essai| {
        let lignes = e.fin_du_fond();
        lignes.iter().all(|l| l.0 != ActionUi::ModifierLaPage)
    };
    e.partout();
    assert!(sans(&e));
    e.presser(Key::Escape);
    e.taper_l_adresse(e.banc.chemin("e").to_str().unwrap());
    assert!(sans(&e));
}
