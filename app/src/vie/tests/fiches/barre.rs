//! La section « Pages » de la barre latérale, par les vrais rappels : ce qu'elle montre, ce qu'un clic ouvre, et
//! la page de l'actif.

use recif_core::pages::{Couleur, Pages, Picto};
use recif_core::reglages::{Changement, Favori, GesteDeFavori};
use recif_ui::SectionPages;
use slint::Model;

use super::*;
use crate::reglages;

const PROJETS: i32 = 0;
const JEUX: i32 = 1;

/// Le nom, le nombre et la couleur de chaque page que montre la barre de `ui`.
fn montrees(ui: &FenetrePrincipale) -> Vec<(String, String, String)> {
    let pages = ui.global::<SectionPages>().get_pages();
    pages
        .iter()
        .map(|p| (p.nom.into(), p.nombre.into(), p.signe.couleur.into()))
        .collect()
}

fn attendues(vues: &[(&str, &str, &str)]) -> Vec<(String, String, String)> {
    vues.iter()
        .map(|&(nom, nombre, couleur)| (nom.into(), nombre.into(), couleur.into()))
        .collect()
}

impl Essai {
    /// Un favori porte le nom de la page Projets, à la casse près.
    fn avec_un_favori_projets() -> Self {
        let e = Self::neuf();
        let favori = Favori {
            nom: "PROJETS".into(),
            chemin: r"D:\Atelier".into(),
            picto: "folder".into(),
        };
        reglages::changer(Changement::Favoris(GesteDeFavori::Ajouter(favori)));
        e.tourner();
        e
    }

    fn ouvrir_la_page(&self, rang: i32, nouvel: bool) {
        (self.ui.global::<SectionPages>()).invoke_ouvrir(rang, nouvel);
        self.tourner();
    }

    fn ouverte(&self) -> i32 {
        self.ui.global::<SectionPages>().get_ouverte()
    }

    /// La page de chaque onglet du premier panneau, vide pour un dossier.
    pub(super) fn onglets(&self) -> Vec<String> {
        let onglets = self.ui.global::<Panneaux>().get_onglets_1().onglets;
        onglets.iter().map(|o| o.signe.picto.into()).collect()
    }

    fn couleur_du_favori(&self, nom: &str) -> String {
        let favoris = self.ui.get_favoris();
        let favori = favoris.iter().find(|f| f.nom == nom).unwrap();
        favori.couleur_de_page.into()
    }
}

#[test]
fn la_barre_compte_les_elements_de_chaque_page() {
    let e = Essai::neuf();
    // Ceux qu'il y a de jeux sur ce PC, personne ne l'a encore cherché.
    let vues = |nombre| attendues(&[("Projets", nombre, "mixage"), ("Jeux", "", "jeux")]);
    assert_eq!(montrees(&e.ui), vues("4"));
    let infobulle = |rang| {
        let pages = e.ui.global::<SectionPages>().get_pages();
        pages.row_data(rang).unwrap().infobulle
    };
    assert_eq!(infobulle(0), "Projets : 4 éléments");
    assert_eq!(infobulle(1), "Jeux");

    // Une seconde fenêtre, sur un dossier : le nombre suit dans les deux.
    e.banc.ouvrir(Some("e"));
    e.banc.naitre();
    assert_eq!(e.banc.montrees().len(), 2);
    e.tourner();
    let autre = e.banc.derniere_fenetre();
    assert_eq!(montrees(&autre), vues("4"));
    pages::changer(|p| p.retirer(&IdPage::projets(), &[e.banc.chemin(FICHES[3])])).unwrap();
    e.tourner();
    assert_eq!(montrees(&e.ui), vues("3"));
    assert_eq!(montrees(&autre), vues("3"));
}

