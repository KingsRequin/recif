//! Les favoris de la barre latérale, par les vrais rappels : ils suivent leur dossier, s'épinglent depuis le menu d'un
//! dossier, et ont le leur.

use recif_core::reglages::{Changement, Favori, FavoriVise, GesteDeFavori, Reglages};
use recif_ui::{ActionUi, GenreBoite, GenreMenuUi, NomDuFavori, SectionFavoris};
use slint::Model;

use super::*;
use crate::actions::chantier::{Suite, agir_au_chantier, avec_chantier};
use crate::exterieur::Operations;
use crate::reglages;
use crate::reglages::cibles::{Retire, retirer};

fn favori(nom: &str, chemin: impl AsRef<Path>) -> Favori {
    Favori {
        nom: nom.into(),
        chemin: chemin.as_ref().to_str().unwrap().into(),
        picto: "folder".into(),
    }
}

/// Le nom et le chemin écrit de chacun, dans l'ordre.
pub(super) fn ecrits() -> Vec<(String, String)> {
    let paire = |f: &Favori| (f.nom.clone(), f.chemin.clone());
    reglages::avec(|r| r.favoris.iter().map(paire).collect())
}

impl Essai {
    /// La barre n'a plus que ces favoris.
    pub(super) fn epingles(&self, voulus: &[(&str, PathBuf)]) {
        let anciens = reglages::avec(|r| r.favoris.clone()).into_iter();
        let retirer = anciens.map(|f| GesteDeFavori::Retirer(f.chemin.into()));
        let neufs = voulus.iter().map(|(nom, chemin)| favori(nom, chemin));
        let gestes = retirer.chain(neufs.map(GesteDeFavori::Ajouter));
        reglages::changer_ensemble(gestes.map(Changement::Favoris));
        self.tourner();
    }

    /// Les favoris que montre la barre : leur nom, et leur chemin développé.
    pub(super) fn de_la_barre(&self) -> Vec<(String, String)> {
        let favoris = self.ui.get_favoris();
        let paire = |f: recif_ui::FavoriVue| (f.nom.into(), f.chemin.into());
        favoris.iter().map(paire).collect()
    }

    fn dossier(&self, nom: &str) -> String {
        self.banc.chemin(nom).to_str().unwrap().into()
    }

    /// Ce que devient chaque favori épinglé sur ces dossiers, une fois `geste` fait.
    fn suivis(&self, dossiers: &[&str], geste: impl FnOnce()) -> Vec<String> {
        let voulus: Vec<_> = dossiers.iter().map(|d| (*d, self.banc.chemin(d))).collect();
        self.epingles(&voulus);
        geste();
        self.tourner();
        let ecrits: Vec<_> = ecrits().into_iter().map(|(_, chemin)| chemin).collect();
        let montres = self.de_la_barre().into_iter().map(|(_, chemin)| chemin);
        assert_eq!(ecrits, montres.collect::<Vec<_>>());
        ecrits
    }

    /// Jusqu'à ce que l'opération en cours soit faite, pour de bon.
    fn operation_faite(&self) {
        while avec_chantier(|c| c.occupe()).unwrap() {
            (self.boucle.recv_timeout(Duration::from_secs(60))).expect("une opération finie")();
        }
        self.tourner();
    }
}

// ---- Suivre ----

/// Avec ce qu'il contient, et sous une autre casse ; un voisin dont le nom commence pareil ne bouge pas.
#[test]
fn un_favori_suit_son_dossier_renomme() {
    let e = Essai::neuf();
    let attendus = |noms: &[&str]| noms.iter().map(|n| e.dossier(n)).collect::<Vec<_>>();
    let dossiers = ["a", r"a\projet", "ab", "c"];
    let suivis = e.suivis(&dossiers, || e.banc.deplacer(&[("a", r"b\z")]));
    assert_eq!(suivis, attendus(&[r"b\z", r"b\z\projet", "ab", "c"]));
    let suivis = e.suivis(&dossiers, || e.banc.deplacer(&[("a", "A")]));
    assert_eq!(suivis, attendus(&["A", r"A\projet", "ab", "c"]));
    // Deux noms échangés par la même opération.
    let suivis = e.suivis(&dossiers, || e.banc.deplacer(&[("a", "c"), ("c", "a")]));
    assert_eq!(suivis, attendus(&["c", r"c\projet", "ab", "a"]));
}

