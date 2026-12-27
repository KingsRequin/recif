//! La rubrique « Barre latérale » de la page de réglages : les favoris et les pages. Ses serveurs sont dans les essais des
//! lieux distants.

use recif_core::citation::citer;
use recif_core::pages::{Couleur, Picto};
use recif_core::reglages::{Changement, Favori, GesteDeFavori, Reglages};
use recif_ui::{EditionDePage, GenreBoite, LigneDeReglage, ReglagesUi};
use slint::Model;

use super::favoris::ecrits;
use super::*;
use crate::reglages;

impl Essai {
    /// La page de réglages, sur cette rubrique, avec ces favoris.
    fn dans_la_rubrique(favoris: &[&str]) -> Self {
        let e = Self::neuf();
        let voulus: Vec<_> = favoris.iter().map(|n| (*n, e.banc.chemin(n))).collect();
        e.epingles(&voulus);
        e.ouvrir_les_reglages();
        e.aller_a_la_rubrique("Barre latérale");
        e
    }

    fn cle_du_favori(&self, nom: &str) -> String {
        format!("favori.{}", self.banc.chemin(nom).display())
    }

    /// Les noms des lignes dont la clé commence ainsi.
    fn lignes_en(&self, debut: &str) -> Vec<String> {
        let lignes = self.ui.global::<ReglagesUi>().get_lignes();
        let siennes = lignes.iter().filter(|l| l.cle.starts_with(debut));
        siennes.map(|l| l.libelle.into()).collect()
    }

    fn faire(&self, cle: &str, geste: i32) {
        let rang = self.montrer_la_ligne(cle) as i32;
        (self.ui.global::<ReglagesUi>()).invoke_faire(rang, geste);
        self.tourner();
    }

    fn genre_ouvert(&self) -> GenreBoite {
        self.ui.global::<Boites>().get_genre()
    }
}

fn libelles(ligne: &LigneDeReglage) -> Vec<String> {
    ligne.gestes.iter().map(|g| g.libelle.into()).collect()
}

#[test]
fn la_rubrique_range_et_renomme_les_favoris() {
    let e = Essai::dans_la_rubrique(&["a", "b", "c"]);
    assert_eq!(e.lignes_en("favori."), ["a", "b", "c"]);
    let ligne = e.reglage(&e.cle_du_favori("a"));
    assert_eq!(
        libelles(&ligne),
        ["Renommer", "Monter", "Descendre", "Retirer"]
    );
    assert!(
        e.reglage("titre.favoris")
            .detail
            .contains("jamais celui du dossier")
    );
    let c = e.cle_du_favori("c");
    e.faire(&c, 1);
    assert_eq!(e.lignes_en("favori."), ["a", "c", "b"]);
    assert_eq!(e.de_la_barre()[1].0, "c", "la barre suit aussitôt");
    // Le clavier est resté sur lui.
    e.presser(Key::RightArrow);
    e.presser(Key::Return);
    assert_eq!(e.lignes_en("favori."), ["a", "b", "c"]);
    let page = e.ui.global::<ReglagesUi>();
    e.faire(&c, 0);
    assert!(page.get_nomme() && page.get_saisie() == "c");
    page.set_saisie("  Mes choses ".into());
    e.presser(Key::Return);
    assert_eq!(e.lignes_en("favori."), ["a", "b", "Mes choses"]);
    // Vide, il garde le sien.
    e.faire(&c, 0);
    page.set_saisie(" ".into());
    e.presser(Key::Return);
    assert_eq!(e.lignes_en("favori."), ["a", "b", "Mes choses"]);
    assert_eq!(ecrits()[2].1, e.banc.chemin("c").to_str().unwrap());
    for nom in ["a", "b", "c"] {
        e.faire(&e.cle_du_favori(nom), 3);
    }
    assert!(e.lignes_en("favori.").is_empty() && e.de_la_barre().is_empty());
    assert_eq!(
        e.lignes_en("propos.favoris").len(),
        1,
        "une phrase dit comment en avoir"
    );
    assert!(e.demandes().is_empty());
}

