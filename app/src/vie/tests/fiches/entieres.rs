//! Créer, modifier et supprimer une page entière : le petit panneau, la confirmation et le menu d'une page de la
//! barre latérale.

use recif_core::pages::{Couleur, Pages, Picto};
use recif_ui::{ActionUi, EditionDePage, GenreBoite, PagesDuMenu, SectionPages};
use slint::Model;

use super::*;

mod clavier;

const PROJETS: i32 = 0;
const JEUX: i32 = 1;

impl Essai {
    fn edition(&self) -> EditionDePage<'_> {
        self.ui.global::<EditionDePage>()
    }

    fn boite(&self) -> GenreBoite {
        self.ui.global::<Boites>().get_genre()
    }

    /// « Nouvelle page », dans la barre latérale.
    pub(super) fn nouvelle(&self) {
        self.ui.global::<SectionPages>().invoke_nouvelle();
        self.tourner();
    }

    /// « Nouvelle page… », au bout du sous-menu.
    pub(super) fn nouvelle_du_menu(&self) {
        self.ui.global::<PagesDuMenu>().invoke_nouvelle();
        self.tourner();
    }

    pub(super) fn remplir(&self, nom: &str, picto: Picto, couleur: Couleur) {
        let rang = |r: Option<usize>| r.unwrap() as i32;
        let edition = self.edition();
        edition.set_nom(nom.into());
        edition.set_picto(rang(Picto::TOUS.iter().position(|p| *p == picto)));
        edition.set_couleur(rang(Couleur::TOUS.iter().position(|c| *c == couleur)));
    }

    pub(super) fn valider(&self) {
        self.edition().invoke_valider();
        self.tourner();
    }

    pub(super) fn renoncer(&self) {
        self.ui.global::<Boites>().invoke_renoncer();
        self.tourner();
    }

    /// Chaque page, dans l'ordre : son nom, son pictogramme, sa couleur et ce qu'elle réunit.
    pub(super) fn toutes(&self) -> Vec<(String, Picto, Couleur, usize)> {
        let vue = |p: &Page| (p.nom.clone(), p.picto, p.couleur, p.elements.len());
        pages::avec(|p| p.toutes().iter().map(vue).collect()).unwrap()
    }

    fn noms_des_pages(&self) -> Vec<String> {
        self.toutes().into_iter().map(|(nom, ..)| nom).collect()
    }

    pub(super) fn creee(&self, nom: &str) -> IdPage {
        let creee = pages::changer(|p| p.creer(nom, Picto::Livre, Couleur::Anis));
        self.tourner();
        creee.unwrap().unwrap()
    }

    /// Le clic droit sur la page de ce rang, puis ce choix.
    fn menu_de_la_page(&self, rang: i32) {
        (self.ui.global::<SectionPages>()).invoke_menu(rang, 100.0, 300.0);
        self.tourner();
    }

    pub(super) fn choix_du_menu(&self, rang: i32, choix: ActionUi) {
        self.menu_de_la_page(rang);
        self.ui.invoke_choisir_action(choix);
        self.tourner();
    }
}

#[test]
fn nouvelle_page_se_remplit_se_cree_et_ctrl_z_la_retire() {
    let e = Essai::neuf();
    e.nouvelle();
    assert_eq!(e.boite(), GenreBoite::Page);
    let edition = e.edition();
    assert!(!edition.get_modification());
    assert_eq!(
        (edition.get_nom(), edition.get_annonce()),
        ("".into(), "".into())
    );
    assert_eq!(edition.get_pictos().row_count(), 24);
    assert_eq!(edition.get_couleurs().row_count(), 10);
    assert_eq!(edition.get_pictos().row_data(3).unwrap().libelle, "Étoile");
    e.remplir("  Été 2026 ", Picto::Voyage, Couleur::Ciel);
    e.valider();
    assert_eq!(e.boite(), GenreBoite::Aucune);
    let creee = ("Été 2026".to_owned(), Picto::Voyage, Couleur::Ciel, 0);
    assert_eq!(e.toutes()[2], creee);
    assert_eq!(e.avis(), "Page « Été 2026 » créée.");
    assert!(e.sur_la_page(), "le panneau n'a pas bougé");
    let barre = e.ui.global::<SectionPages>().get_pages();
    assert_eq!(barre.row_data(2).unwrap().nom, "Été 2026");
    e.texte("z", true, false);
    assert_eq!(e.noms_des_pages(), ["Projets", "Jeux"]);
}