#[test]
fn et_revient_avec_annuler() {
    let e = Essai::neuf();
    let racine = e.banc.chemin("");
    (e.fictif.operations).replace(Operations::Reelles { racine });
    let (de, numero) = (e.banc.chemin(r"a\projet"), e.numero);
    let suivis = e.suivis(&[r"a\projet"], || {
        agir_au_chantier(move |c| c.renommer(numero, de, "renommé".into()));
        e.operation_faite();
    });
    assert!(e.banc.chemin(r"a\renommé").is_dir());
    assert_eq!(suivis, [e.dossier(r"a\renommé")]);
    e.action(Action::Annuler);
    e.operation_faite();
    assert!(e.banc.chemin(r"a\projet").is_dir());
    assert_eq!(ecrits()[0].1, e.dossier(r"a\projet"));
    assert_eq!(e.de_la_barre()[0].1, e.dossier(r"a\projet"));
}

#[test]
fn la_variable_userprofile_reste_ecrite() {
    let e = Essai::neuf();
    let profil = PathBuf::from(std::env::var("USERPROFILE").unwrap());
    let deplacer = |ancien: &str, nouveau: PathBuf| {
        let ancien = profil.join(ancien);
        liaison::actions::appliquer(vec![Suite::Deplace { ancien, nouveau }]);
        e.tourner();
        ecrits()[0].1.clone()
    };
    e.epingles(&[("Essai", r"%USERPROFILE%\essai\sous".into())]);
    let renomme = deplacer("essai", profil.join("neuf"));
    assert_eq!(renomme, r"%USERPROFILE%\neuf\sous");
    // Parti du profil, elle n'aurait plus de sens.
    assert_eq!(deplacer("neuf", r"Q:\neuf".into()), r"Q:\neuf\sous");
}

/// La corbeille peut le rendre.
#[test]
fn un_dossier_supprime_garde_son_favori() {
    let e = Essai::neuf();
    let suivis = e.suivis(&[r"a\projet"], || {
        let cibles = vec![e.banc.chemin(r"a\projet")];
        let numero = e.numero;
        agir_au_chantier(move |c| c.supprimer(numero, cibles, false));
        e.operation_faite();
    });
    assert_eq!(e.demandes().len(), 1);
    assert_eq!(suivis, [e.dossier(r"a\projet")]);
}

/// Le premier dossier supprimé, un autre prend son nom.
#[test]
fn un_dossier_renomme_comme_un_favori_n_en_laisse_qu_un() {
    let e = Essai::neuf();
    e.epingles(&[
        ("a", e.banc.chemin("a")),
        ("b", e.banc.chemin("b")),
        ("Mon projet", e.banc.chemin("c")),
    ]);
    e.banc.deplacer(&[("c", "a")]);
    e.tourner();
    let attendus = [("Mon projet", "a"), ("b", "b")];
    let attendus = attendus.map(|(nom, dossier)| (nom.to_owned(), e.dossier(dossier)));
    assert_eq!(e.de_la_barre(), attendus);
}

// ---- Épingler et retirer ----

impl Essai {
    /// Les lignes du menu ouvert : leur nom, et pourquoi elles sont éteintes.
    fn menu(&self) -> Vec<(String, String)> {
        let lignes = self.ui.get_menu_actions();
        let lignes = lignes.iter().filter(|l| !l.separateur);
        lignes
            .map(|l| (l.libelle.into(), l.pourquoi.into()))
            .collect()
    }

    /// Celles des favoris, dans le menu de cette fiche.
    fn sur_la_fiche(&self, rang: i32) -> Vec<String> {
        self.clic_droit(rang);
        let lignes = self.menu().into_iter().map(|(libelle, _)| libelle);
        let siennes = lignes.filter(|l| l.contains("favoris")).collect();
        self.ui.invoke_fermer_menu_actions();
        self.tourner();
        siennes
    }

    fn menu_du_favori(&self, rang: i32) {
        (self.ui.global::<SectionFavoris>()).invoke_menu(rang, 40.0, 100.0);
        self.tourner();
        assert_eq!(self.ui.get_menu_genre(), GenreMenuUi::Actions);
    }

    fn choisir_du_menu(&self, action: ActionUi) {
        self.ui.invoke_choisir_action(action);
        self.tourner();
        assert_eq!(self.ui.get_menu_genre(), GenreMenuUi::Aucun);
    }

