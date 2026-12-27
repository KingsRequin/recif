//! La boîte d'une page, sa confirmation et ce qui les ouvre, par de vraies touches.

use super::*;

impl Essai {
    /// La fenêtre a le clavier, comme quand on y travaille.
    fn activer(&self) {
        (self.ui.window()).dispatch_event(WindowEvent::WindowActiveChanged(true));
    }
}

/// Tab va du nom aux boutons, les flèches choisissent, Entrée crée.
#[test]
fn la_boite_se_remplit_au_clavier() {
    let e = Essai::neuf();
    e.activer();
    e.nouvelle();
    let (picto, couleur) = (e.edition().get_picto(), e.edition().get_couleur());
    for lettre in ["L", "u"] {
        e.presser(lettre);
    }
    assert_eq!(e.edition().get_nom(), "Lu");
    e.presser(Key::Tab);
    e.presser(Key::RightArrow);
    e.presser(Key::DownArrow);
    assert_eq!(e.edition().get_picto(), picto + 13);
    e.presser(Key::DownArrow);
    assert_eq!(
        e.edition().get_picto(),
        picto + 13,
        "deux rangées seulement"
    );
    e.presser(Key::End);
    e.presser(Key::RightArrow);
    assert_eq!(e.edition().get_picto(), 23);
    e.presser(Key::Tab);
    e.presser(Key::RightArrow);
    assert_eq!(e.edition().get_couleur(), couleur + 1);
    e.presser(Key::Home);
    assert_eq!(e.edition().get_couleur(), 0);
    // « Annuler », « Créer », puis de nouveau le nom, tout choisi.
    for _ in 0..3 {
        e.presser(Key::Tab);
    }
    e.presser("N");
    assert_eq!(e.edition().get_nom(), "N");
    e.presser(Key::Return);
    assert_eq!(
        e.toutes()[2],
        ("N".into(), Picto::TOUS[23], Couleur::TOUS[0], 0)
    );
    // Fermée, la liste a le clavier.
    e.choisir(&[DOSSIER]);
    e.presser(Key::RightArrow);
    assert_eq!(chemins_choisis(e.numero), [e.banc.chemin(FICHES[1])]);
    // Échap, d'un champ comme d'une grille, ne crée rien ; Entrée sur « Annuler » non plus.
    for gestes in [
        &[Key::Escape][..],
        &[Key::Tab, Key::Escape],
        &[Key::Tab, Key::Tab, Key::Tab, Key::Return],
    ] {
        e.nouvelle();
        e.presser("X");
        for &touche in gestes {
            e.presser(touche);
        }
        assert_eq!(e.boite(), GenreBoite::Aucune, "{gestes:?}");
        assert_eq!(e.noms_des_pages().len(), 3);
    }
}

/// Refusé depuis une grille ou un bouton, le nom reprend le clavier.
#[test]
fn un_nom_refuse_reprend_le_clavier() {
    let e = Essai::neuf();
    e.activer();
    for tabs in [1, 2, 4] {
        e.nouvelle();
        // Le second refus, le même, le lui rend aussi.
        for _ in 0..2 {
            for _ in 0..tabs {
                e.presser(Key::Tab);
            }
            e.presser(Key::Return);
            assert_eq!(e.edition().get_erreur(), "Donnez un nom à la page.");
        }
        e.presser("X");
        assert_eq!(e.edition().get_nom(), "X", "{tabs} Tab");
        e.presser(Key::Escape);
        assert_eq!(e.boite(), GenreBoite::Aucune);
    }
    // Refusé depuis le champ, ce qui est tapé se continue.
    e.nouvelle();
    for lettre in ["J", "e", "u", "x"] {
        e.presser(lettre);
    }
    e.presser(Key::Return);
    e.presser("!");
    assert_eq!(e.edition().get_nom(), "Jeux!");
}

/// Entrée, tenue sur « Supprimer la page », ouvre la confirmation et n'y répond pas.
#[test]
fn une_touche_tenue_ne_repond_pas_a_la_confirmation() {
    let e = Essai::neuf();
    e.activer();
    e.creee("Une");
    e.menu_de_la_page(2);
    e.presser(Key::End);
    e.tenir(Key::Return);
    assert_eq!(e.boite(), GenreBoite::Confirmation);
    e.banc.laisser_lire(&e.ui);
    e.presser(Key::RightArrow);
    e.presser(Key::Return);
    assert_eq!(e.noms_des_pages(), ["Projets", "Jeux"]);
}

/// Le menu qui se ferme ne reprend pas le clavier à la boîte qu'il a ouverte.
#[test]
fn ouverte_d_un_menu_la_boite_a_le_clavier() {
    let e = Essai::neuf();
    e.activer();
    e.creee("Une");
    let choisir_au_clavier = |crans: usize| {
        e.menu_de_la_page(2);
        for _ in 0..crans {
            e.presser(Key::DownArrow);
        }
        e.presser(Key::Return);
    };
    choisir_au_clavier(3);
    assert_eq!(e.boite(), GenreBoite::Page);
    e.presser("X");
    assert_eq!(
        e.edition().get_nom(),
        "X",
        "le nom, tout choisi, se remplace"
    );
    e.presser(Key::Return);
    assert_eq!(e.noms_des_pages(), ["Projets", "Jeux", "X"]);
    choisir_au_clavier(4);
    assert_eq!(e.boite(), GenreBoite::Confirmation);
    e.banc.laisser_lire(&e.ui);
    e.presser(Key::RightArrow);
    e.presser(Key::Return);
    assert_eq!(e.noms_des_pages(), ["Projets", "Jeux"]);
}

/// Dans le sous-menu, « Nouvelle page… » vient après la dernière page.
#[test]
fn nouvelle_page_est_au_bout_du_sous_menu() {
    let e = Essai::neuf();
    e.activer();
    e.geste(|p| p.invoke_menu_ligne(UN, DOSSIER, 10.0, 10.0, false));
    let lignes = e.ui.get_menu_actions();
    let rang = lignes
        .iter()
        .position(|l| l.sous_menu == recif_ui::SousMenuUi::Pages)
        .unwrap() as i32;
    for _ in 0..lignes.row_count() {
        if e.ui.get_menu_actions_curseur() != rang {
            e.presser(Key::DownArrow);
        }
    }
    e.presser(Key::RightArrow);
    e.presser(Key::End);
    e.presser(Key::Return);
    assert_eq!(e.boite(), GenreBoite::Page);
    assert_eq!(e.edition().get_annonce(), "Avec 1 élément.");
}