/// Écrit deux fois à la main : chaque ligne se joint, se range et se retire seule.
#[test]
fn un_favori_double_a_la_main_reste_utilisable() {
    let e = Essai::neuf();
    let [a, b] = ["a", "b"].map(|nom| e.banc.chemin(nom).to_str().unwrap().to_owned());
    let favori = |nom: &str, chemin: &str| Favori {
        nom: nom.into(),
        chemin: chemin.into(),
        picto: "folder".into(),
    };
    reglages::poser(Reglages {
        favoris: vec![favori("Un", &a), favori("Deux", &a.to_uppercase())],
        ..Reglages::default()
    });
    let ajout = GesteDeFavori::Ajouter(favori("Trois", &b));
    reglages::changer(Changement::Favoris(ajout));
    e.ouvrir_les_reglages();
    e.aller_a_la_rubrique("Barre latérale");
    let page = e.ui.global::<ReglagesUi>();
    let visee = || {
        let ligne = page.get_lignes().row_data(page.get_rang() as usize);
        ligne.unwrap().libelle
    };
    e.presser(Key::Tab);
    let parcourues = [(); 3].map(|()| {
        e.presser(Key::DownArrow);
        visee()
    });
    assert_eq!(parcourues, ["Un", "Deux", "Trois"]);
    e.presser(Key::UpArrow);
    assert_eq!(visee(), "Deux");
    // « Monter » : elle passe devant l'autre, et garde le clavier.
    e.presser(Key::RightArrow);
    e.presser(Key::Return);
    assert_eq!(e.lignes_en("favori."), ["Deux", "Un", "Trois"]);
    assert_eq!(visee(), "Deux");
    for attendus in [["Un", "Deux", "Trois"], ["Un", "Trois", "Deux"]] {
        page.invoke_faire(page.get_rang(), 2);
        e.tourner();
        assert_eq!(e.lignes_en("favori."), attendus);
        assert_eq!(visee(), "Deux");
    }
    page.invoke_faire(page.get_rang(), 0);
    e.tourner();
    page.set_saisie("Second".into());
    e.presser(Key::Return);
    assert_eq!(e.lignes_en("favori."), ["Un", "Trois", "Second"]);
    page.invoke_faire(page.get_rang(), 3);
    e.tourner();
    assert_eq!(e.lignes_en("favori."), ["Un", "Trois"]);
}

/// « Remettre » rend le dernier retiré, puis celui d'avant, tant que la page est ouverte.
#[test]
fn un_favori_retire_se_remet_depuis_la_rubrique() {
    let e = Essai::dans_la_rubrique(&["a", "b", "c"]);
    let page = e.ui.global::<ReglagesUi>();
    e.faire(&e.cle_du_favori("b"), 0);
    page.set_saisie("Mien".into());
    e.presser(Key::Return);
    e.faire(&e.cle_du_favori("b"), 3);
    let dit = format!("{} n'est plus dans les favoris", citer("Mien"));
    assert_eq!(e.reglage("retire").libelle, dit);
    // Le clavier est à la suivante : une touche de trop ne remet rien.
    let visee = page.get_lignes().row_data(page.get_rang() as usize);
    assert_eq!(visee.unwrap().libelle, "c");
    e.faire(&e.cle_du_favori("a"), 3);
    e.aller_a_la_rubrique("Général");
    e.aller_a_la_rubrique("Barre latérale");
    e.faire("retire", 0);
    assert_eq!(e.lignes_en("favori."), ["a", "c"]);
    e.faire("retire", 0);
    assert_eq!(e.lignes_en("favori."), ["a", "Mien", "c"]);
    assert!(e.lignes_en("retire").is_empty());
    // Épinglé de nouveau autrement, il n'y a plus rien à remettre.
    e.faire(&e.cle_du_favori("a"), 3);
    e.epingles(&[("a", e.banc.chemin("a"))]);
    assert!(e.lignes_en("retire").is_empty());
}

/// Le clavier va au favori qui revient, même au bout de la liste : une touche de trop n'ouvre rien d'autre.
#[test]
fn le_favori_remis_au_bout_prend_le_clavier() {
    let e = Essai::dans_la_rubrique(&[]);
    for (favoris, dernier) in [(&["a", "b", "c"][..], "c"), (&["a"][..], "a")] {
        let voulus: Vec<_> = favoris.iter().map(|f| (*f, e.banc.chemin(f))).collect();
        e.epingles(&voulus);
        e.faire(&e.cle_du_favori(dernier), 3);
        e.faire("retire", 0);
        assert_eq!(e.lignes_en("favori."), favoris);
        let page = e.ui.global::<ReglagesUi>();
        let visee = page.get_lignes().row_data(page.get_rang() as usize);
        assert_eq!(visee.unwrap().libelle, dernier);
    }
}

