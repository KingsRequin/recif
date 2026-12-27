//! « Ajouter à une page », dans le menu du clic droit : ses pages, leurs coches, et ce que chacune fait.

use recif_core::pages::{Couleur, Pages, Picto};
use recif_ui::{ActionUi, PagesDuMenu, PresenceUi as Presence, SousMenuUi};
use slint::Model;

use super::*;

/// La page du menu, dans l'ordre de la barre.
const PROJETS: i32 = 0;
const JEUX: i32 = 1;

impl Essai {
    /// Le vrai dossier de deux des fiches.
    fn aller_dans_a(&self) {
        self.choisir(&[FICHIER]);
        self.action(Action::OuvrirEmplacement);
        assert!(!self.sur_la_page());
    }

    /// Le clic droit sur cette ligne de la liste montrée.
    pub(super) fn clic_droit(&self, rang: i32) {
        self.geste(|p| p.invoke_menu_ligne(UN, rang, 10.0, 10.0, false));
    }

    /// Les pages du sous-menu et leurs coches.
    fn coches(&self) -> Vec<(String, Presence)> {
        let pages = self.ui.global::<PagesDuMenu>().get_pages();
        pages.iter().map(|p| (p.nom.into(), p.presence)).collect()
    }

    fn coche(&self, page: i32) -> Presence {
        self.coches()[page as usize].1
    }

    pub(super) fn cocher(&self, page: i32) {
        self.ui.global::<PagesDuMenu>().invoke_choisir(page);
        self.tourner();
    }

    fn menu_ouvert(&self) -> bool {
        self.ui.get_menu_genre() != recif_ui::GenreMenuUi::Aucun
    }
}

#[test]
fn la_ligne_n_est_que_dans_le_menu_d_un_element() {
    let e = Essai::neuf();
    let ajouter = |e: &Essai| {
        let lignes = e.ui.get_menu_actions();
        let sienne = lignes
            .iter()
            .find(|l| l.action == ActionUi::AjouterAUnePage);
        sienne.map(|l| {
            (
                l.active,
                l.sous_menu == SousMenuUi::Pages,
                l.libelle.to_string(),
            )
        })
    };
    let attendue = (true, true, "Ajouter à une page".to_owned());
    e.clic_droit(DOSSIER);
    assert_eq!(ajouter(&e), Some(attendue.clone()));
    e.partout();
    e.clic_droit(0);
    assert_eq!(ajouter(&e), Some(attendue.clone()));
    e.remettre();
    e.aller_dans_a();
    e.clic_droit(0);
    assert_eq!(ajouter(&e), Some(attendue));
    e.geste(|p| p.invoke_menu_fond(UN, 10.0, 10.0, false));
    assert_eq!(ajouter(&e), None);
}

#[test]
fn choisir_une_page_ajoute_et_ctrl_z_retire() {
    let e = Essai::neuf();
    e.choisir(&[DOSSIER, FICHIER]);
    e.clic_droit(DOSSIER);
    let attendues = [("Projets", Presence::Tous), ("Jeux", Presence::Aucun)];
    assert_eq!(e.coches(), attendues.map(|(n, p)| (n.to_owned(), p)));
    e.cocher(JEUX);
    assert!(!e.menu_ouvert());
    let deux = [FICHES[0], FICHES[2]].map(|nom| e.banc.chemin(nom));
    assert_eq!(e.jeux(), deux);
    assert_eq!(e.avis(), "2 éléments ajoutés à la page « Jeux ».");
    let dossiers = pages::avec(|p| {
        let page = p.page(&IdPage::jeux()).unwrap();
        page.elements.iter().map(|e| e.est_dossier).collect()
    });
    assert_eq!(dossiers, Ok(vec![true, false]));
    assert_eq!(e.fiches(), FICHES, "l'autre page n'a pas bougé");
    // L'avis a son « Annuler », et Ctrl+Z ferait de même.
    assert_eq!(e.ui.global::<Panneaux>().get_avis_bouton(), "Annuler");
    e.texte("z", true, false);
    assert!(e.jeux().is_empty());
    assert!(e.demandes().is_empty());
}