    fn noms_de_la_barre(&self) -> Vec<String> {
        self.de_la_barre().into_iter().map(|(nom, _)| nom).collect()
    }

    fn genre_de_boite(&self) -> GenreBoite {
        self.ui.global::<Boites>().get_genre()
    }
}

#[test]
fn epingler_deux_fois_n_en_fait_qu_un() {
    let e = Essai::neuf();
    e.epingles(&[("Autre", e.banc.chemin("c"))]);
    assert_eq!(e.sur_la_fiche(DOSSIER), ["Épingler aux favoris"]);
    e.choisir(&[DOSSIER]);
    e.action(Action::EpinglerAuxFavoris);
    let epingles = [
        ("Autre".to_owned(), e.dossier("c")),
        ("projet".to_owned(), e.dossier(r"a\projet")),
    ];
    assert_eq!(e.de_la_barre(), epingles);
    assert_eq!(e.ui.get_favoris().row_data(1).unwrap().picto, "folder");
    assert_eq!(e.avis(), "« projet » est dans les favoris.");
    // Il l'est déjà : la seconde seule se montre, et ni l'action ni une autre écriture du même chemin n'en ajoutent.
    assert_eq!(e.sur_la_fiche(DOSSIER), ["Retirer des favoris"]);
    e.action(Action::EpinglerAuxFavoris);
    let crie = e.dossier(r"a\projet").to_uppercase();
    let ajout = GesteDeFavori::Ajouter(favori("Encore", crie));
    reglages::changer(Changement::Favoris(ajout));
    e.tourner();
    assert_eq!(e.de_la_barre(), epingles);
    e.action(Action::RetirerDesFavoris);
    assert_eq!(e.de_la_barre(), epingles[..1]);
    assert_eq!(e.sur_la_fiche(DOSSIER), ["Épingler aux favoris"]);
    assert!(e.demandes().is_empty());
}

/// Un favori écrit avec une variable se reconnaît à ce qu'elle vaut.
#[test]
fn seul_un_dossier_seul_s_epingle() {
    let e = Essai::neuf();
    assert!(e.sur_la_fiche(FICHIER).is_empty());
    e.choisir(&[DOSSIER, AUTRE]);
    assert!(e.sur_la_fiche(DOSSIER).is_empty(), "deux dossiers");
    e.partout();
    let projet = liaison::essais::rang_de(e.numero, &e.banc.chemin(FICHES[0])).unwrap();
    assert_eq!(e.sur_la_fiche(projet), ["Épingler aux favoris"]);
}

/// Ni par son menu, ni par une touche, qui demande l'action sans lui.
#[test]
fn rien_ne_s_epingle_dans_la_page_jeux() {
    let e = Essai::sur_la_page_de(IdPage::jeux());
    assert!(e.sur_la_fiche(DOSSIER).is_empty());
    let avant = e.de_la_barre();
    e.choisir(&[DOSSIER]);
    e.action(Action::EpinglerAuxFavoris);
    assert_eq!(e.de_la_barre(), avant);
}

// ---- Le menu d'un favori ----