/// Le dossier change de nom pendant que celui du favori s'écrit.
#[test]
fn le_nom_qui_s_ecrit_suit_le_dossier_renomme() {
    let e = Essai::dans_la_rubrique(&["a", "b"]);
    e.faire(&e.cle_du_favori("b"), 0);
    let page = e.ui.global::<ReglagesUi>();
    page.set_saisie("Mien".into());
    e.banc.deplacer(&[("b", "z")]);
    e.tourner();
    assert!(page.get_nomme());
    e.presser(Key::Return);
    assert_eq!(e.lignes_en("favori."), ["a", "Mien"]);
}

/// Au bout de la liste, le geste s'éteint et dit pourquoi, comme dans le menu.
#[test]
fn au_bout_de_la_liste_monter_et_descendre_s_eteignent() {
    let e = Essai::dans_la_rubrique(&["a", "b"]);
    let refus = |nom: &str| -> Vec<String> {
        let gestes = e.reglage(&e.cle_du_favori(nom)).gestes;
        gestes.iter().map(|g| g.refus.into()).collect()
    };
    assert_eq!(refus("a"), ["", "C'est déjà le premier", "", ""]);
    assert_eq!(refus("b"), ["", "", "C'est déjà le dernier", ""]);
    e.faire(&e.cle_du_favori("b"), 1);
    assert_eq!(refus("b"), ["", "C'est déjà le premier", "", ""]);
}

/// Celui du démarrage ouvre la même boîte.
#[test]
fn un_dossier_s_ajoute_depuis_la_rubrique() {
    let e = Essai::dans_la_rubrique(&["a"]);
    assert_eq!(
        libelles(&e.reglage("titre.favoris")),
        ["Ajouter un dossier…"]
    );
    e.faire("titre.favoris", 0);
    assert_eq!(e.lignes_en("favori."), ["a"], "aucun choix");
    for _ in 0..2 {
        (e.fictif.boites.choix.borrow_mut()).push_back(e.banc.chemin("b"));
        e.faire("titre.favoris", 0);
        assert_eq!(e.lignes_en("favori."), ["a", "b"]);
    }
}

/// Un favori change ailleurs pendant que la page est ouverte.
#[test]
fn la_rubrique_suit_ce_qui_change_ailleurs() {
    let e = Essai::dans_la_rubrique(&["a"]);
    e.banc.deplacer(&[("a", "z")]);
    e.tourner();
    let ligne = e.reglage(&e.cle_du_favori("z"));
    let entier = ligne.chemin.iter().last().unwrap();
    assert_eq!(entier, e.banc.chemin("z").to_str().unwrap());
    let retirer = GesteDeFavori::Retirer(e.banc.chemin("z").to_str().unwrap().into());
    reglages::changer(Changement::Favoris(retirer));
    e.tourner();
    assert!(e.lignes_en("favori.").is_empty());
    pages::changer(|p| p.creer("Bricolage", Picto::Projets, Couleur::Ciel)).unwrap();
    e.tourner();
    assert_eq!(e.lignes_en("page."), ["Projets", "Jeux", "Bricolage"]);
}

/// Les boîtes des pages, telles que la barre les ouvre ; fermées, la rubrique revient.
#[test]
fn les_pages_s_ouvrent_dans_leur_boite() {
    let e = Essai::dans_la_rubrique(&[]);
    assert_eq!(e.lignes_en("page."), ["Projets", "Jeux"]);
    assert_eq!(libelles(&e.reglage("titre.pages")), ["Nouvelle page…"]);
    let edition = e.ui.global::<EditionDePage>();
    e.faire("page.projets", 0);
    assert_eq!(e.genre_ouvert(), GenreBoite::Page);
    assert!(edition.get_modification());
    edition.set_nom("Chantiers".into());
    edition.invoke_valider();
    e.tourner();
    assert_eq!(e.genre_ouvert(), GenreBoite::Reglages);
    assert_eq!(e.lignes_en("page."), ["Chantiers", "Jeux"]);
    e.faire("titre.pages", 0);
    assert_eq!(e.genre_ouvert(), GenreBoite::Page);
    assert!(!edition.get_modification());
    e.ui.global::<Boites>().invoke_renoncer();
    e.tourner();
    assert_eq!(e.genre_ouvert(), GenreBoite::Reglages);
    // Tant que le fichier des pages ne se lit pas, rien ne s'y change.
    pages::tenues_par_un_autre();
    liaison::pages::pages_changees();
    e.tourner();
    assert!(e.lignes_en("page.").is_empty());
    assert!(libelles(&e.reglage("titre.pages")).is_empty());
    assert_eq!(e.lignes_en("propos.pages").len(), 1);
}