/// La règle d'un choix multiple : la coche est pleine si tous y sont, un trait si certains y sont. Choisir
/// complète ; seule une coche pleine retire.
#[test]
fn un_choix_en_partie_present_se_complete_puis_se_retire() {
    let e = Essai::neuf();
    e.choisir(&[AUTRE]);
    e.clic_droit(AUTRE);
    e.cocher(JEUX);
    assert_eq!(e.avis(), "1 élément ajouté à la page « Jeux ».");
    e.choisir(&[AUTRE, DOSSIER, FICHIER]);
    e.clic_droit(AUTRE);
    assert_eq!(e.coche(JEUX), Presence::Certains);
    e.cocher(JEUX);
    let ajoutes = "2 éléments ajoutés à la page « Jeux », 1 y était déjà.";
    assert_eq!(e.avis(), ajoutes);
    let tous = [FICHES[1], FICHES[0], FICHES[2]].map(|nom| e.banc.chemin(nom));
    assert_eq!(e.jeux(), tous);
    e.clic_droit(AUTRE);
    assert_eq!(e.coche(JEUX), Presence::Tous);
    e.cocher(JEUX);
    assert_eq!(e.avis(), "3 éléments retirés de la page « Jeux ».");
    assert!(e.jeux().is_empty());
    e.texte("z", true, false);
    assert_eq!(e.jeux(), tous, "à leur place");
    assert!(e.demandes().is_empty());
}

/// Depuis « Partout » : un vrai élément, relu sur le disque avant.
#[test]
fn un_resultat_s_ajoute_et_un_disparu_non() {
    let e = Essai::neuf();
    let rang = |nom: &str| {
        let chemin = e.banc.chemin(nom);
        crate::liaison::essais::rang_de(e.numero, &chemin).expect("il se montre")
    };
    e.partout();
    e.clic_droit(rang(SEUL));
    e.cocher(JEUX);
    assert_eq!(e.jeux(), [e.banc.chemin(SEUL)]);
    e.clic_droit(rang(FICHES[1]));
    fs::remove_dir(e.banc.chemin(FICHES[1])).unwrap();
    e.cocher(JEUX);
    assert_eq!(e.jeux(), [e.banc.chemin(SEUL)], "il n'est plus là");
    assert!(!e.avis().contains("ajouté"), "{}", e.avis());
}

/// Un trait annonce un ajout : qu'un des choisis disparaisse avant la relecture n'en fait pas un retrait.
#[test]
fn un_ajout_annonce_ne_devient_jamais_un_retrait() {
    let e = Essai::neuf();
    let seul = Element::nouveau(e.banc.chemin(SEUL), false);
    pages::changer(|p| p.ajouter(&IdPage::jeux(), [seul])).unwrap();
    e.partout();
    let rangs = [SEUL, FICHES[1]].map(|nom| {
        let rang = crate::liaison::essais::rang_de(e.numero, &e.banc.chemin(nom));
        rang.expect("il se montre")
    });
    e.choisir(&rangs);
    e.clic_droit(rangs[0]);
    assert_eq!(e.coche(JEUX), Presence::Certains);
    fs::remove_dir(e.banc.chemin(FICHES[1])).unwrap();
    e.cocher(JEUX);
    assert_eq!(e.jeux(), [e.banc.chemin(SEUL)]);
}

/// Le menu ouvert, les pages changent de leur côté : le choix va à la page qu'il montrait.
#[test]
fn le_choix_va_a_la_page_montree() {
    let e = Essai::neuf();
    let creer = |nom| pages::changer(|p| p.creer(nom, Picto::Livre, Couleur::Ciel)).unwrap();
    let (une, deux) = (creer("Une").unwrap(), creer("Deux").unwrap());
    e.tourner();
    e.clic_droit(DOSSIER);
    assert_eq!(e.coches().len(), 4);
    pages::changer(|p| p.supprimer(&une)).unwrap();
    e.tourner();
    assert_eq!(e.coches()[2].0, "Deux", "le menu suit");
    e.cocher(2);
    assert_eq!(e.sur(&deux), [e.banc.chemin(FICHES[0])]);
    // Un rang qui n'est pas là ne fait rien.
    e.clic_droit(DOSSIER);
    e.cocher(-1);
    e.clic_droit(DOSSIER);
    e.cocher(12);
    assert!(e.jeux().is_empty());
    // Cochée ailleurs pendant que le menu est ouvert.
    e.clic_droit(DOSSIER);
    let element = Element::nouveau(e.banc.chemin(FICHES[0]), true);
    pages::changer(|p| p.ajouter(&IdPage::jeux(), [element])).unwrap();
    e.tourner();
    assert_eq!(e.coche(JEUX), Presence::Tous);
}