#[test]
fn un_nom_refuse_le_dit_et_garde_la_boite() {
    let e = Essai::neuf();
    e.nouvelle();
    let cas = [
        ("", "Donnez un nom à la page."),
        ("   ", "Donnez un nom à la page."),
        ("pROJETS", "La page « Projets » existe déjà."),
        (
            &"x".repeat(61),
            "Ce nom est trop long : 60 caractères au plus.",
        ),
    ];
    for (nom, attendu) in cas {
        e.remplir(nom, Picto::Livre, Couleur::Anis);
        e.valider();
        assert_eq!(e.edition().get_erreur(), attendu, "{nom}");
        assert_eq!(e.boite(), GenreBoite::Page);
        assert_eq!(e.edition().get_nom(), nom, "ce qui est tapé reste");
    }
    assert_eq!(e.noms_des_pages(), ["Projets", "Jeux"]);
    e.remplir("Voyages", Picto::Livre, Couleur::Anis);
    e.valider();
    assert_eq!(e.boite(), GenreBoite::Aucune);
    // La boîte suivante repart de zéro.
    e.nouvelle();
    assert_eq!(e.edition().get_erreur(), "");
    assert_eq!(e.edition().get_nom(), "");
    e.renoncer();
    assert_eq!(e.boite(), GenreBoite::Aucune);
    assert_eq!(e.noms_des_pages(), ["Projets", "Jeux", "Voyages"]);
}

/// Depuis « Ajouter à une page » : elle naît avec les éléments choisis, d'un seul geste.
#[test]
fn nouvelle_page_du_sous_menu_nait_avec_les_choisis() {
    let e = Essai::neuf();
    e.choisir(&[DOSSIER, FICHIER]);
    e.geste(|p| p.invoke_menu_ligne(UN, DOSSIER, 10.0, 10.0, false));
    e.nouvelle_du_menu();
    assert_eq!(e.boite(), GenreBoite::Page);
    assert_eq!(e.edition().get_annonce(), "Avec 2 éléments.");
    // Le choix change derrière la boîte : elle garde ce qu'elle a annoncé.
    e.remplir("Avec eux", Picto::Livre, Couleur::Anis);
    e.valider();
    let page = pages::avec(|p| p.toutes()[2].id.clone()).unwrap();
    assert_eq!(
        e.sur(&page),
        [FICHES[0], FICHES[2]].map(|n| e.banc.chemin(n))
    );
    assert_eq!(e.avis(), "Page « Avec eux » créée avec 2 éléments.");
    assert_eq!(e.fiches(), FICHES);
    e.texte("z", true, false);
    assert_eq!(e.noms_des_pages(), ["Projets", "Jeux"], "un seul geste");
    assert!(e.demandes().is_empty());
}

#[test]
fn modifier_part_de_ce_que_la_page_est() {
    let e = Essai::neuf();
    // Projets et Jeux aussi se modifient.
    for (rang, nom, picto, couleur) in [
        (PROJETS, "Projets", Picto::Projets, Couleur::Mixage),
        (JEUX, "Jeux", Picto::Jeux, Couleur::Jeux),
    ] {
        e.choix_du_menu(rang, ActionUi::ModifierLaPage);
        assert_eq!(e.boite(), GenreBoite::Page);
        assert!(e.edition().get_modification());
        assert_eq!(e.edition().get_nom(), nom);
        assert_eq!(Picto::TOUS[e.edition().get_picto() as usize], picto);
        assert_eq!(Couleur::TOUS[e.edition().get_couleur() as usize], couleur);
        e.renoncer();
    }
    let avant = e.toutes();
    e.choix_du_menu(JEUX, ActionUi::ModifierLaPage);
    // Son propre nom lui reste permis ; sans rien changer, rien ne se note.
    e.valider();
    assert_eq!(e.toutes(), avant);
    e.choix_du_menu(JEUX, ActionUi::ModifierLaPage);
    e.remplir("À jouer", Picto::Etoile, Couleur::Sons);
    e.valider();
    assert_eq!(e.toutes()[1].0, "À jouer");
    assert_eq!(e.toutes()[1].1, Picto::Etoile);
    e.texte("z", true, false);
    assert_eq!(e.toutes(), avant);
}