/// Le nombre de Jeux est celui des fiches qu'elle montre, dans chaque fenêtre.
#[test]
fn la_barre_compte_les_jeux_montres() {
    let e = Essai::neuf();
    e.banc.ouvrir(Some("e"));
    e.banc.naitre();
    assert_eq!(e.banc.montrees().len(), 2);
    e.tourner();
    let autre = e.banc.derniere_fenetre();
    let nombre = |ui: &FenetrePrincipale| montrees(ui)[JEUX as usize].1.clone();
    e.installer(&["1", "2", "3"]);
    e.ouvrir_la_page(JEUX, false);
    assert_eq!([nombre(&e.ui), nombre(&autre)], ["3", "3"]);
    let masque = [e.dossier_du_jeu("2")];
    pages::changer(|p| crate::jeux::avec(|releve| p.ecarter_des_jeux(releve, &masque))).unwrap();
    e.tourner();
    assert_eq!([nombre(&e.ui), nombre(&autre)], ["2", "2"]);
    let pages = e.ui.global::<SectionPages>().get_pages();
    let infobulle = pages.row_data(JEUX as usize).unwrap().infobulle;
    assert_eq!(infobulle, "Jeux : 2 jeux");
}

#[test]
fn un_clic_ouvre_la_page_et_la_barre_dit_laquelle() {
    let e = Essai::neuf();
    assert_eq!(e.ouverte(), PROJETS);
    e.ouvrir_la_page(JEUX, false);
    assert_eq!((e.ouverte(), e.onglets()[0].as_str()), (JEUX, "gamepad-2"));
    // Dans un nouvel onglet, montré ; celui d'où l'on vient reste où il était.
    let avant = e.onglets().len();
    e.ouvrir_la_page(PROJETS, true);
    assert_eq!(e.ouverte(), PROJETS);
    assert_eq!(e.onglets().len(), avant + 1);
    assert_eq!(e.onglets()[0], "gamepad-2");
    // Une page partie entre-temps, ou un rang inconnu, n'ouvre rien.
    let onglets = e.onglets();
    e.ouvrir_la_page(7, true);
    assert_eq!(e.onglets(), onglets);
    // C'est la page de l'actif : en face, un dossier.
    e.geste(|p| p.invoke_prendre(CoteUi::Second));
    assert_eq!(e.ouverte(), -1);
    e.geste(|p| p.invoke_prendre(UN));
    assert_eq!(e.ouverte(), PROJETS);
}

/// Les pages changent de rang : la barre ouvre et marque la bonne.
#[test]
fn la_page_ouverte_suit_la_sienne() {
    let e = Essai::neuf();
    let creee = pages::changer(|p| p.creer("Bricolage", Picto::Projets, Couleur::Ciel)).unwrap();
    let creee = creee.unwrap();
    e.tourner();
    let derniere = montrees(&e.ui).len() as i32 - 1;
    e.ouvrir_la_page(derniere, false);
    assert_eq!(e.ouverte(), derniere);
    // La page montrée supprimée : plus aucune n'est ouverte.
    pages::changer(|p| p.supprimer(&creee)).unwrap();
    e.tourner();
    assert_eq!(montrees(&e.ui).len() as i32, derniere);
    assert_eq!(e.ouverte(), -1);
}

/// Le fichier des pages ne se laisse pas lire : les deux de toujours, grises, sans nombre.
#[test]
fn sans_le_fichier_la_barre_garde_ses_deux_pages() {
    let e = Essai::avec_un_favori_projets();
    pages::tenues_par_un_autre();
    liaison::pages::pages_changees();
    e.tourner();
    let grises = attendues(&[("Projets", "", "systeme"), ("Jeux", "", "systeme")]);
    assert_eq!(montrees(&e.ui), grises);
    assert_eq!(e.couleur_du_favori("PROJETS"), "");
    pages::lues(Pages::default());
    liaison::pages::pages_changees();
    e.tourner();
    let lues = attendues(&[("Projets", "0", "mixage"), ("Jeux", "", "jeux")]);
    assert_eq!(montrees(&e.ui), lues);
}

#[test]
fn un_favori_suit_la_couleur_de_sa_page() {
    let e = Essai::avec_un_favori_projets();
    assert_eq!(e.couleur_du_favori("PROJETS"), "mixage");
    assert_eq!(e.couleur_du_favori("Images"), "");
    let id = IdPage::projets();
    pages::changer(|p| p.modifier(&id, "Projets", Picto::Projets, Couleur::Ciel)).unwrap();
    e.tourner();
    assert_eq!(e.couleur_du_favori("PROJETS"), "ciel");
    pages::changer(|p| p.modifier(&id, "Chantiers", Picto::Projets, Couleur::Ciel)).unwrap();
    e.tourner();
    assert_eq!(e.couleur_du_favori("PROJETS"), "");
}
