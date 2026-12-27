//! Les prises des outils, par les vrais rappels : F2 sur plusieurs éléments, le sous-menu des étiquettes, et la boîte
//! qu'un outil mène.

use std::rc::Rc;

use recif_ui::{Boites, GenreBoite, SousMenuUi};
use slint::Model;

use super::*;
use crate::liaison::essais::{
    dire_la_derniere_operation, ouvrir_une_boite_d_outil, relire, remplacer_la_boite,
    repondre_a_la_boite,
};
use crate::liaison::outils::essais::{faites, suivis};

/// Un vrai dossier, où deux fichiers de plus attendent.
fn dans_un_dossier() -> Essai {
    let e = Essai::neuf();
    for nom in [r"e\un.txt", r"e\deux.txt"] {
        fs::write(e.banc.chemin(nom), nom).unwrap();
    }
    e.geste(|p| p.invoke_activer_onglet(UN, 1));
    assert!(!e.sur_la_page());
    e
}

#[test]
fn f2_renomme_en_lot_plusieurs_elements() {
    let e = dans_un_dossier();
    for (rangs, attendu) in [(&[0, 1][..], &[Action::RenommerEnLot][..]), (&[0], &[])] {
        e.choisir(rangs);
        faites();
        e.touche(Key::F2);
        assert_eq!(faites(), attendu, "{rangs:?}");
        // Sur un seul, le champ du nom s'est ouvert.
        e.touche(Key::Escape);
        e.boite_d_outil().invoke_renoncer();
        e.tourner();
    }
}

impl Essai {
    fn boite_d_outil(&self) -> Boites<'_> {
        self.ui.global::<Boites>()
    }

    /// Le rang de la ligne qui ouvre ce sous-menu, dans le menu ouvert.
    fn ligne_du_sous_menu(&self, lequel: SousMenuUi) -> Option<i32> {
        let rang = (self.ui.get_menu_actions().iter()).position(|l| l.sous_menu == lequel)?;
        i32::try_from(rang).ok()
    }

    /// Le clavier du menu va à la ligne `rang`.
    fn aller_a_la_ligne(&self, rang: i32) {
        for _ in 0..self.ui.get_menu_actions().row_count() {
            if self.ui.get_menu_actions_curseur() != rang {
                self.presser(Key::DownArrow);
            }
        }
        assert_eq!(self.ui.get_menu_actions_curseur(), rang);
    }
}

/// Les deux sous-menus vivent dans le même menu : chacun s'ouvre de sa ligne, et y revient.
#[test]
fn le_sous_menu_des_etiquettes_s_ouvre_de_sa_ligne() {
    let e = Essai::neuf();
    e.clic_droit(DOSSIER);
    for lequel in [SousMenuUi::Pages, SousMenuUi::Etiquettes] {
        let rang = e.ligne_du_sous_menu(lequel).expect("sa ligne");
        e.aller_a_la_ligne(rang);
        e.presser(Key::RightArrow);
        // Échap ne ferme que lui, et le curseur est sur sa ligne.
        e.presser(Key::Escape);
        assert_eq!(e.ui.get_menu_actions_curseur(), rang, "{lequel:?}");
        assert!(e.ui.get_menu_genre() != recif_ui::GenreMenuUi::Aucun);
    }
    e.presser(Key::Escape);
    assert!(e.ui.get_menu_genre() == recif_ui::GenreMenuUi::Aucun);
}

/// Sur une page et dans « Partout », chaque élément garde la couleur qu'il a dans son dossier.
#[test]
fn une_etiquette_se_voit_partout_ou_se_montre_son_element() {
    let e = Essai::neuf();
    let etiquetees = || -> Vec<(String, i32)> {
        let lignes = crate::liaison::lignes_du_panneau_actif(e.numero).into_iter();
        let etiquetees = lignes.filter(|l| l.etiquette != 0);
        etiquetees.map(|l| (l.nom.into(), l.etiquette)).collect()
    };
    let vert = recif_core::etiquettes::Couleur::Vert.numero();
    e.choisir(&[FICHIER]);
    (e.ui.global::<recif_ui::EtiquettesDuMenu>()).invoke_choisir(vert);
    e.tourner();
    let attendue = [("note.txt".to_owned(), vert)];
    assert_eq!(etiquetees(), attendue);
    e.partout();
    assert_eq!(etiquetees(), attendue);
    e.geste(|p| p.invoke_fermer_recherche(UN));
    assert!(e.sur_la_page());
    assert_eq!(etiquetees(), attendue);
    crate::etiquettes::lacher();
}