/// Le choix attend que la fenêtre soit libre, et d'ici là une page part : la suivante ne le reçoit pas.
#[test]
fn un_choix_qui_attend_ne_glisse_pas_a_la_page_suivante() {
    let e = Essai::neuf();
    let creer = |nom| pages::changer(|p| p.creer(nom, Picto::Livre, Couleur::Ciel)).unwrap();
    let (une, deux) = (creer("Une").unwrap(), creer("Deux").unwrap());
    e.tourner();
    e.clic_droit(DOSSIER);
    let ui = e.ui.clone_strong();
    liaison::agir(e.numero, move |_| {
        ui.global::<PagesDuMenu>().invoke_choisir(2)
    });
    pages::changer(|p| p.supprimer(&une)).unwrap();
    e.tourner();
    assert!(e.sur(&deux).is_empty());
}

#[test]
fn les_pages_pas_encore_lues_eteignent_la_ligne() {
    let e = Essai::neuf();
    e.aller_dans_a();
    pages::tenues_par_un_autre();
    liaison::pages::pages_changees();
    e.tourner();
    e.clic_droit(0);
    let lignes = e.ui.get_menu_actions();
    let ligne = lignes
        .iter()
        .find(|l| l.sous_menu == SousMenuUi::Pages)
        .unwrap();
    assert!(!ligne.active);
    assert_eq!(ligne.pourquoi, "Le fichier des pages ne se lit pas encore");
    assert!(e.coches().is_empty());
    e.cocher(PROJETS);
    pages::lues(Pages::default());
    assert!(e.sur(&IdPage::projets()).is_empty());
}

/// Le clavier du menu : → entre dans le sous-menu, ← en sort, Échap ne ferme que lui, Entrée choisit.
#[test]
fn le_sous_menu_se_parcourt_au_clavier() {
    let e = Essai::neuf();
    let vers_la_ligne = |e: &Essai| {
        e.clic_droit(DOSSIER);
        let lignes = e.ui.get_menu_actions();
        let rang = lignes
            .iter()
            .position(|l| l.sous_menu == SousMenuUi::Pages)
            .unwrap();
        for _ in 0..lignes.row_count() {
            if e.ui.get_menu_actions_curseur() != rang as i32 {
                e.presser(Key::DownArrow);
            }
        }
        assert_eq!(e.ui.get_menu_actions_curseur(), rang as i32);
        rang as i32
    };
    let rang = vers_la_ligne(&e);
    e.presser(Key::RightArrow);
    e.presser(Key::DownArrow);
    assert_eq!(e.ui.get_menu_actions_curseur(), rang, "le menu attend");
    e.presser(Key::LeftArrow);
    e.presser(Key::DownArrow);
    assert_ne!(e.ui.get_menu_actions_curseur(), rang, "il a repris la main");
    e.presser(Key::Escape);
    assert!(!e.menu_ouvert());

    vers_la_ligne(&e);
    e.presser(Key::Return);
    e.presser(Key::Escape);
    assert!(e.menu_ouvert(), "Échap ne ferme que le sous-menu");
    // Tenue, Entrée entre dans le sous-menu et n'y choisit rien.
    e.tenir(Key::Return);
    assert!(e.menu_ouvert());
    assert_eq!(e.fiches(), FICHES);
    // La première page, puis la suivante.
    e.presser(Key::DownArrow);
    e.presser(Key::Return);
    assert!(!e.menu_ouvert());
    assert_eq!(e.jeux(), [e.banc.chemin(FICHES[0])]);
    assert_eq!(e.fiches(), FICHES);
}