#[test]
fn supprimer_se_confirme_et_rien_ne_bouge_sur_le_disque() {
    let e = Essai::neuf();
    let disque = e.disque();
    let page = e.creee("À trier");
    let mien = Element::nouveau(e.banc.chemin(FICHES[0]), true);
    pages::changer(|p| p.ajouter(&page, [mien])).unwrap();
    e.tourner();
    e.choix_du_menu(2, ActionUi::SupprimerLaPage);
    assert_eq!(e.boite(), GenreBoite::Confirmation);
    let boites = e.ui.global::<Boites>();
    assert_eq!(boites.get_titre(), "Supprimer la page « À trier » ?");
    let message = "La page seule s'en va, avec sa fiche. Les dossiers et les fichiers ne bougent pas du disque.";
    assert_eq!(boites.get_message(), message);
    e.renoncer();
    assert_eq!(e.noms_des_pages().len(), 3);
    e.choix_du_menu(2, ActionUi::SupprimerLaPage);
    e.confirmer();
    assert_eq!(e.noms_des_pages(), ["Projets", "Jeux"]);
    assert_eq!(e.avis(), "Page « À trier » supprimée.");
    assert!(e.demandes().is_empty());
    assert_eq!(e.disque(), disque);
    e.texte("z", true, false);
    assert_eq!(e.sur(&page), [e.banc.chemin(FICHES[0])]);
}

#[test]
fn projets_et_jeux_ne_se_suppriment_pas() {
    let e = Essai::neuf();
    e.creee("Une");
    let ligne = |rang| {
        e.menu_de_la_page(rang);
        let lignes = e.ui.get_menu_actions();
        let actions: Vec<_> = lignes.iter().filter(|l| !l.separateur).collect();
        assert_eq!(actions.len(), 4);
        assert!(actions[..3].iter().all(|l| l.active));
        let supprimer = actions[3].clone();
        assert_eq!(supprimer.action, ActionUi::SupprimerLaPage);
        (supprimer.active, supprimer.pourquoi.to_string())
    };
    let raison = "Projets et Jeux restent toujours".to_owned();
    assert_eq!(ligne(PROJETS), (false, raison.clone()));
    assert_eq!(ligne(JEUX), (false, raison));
    assert_eq!(ligne(2), (true, String::new()));
    // Même choisie, la ligne éteinte ne fait rien.
    e.choix_du_menu(JEUX, ActionUi::SupprimerLaPage);
    assert_eq!(e.boite(), GenreBoite::Aucune);
    assert_eq!(e.noms_des_pages().len(), 3);
}

#[test]
fn le_menu_ouvre_la_page() {
    let e = Essai::neuf();
    let onglets = || {
        let onglets = e.ui.global::<Panneaux>().get_onglets_1();
        (onglets.onglets.row_count(), onglets.actif)
    };
    let (avant, _) = onglets();
    e.choix_du_menu(JEUX, ActionUi::OuvrirLaPageDansUnOnglet);
    assert_eq!(e.ui.global::<SectionPages>().get_ouverte(), JEUX);
    assert_eq!(onglets().0, avant + 1);
    e.choix_du_menu(PROJETS, ActionUi::OuvrirLaPage);
    assert_eq!(e.ui.global::<SectionPages>().get_ouverte(), PROJETS);
    assert_eq!(onglets().0, avant + 1);
}