/// Entrée, Suppr ou Échap tenue ne fait qu'une chose (R2929) : ni un second favori retiré, ni un nom aussitôt validé.
#[test]
fn une_touche_tenue_n_agit_qu_une_fois_sur_un_favori() {
    let e = Essai::dans_la_rubrique(&["a", "b", "c"]);
    let page = e.ui.global::<ReglagesUi>();
    let visee = || {
        let ligne = page.get_lignes().row_data(page.get_rang() as usize);
        String::from(ligne.unwrap().libelle)
    };
    let sur_le_geste = |nom: &str, geste: usize| {
        e.viser(&e.cle_du_favori(nom));
        (0..geste).for_each(|_| e.presser(Key::RightArrow));
    };
    sur_le_geste("b", 3);
    e.tenir(Key::Return);
    assert_eq!(
        (e.lignes_en("favori."), visee()),
        (vec!["a".into(), "c".into()], "c".into())
    );
    e.viser("retire");
    e.tenir(Key::Return);
    assert_eq!(e.lignes_en("favori."), ["a", "b", "c"]);
    assert_eq!(visee(), "b");
    // « Renommer » ouvre le champ et le laisse ouvert ; Entrée le valide sans le rouvrir, Échap le quitte sans fermer.
    sur_le_geste("b", 0);
    e.tenir(Key::Return);
    assert!(page.get_nomme());
    page.set_saisie("Mien".into());
    e.tenir(Key::Return);
    assert!(!page.get_nomme());
    assert_eq!(e.lignes_en("favori."), ["a", "Mien", "c"]);
    e.presser(Key::Return);
    page.set_saisie("Autre".into());
    e.tenir(Key::Escape);
    assert!(!page.get_nomme() && e.boite_ouverte());
    assert_eq!(e.lignes_en("favori."), ["a", "Mien", "c"]);
    // Suppr ne retire pas un favori : seul « Retirer » le fait.
    e.tenir(Key::Delete);
    assert_eq!(e.lignes_en("favori."), ["a", "Mien", "c"]);
}

/// Dans le champ, écrire et effacer se répètent comme partout.
#[test]
fn ecrire_et_effacer_se_repetent_dans_le_nom() {
    let e = Essai::dans_la_rubrique(&["a"]);
    let page = e.ui.global::<ReglagesUi>();
    e.faire(&e.cle_du_favori("a"), 0);
    let tenir = |touche: slint::SharedString| {
        let text = || touche.clone();
        for evenement in [
            WindowEvent::KeyPressed { text: text() },
            WindowEvent::KeyPressRepeated { text: text() },
            WindowEvent::KeyPressRepeated { text: text() },
            WindowEvent::KeyReleased { text: text() },
        ] {
            e.ui.window().dispatch_event(evenement);
        }
        e.tourner();
        String::from(page.get_saisie())
    };
    assert_eq!(tenir("x".into()), "xxx", "à la place du nom choisi");
    e.presser("y");
    e.presser("z");
    assert_eq!(tenir(Key::Backspace.into()), "xx");
    tenir(Key::LeftArrow.into());
    assert_eq!(tenir(Key::Delete.into()), "");
    assert!(page.get_nomme());
}

/// Le dernier favori retiré, le clavier passe à « Remettre » : la touche encore tenue ne le remet pas.
#[test]
fn entree_tenue_ne_remet_pas_le_dernier_favori() {
    let e = Essai::dans_la_rubrique(&["a"]);
    let page = e.ui.global::<ReglagesUi>();
    e.viser(&e.cle_du_favori("a"));
    (0..3).for_each(|_| e.presser(Key::RightArrow));
    e.tenir(Key::Return);
    assert!(e.lignes_en("favori.").is_empty());
    let visee = page.get_lignes().row_data(page.get_rang() as usize);
    assert_eq!(visee.unwrap().cle, "retire");
    e.tenir(Key::Delete);
    assert!(
        e.lignes_en("favori.").is_empty(),
        "Suppr ne remet que ce qui a changé"
    );
    e.tenir(Key::Return);
    assert_eq!(e.lignes_en("favori."), ["a"]);
}