#[test]
fn la_boite_d_un_outil_se_mene_elle_meme() {
    let e = Essai::neuf();
    e.choisir(&[DOSSIER]);
    let notes: Rc<std::cell::RefCell<Vec<String>>> = Rc::default();
    let prises = || std::mem::take(&mut *Rc::clone(&notes).borrow_mut());
    assert!(ouvrir_une_boite_d_outil(e.numero, &notes));
    assert_eq!(e.boite_d_outil().get_genre(), GenreBoite::Lot);
    assert!(!ouvrir_une_boite_d_outil(e.numero, &notes), "une à la fois");

    assert_eq!(repondre_a_la_boite(e.numero, true), (true, false));
    assert_eq!(prises(), ["réponse"]);
    assert!(e.boite_ouverte());

    // Fermée par une réponse, par « Annuler ».
    assert_eq!(repondre_a_la_boite(e.numero, false), (true, false));
    assert_eq!(prises(), ["réponse", "fermée"]);
    assert!(!e.boite_ouverte());
    assert_eq!(
        repondre_a_la_boite(e.numero, true),
        (false, false),
        "trop tard"
    );
    assert!(ouvrir_une_boite_d_outil(e.numero, &notes));
    e.boite_d_outil().invoke_renoncer();
    e.tourner();
    assert_eq!(prises(), ["fermée"]);
    assert!(!e.boite_ouverte());

    // Elle peut en ouvrir une autre, qui prend sa place.
    assert!(ouvrir_une_boite_d_outil(e.numero, &notes));
    remplacer_la_boite(e.numero);
    assert_eq!(prises(), ["fermée"]);
    assert_eq!(e.boite_d_outil().get_genre(), GenreBoite::Doublons);
    assert_eq!(repondre_a_la_boite(e.numero, false), (false, true));
    assert!(!e.boite_ouverte());
}

/// Elle suit ce qui est choisi derrière elle, et la fenêtre qui se cache la ferme.
#[test]
fn la_boite_d_un_outil_suit_sa_fenetre() {
    let e = Essai::neuf();
    let notes: Rc<std::cell::RefCell<Vec<String>>> = Rc::default();
    e.choisir(&[DOSSIER]);
    assert!(ouvrir_une_boite_d_outil(e.numero, &notes));
    e.geste(|p| p.invoke_cliquer_ligne(UN, FICHIER, false, false));
    assert!(e.boite_ouverte(), "toujours un choix");
    e.geste(|p| p.invoke_cliquer_ligne(UN, FICHIER, true, false));
    assert!(!e.boite_ouverte(), "plus rien de choisi");
    e.choisir(&[DOSSIER]);
    assert!(ouvrir_une_boite_d_outil(e.numero, &notes));
    liaison::suspendre(e.numero);
    e.tourner();
    assert!(!e.boite_ouverte());
    assert_eq!(*notes.borrow(), ["fermée"; 2]);
}

/// Les étiquettes se montrent dans les deux panneaux : la liste de l'inactif qui change seule les prévient aussi.
#[test]
fn les_outils_suivent_la_liste_du_panneau_inactif() {
    let e = Essai::neuf();
    fs::write(e.banc.chemin(r"c\neuf.txt"), "neuf").unwrap();
    suivis();
    relire(e.numero, Cote::Second);
    e.tourner();
    let etat = e.ui.global::<Panneaux>().get_etat_2();
    assert_eq!(etat.elements, "1 élément", "la liste relue");
    let suivis = suivis();
    assert!(
        !suivis.is_empty() && suivis.iter().all(|&c| c == Cote::Second),
        "{suivis:?}"
    );
}

/// Dès que Ctrl+Z défait une opération, l'avis qui offrait de la défaire s'en va, sans attendre qu'elle le soit.
#[test]
fn ctrl_z_emmene_l_avis_de_son_operation() {
    let e = dans_un_dossier();
    e.choisir(&[0]);
    e.texte("c", true, false);
    e.geste(|p| p.invoke_prendre(CoteUi::Second));
    e.texte("v", true, false);
    let annulable = || e.ui.global::<Panneaux>().get_avis_bouton() == "Annuler";
    dire_la_derniere_operation(e.numero, "1 élément compressé.");
    e.tourner();
    assert_eq!(
        (e.avis().as_str(), annulable()),
        ("1 élément compressé.", true)
    );
    e.fictif.retenir.set(true);
    e.texte("z", true, false);
    assert_eq!((e.avis().as_str(), annulable()), ("", false));
    e.fictif.retenir.set(false);
    e.fictif.finir();
    e.tourner();
}