#[test]
fn le_menu_d_un_favori_l_ouvre_le_deplace_et_le_retire() {
    let e = Essai::neuf();
    let [a, b, c] = ["a", "b", "c"].map(|nom| (nom, e.banc.chemin(nom)));
    e.epingles(&[a, b, c]);
    e.menu_du_favori(0);
    let actif = |libelle: &str| (libelle.to_owned(), String::new());
    let attendu = [
        actif("Ouvrir"),
        actif("Ouvrir dans un nouvel onglet"),
        actif("Renommer…"),
        ("Monter".to_owned(), "C'est déjà le premier".to_owned()),
        actif("Descendre"),
        actif("Retirer des favoris"),
    ];
    assert_eq!(e.menu(), attendu);
    e.choisir_du_menu(ActionUi::Descendre);
    assert_eq!(e.noms_de_la_barre(), ["b", "a", "c"]);
    e.menu_du_favori(2);
    assert_eq!(e.menu()[4].1, "C'est déjà le dernier");
    e.choisir_du_menu(ActionUi::Monter);
    assert_eq!(e.noms_de_la_barre(), ["b", "c", "a"]);
    // Le menu vise celui du clic, quoi que devienne la liste sous lui.
    e.menu_du_favori(1);
    let monter = GesteDeFavori::Avancer(e.dossier("a").into(), -2);
    reglages::changer(Changement::Favoris(monter));
    e.tourner();
    assert_eq!(e.menu()[4].1, "C'est déjà le dernier");
    e.choisir_du_menu(ActionUi::RetirerDesFavoris);
    assert_eq!(e.noms_de_la_barre(), ["a", "b"]);
    let montre = || liaison::essais::dossier_montre(e.numero).unwrap();
    e.menu_du_favori(1);
    e.choisir_du_menu(ActionUi::Ouvrir);
    assert_eq!(montre(), e.reel("b"));
    let onglets = || {
        e.ui.global::<Panneaux>()
            .get_onglets_1()
            .onglets
            .row_count()
    };
    let avant = onglets();
    e.menu_du_favori(0);
    e.choisir_du_menu(ActionUi::OuvrirNouvelOnglet);
    assert_eq!((montre(), onglets()), (e.reel("a"), avant + 1));
    // Parti d'une autre fenêtre pendant que son menu est ouvert.
    e.menu_du_favori(0);
    let retirer = GesteDeFavori::Retirer(e.dossier("a").into());
    reglages::changer(Changement::Favoris(retirer));
    e.tourner();
    assert_eq!(e.ui.get_menu_genre(), GenreMenuUi::Aucun);
}

/// Le dossier change de nom sous le menu, puis sous la boîte : le nom qui s'écrit reste, et va au même favori.
#[test]
fn le_menu_et_la_boite_suivent_le_dossier_renomme() {
    let e = Essai::neuf();
    e.epingles(&[("a", e.banc.chemin("a"))]);
    e.menu_du_favori(0);
    e.banc.deplacer(&[("a", "x")]);
    e.tourner();
    assert_eq!(e.ui.get_menu_genre(), GenreMenuUi::Actions);
    e.choisir_du_menu(ActionUi::Renommer);
    for lettre in "Mien".chars() {
        e.presser(lettre);
    }
    e.banc.deplacer(&[("x", "z")]);
    e.tourner();
    assert_eq!(e.genre_de_boite(), GenreBoite::Favori);
    let boite = e.ui.global::<NomDuFavori>();
    assert_eq!(boite.get_nom(), "Mien");
    let entier = boite.get_dossier().iter().last().unwrap();
    assert_eq!(entier, e.dossier("z"));
    e.presser(Key::Return);
    assert_eq!(e.de_la_barre(), [("Mien".to_owned(), e.dossier("z"))]);
}

/// Le bouton de l'avis rend au favori sa place et son nom, sous le nom que son dossier a pris entre-temps.
#[test]
fn un_favori_retire_se_remet() {
    let e = Essai::neuf();
    let [a, b, c] = ["a", "b", "c"].map(|nom| (nom, e.banc.chemin(nom)));
    e.epingles(&[a, ("Mien", b.1), c]);
    e.menu_du_favori(1);
    e.choisir_du_menu(ActionUi::RetirerDesFavoris);
    assert_eq!(e.noms_de_la_barre(), ["a", "c"]);
    assert_eq!(e.avis(), "« Mien » n'est plus dans les favoris.");
    let bouton = || e.ui.global::<Panneaux>().get_avis_bouton();
    assert_eq!(bouton(), "Remettre");
    e.banc.deplacer(&[("b", "z")]);
    e.tourner();
    e.geste(|p| p.invoke_agir_sur_l_avis());
    assert_eq!(e.noms_de_la_barre(), ["a", "Mien", "c"]);
    assert_eq!(ecrits()[1].1, e.dossier("z"));
    assert_eq!(bouton(), "");
}

/// Épinglé de nouveau autrement, il n'y a plus rien à remettre : l'avis s'en va, même dit par une autre fenêtre.
#[test]
fn l_avis_part_quand_le_favori_retire_est_revenu() {
    let e = Essai::neuf();
    e.epingles(&[("Mien", e.banc.chemin("a")), ("b", e.banc.chemin("b"))]);
    e.menu_du_favori(0);
    e.choisir_du_menu(ActionUi::RetirerDesFavoris);
    let bouton = || e.ui.global::<Panneaux>().get_avis_bouton();
    // Un autre favori change : il se remet toujours.
    let nommer = GesteDeFavori::Nommer(e.dossier("b").into(), "Autre".into());
    reglages::changer(Changement::Favoris(nommer));
    e.tourner();
    assert_eq!(bouton(), "Remettre");
    let ajouter = GesteDeFavori::Ajouter(favori("a", e.banc.chemin("a")));
    reglages::changer(Changement::Favoris(ajouter));
    e.tourner();
    assert_eq!((e.avis().as_str(), bouton().as_str()), ("", ""));
}