/// Une autre fenêtre supprime la page pendant que la boîte est ouverte : elle se ferme et le dit. Modifiée, elle
/// reste, et ce qui s'y valide l'emporte.
#[test]
fn la_page_partie_ailleurs_ferme_sa_boite() {
    let e = Essai::neuf();
    for choix in [ActionUi::ModifierLaPage, ActionUi::SupprimerLaPage] {
        let page = e.creee("Une");
        e.choix_du_menu(2, choix);
        assert!(e.boite_ouverte());
        pages::changer(|p| p.modifier(&page, "Une bis", Picto::Livre, Couleur::Anis)).unwrap();
        e.tourner();
        assert!(e.boite_ouverte(), "{choix:?}");
        pages::changer(|p| p.supprimer(&page)).unwrap();
        e.tourner();
        assert!(!e.boite_ouverte(), "{choix:?}");
        assert_eq!(e.avis(), "Cette page n'existe plus.");
        // Une validation arrivée en retard ne vise rien.
        e.valider();
        e.confirmer();
        assert_eq!(e.noms_des_pages(), ["Projets", "Jeux"]);
    }
    // Une création ne dépend d'aucune page.
    let page = e.creee("Une");
    e.nouvelle();
    pages::changer(|p| p.supprimer(&page)).unwrap();
    e.tourner();
    assert_eq!(e.boite(), GenreBoite::Page);
}

/// Son menu ouvert vise la page du clic : partie ailleurs, il se ferme, et la suivante n'est pas prise pour elle.
#[test]
fn la_page_partie_ailleurs_ferme_son_menu() {
    let e = Essai::neuf();
    let (page, _) = (e.creee("Une"), e.creee("Deux"));
    e.menu_de_la_page(2);
    let ouvert = || e.ui.get_menu_genre() != recif_ui::GenreMenuUi::Aucun;
    assert!(ouvert());
    pages::changer(|p| p.supprimer(&page)).unwrap();
    e.tourner();
    assert!(!ouvert());
    e.ui.invoke_choisir_action(ActionUi::SupprimerLaPage);
    e.tourner();
    assert_eq!(e.boite(), GenreBoite::Aucune);
    assert_eq!(e.noms_des_pages(), ["Projets", "Jeux", "Deux"]);
}

/// Derrière la boîte, aucune action ne se fait ; la fenêtre rangée la ferme.
#[test]
fn rien_ne_se_fait_derriere_la_boite() {
    let e = Essai::neuf();
    e.choisir(&[DOSSIER]);
    e.nouvelle();
    e.touche(Key::Delete);
    e.action(Action::Supprimer);
    assert_eq!(e.fiches(), FICHES);
    e.choix_du_menu(JEUX, ActionUi::ModifierLaPage);
    assert!(!e.edition().get_modification(), "la première boîte reste");
    e.remplir("Commencé", Picto::Livre, Couleur::Anis);
    e.nouvelle();
    e.nouvelle_du_menu();
    assert_eq!(e.edition().get_nom(), "Commencé");
    liaison::suspendre(e.numero);
    e.tourner();
    assert_eq!(e.boite(), GenreBoite::Aucune);
}

#[test]
fn des_pages_pas_encore_lues_ne_s_ouvrent_pas_a_la_creation() {
    let e = Essai::neuf();
    pages::tenues_par_un_autre();
    liaison::pages::pages_changees();
    e.tourner();
    e.nouvelle();
    assert_eq!(
        (e.boite(), e.avis()),
        (GenreBoite::Aucune, pages::PAS_ENCORE_LUES.into())
    );
    e.menu_de_la_page(PROJETS);
    let lignes = e.ui.get_menu_actions();
    let modifier = lignes.iter().find(|l| l.action == ActionUi::ModifierLaPage);
    let modifier = modifier.unwrap();
    assert!(!modifier.active);
    assert_eq!(
        modifier.pourquoi,
        "Le fichier des pages ne se lit pas encore"
    );
    pages::lues(Pages::default());
}