/// Deux lignes du même dossier, retirées dans deux fenêtres : l'une revenue, l'autre se remet encore.
#[test]
fn deux_doubles_retires_se_remettent_dans_les_deux_ordres() {
    let e = Essai::neuf();
    let a = e.banc.chemin("a");
    let retirer_les_deux = || {
        reglages::poser(Reglages {
            favoris: vec![favori("Un", &a), favori("Deux", &a)],
            ..Reglages::default()
        });
        [(); 2].map(|()| {
            let vise = reglages::avec(|r| FavoriVise::de(&r.favoris, 0)).unwrap();
            retirer(vise).unwrap()
        })
    };
    let noms = || {
        let mut noms: Vec<_> = ecrits().into_iter().map(|(nom, _)| nom).collect();
        noms.sort();
        noms
    };
    for premier in [0, 1] {
        let retires = retirer_les_deux();
        retires[premier].remettre();
        assert_eq!(retires[premier].place(), None);
        assert!(retires[1 - premier].place().is_some());
        retires[1 - premier].remettre();
        assert_eq!(noms(), ["Deux", "Un"]);
        // Tous deux revenus : une seconde fois ne fait rien.
        retires.iter().for_each(Retire::remettre);
        assert_eq!(noms(), ["Deux", "Un"]);
    }
    let retires = retirer_les_deux();
    reglages::changer(Changement::Favoris(GesteDeFavori::Ajouter(favori("a", &a))));
    assert_eq!(retires.each_ref().map(Retire::place), [None, None]);
}

/// Le nom montré, jamais le dossier.
#[test]
fn renommer_un_favori_ne_touche_pas_au_dossier() {
    let e = Essai::neuf();
    e.epingles(&[("a", e.banc.chemin("a")), ("b", e.banc.chemin("b"))]);
    let disque = e.disque();
    let ouvrir = || {
        e.menu_du_favori(0);
        e.choisir_du_menu(ActionUi::Renommer);
        assert_eq!(e.genre_de_boite(), GenreBoite::Favori);
    };
    let boite = e.ui.global::<NomDuFavori>();
    ouvrir();
    assert_eq!(boite.get_nom(), "a");
    // Le nom est choisi en entier : ce qui s'écrit le remplace.
    for lettre in "Mes choses".chars() {
        e.presser(lettre);
    }
    e.presser(Key::Return);
    assert_eq!(e.genre_de_boite(), GenreBoite::Aucune);
    assert_eq!(e.noms_de_la_barre(), ["Mes choses", "b"]);
    assert_eq!(ecrits()[0].1, e.dossier("a"));
    ouvrir();
    e.presser(" ");
    e.presser(Key::Return);
    assert_eq!(boite.get_erreur(), "Il faut un nom.");
    e.presser("x");
    assert_eq!(boite.get_erreur(), "");
    e.presser(Key::Escape);
    assert_eq!(e.genre_de_boite(), GenreBoite::Aucune);
    assert_eq!(e.noms_de_la_barre(), ["Mes choses", "b"]);
    // Au clavier : le nom, « Annuler », « Renommer », puis le nom.
    ouvrir();
    e.presser("y");
    e.presser(Key::Tab);
    e.presser(Key::Tab);
    e.presser(" ");
    assert_eq!(e.noms_de_la_barre(), ["y", "b"]);
    assert!(e.demandes().is_empty());
    assert_eq!(e.disque(), disque);
    // Retiré d'une autre fenêtre : la boîte se ferme, et le dit.
    ouvrir();
    let retirer = GesteDeFavori::Retirer(e.dossier("a").into());
    reglages::changer(Changement::Favoris(retirer));
    e.tourner();
    assert_eq!(e.genre_de_boite(), GenreBoite::Aucune);
    assert_eq!(e.avis(), "Ce favori n'est plus dans la barre.");
}
