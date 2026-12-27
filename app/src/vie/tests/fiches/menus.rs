//! Le pointeur et le clavier dans un même menu : une seule ligne s'allume, et c'est elle qu'Entrée choisit.

use slint::platform::PointerEventButton;
use slint::{LogicalPosition, Model};

use super::*;

/// Le coin du menu du clic droit, où `clic_droit` met le pointeur.
const COIN: f32 = 10.0;
/// La marge d'un menu, la hauteur d'une ligne et celle d'un séparateur.
const MARGE: f32 = 7.0;
const LIGNE: f32 = 30.0;
const TRAIT: f32 = 11.0;

impl Essai {
    fn pointer(&self, x: f32, y: f32) {
        let position = LogicalPosition::new(x, y);
        // Le premier mouvement entre dans la ligne, le second y bouge.
        for _ in 0..2 {
            let evenement = WindowEvent::PointerMoved { position };
            self.ui.window().dispatch_event(evenement);
            self.tourner();
        }
    }

    fn curseur(&self) -> i32 {
        self.ui.get_menu_actions_curseur()
    }

    /// Le menu du clic droit sur une fiche, dont le sous-menu s'ouvre à la souris. Le rang de la ligne qui
    /// l'ouvre, et l'ordonnée de son milieu.
    fn ouvrir_les_pages(&self) -> (i32, f32) {
        self.clic_droit(DOSSIER);
        let lignes = Vec::from_iter(self.ui.get_menu_actions().iter());
        let rang = lignes
            .iter()
            .position(|l| l.sous_menu == recif_ui::SousMenuUi::Pages)
            .unwrap();
        let hauteurs = (lignes[..rang].iter()).map(|l| if l.separateur { TRAIT } else { LIGNE });
        let milieu = COIN + MARGE + hauteurs.sum::<f32>() + LIGNE / 2.0;
        let position = LogicalPosition::new(COIN + 50.0, milieu);
        let button = PointerEventButton::Left;
        self.pointer(position.x, position.y);
        for evenement in [
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ] {
            self.ui.window().dispatch_event(evenement);
        }
        self.tourner();
        assert_eq!(self.curseur(), -1, "le clavier n'a pas servi");
        (rang as i32, milieu)
    }
}

/// ← et Échap ferment le sous-menu ouvert à la souris : le curseur est sur la ligne qui l'avait ouvert.
#[test]
fn sortir_du_sous_menu_met_le_curseur_sur_sa_ligne() {
    let e = Essai::neuf();
    for sortir in [Key::LeftArrow, Key::Escape] {
        let (rang, _) = e.ouvrir_les_pages();
        e.presser(sortir);
        assert_eq!(e.curseur(), rang, "{sortir:?}");
        e.presser(Key::Escape);
    }
}

/// Resté ouvert, le sous-menu garderait sa ligne allumée, et les flèches.
#[test]
fn debut_et_fin_ferment_le_sous_menu_ouvert_a_la_souris() {
    let e = Essai::neuf();
    for (touche, puis) in [(Key::Home, Key::DownArrow), (Key::End, Key::UpArrow)] {
        e.ouvrir_les_pages();
        let bout = match touche {
            Key::Home => 0,
            _ => e.ui.get_menu_actions().row_count() as i32 - 1,
        };
        e.presser(touche);
        assert_eq!(e.curseur(), bout, "{touche:?}");
        e.presser(puis);
        assert_eq!((e.curseur() - bout).abs(), 1, "{touche:?}");
        e.presser(Key::Escape);
        let ouvert = e.ui.get_menu_genre() != recif_ui::GenreMenuUi::Aucun;
        assert!(!ouvert, "{touche:?} : le sous-menu était encore ouvert");
    }
}

#[test]
fn le_clavier_entre_dans_le_sous_menu_a_la_page_survolee() {
    let e = Essai::neuf();
    for entrer in [Key::Return, Key::RightArrow] {
        let (_, milieu) = e.ouvrir_les_pages();
        // La deuxième page, Jeux.
        e.pointer(COIN + 380.0, milieu + LIGNE);
        e.presser(entrer);
        assert!(e.jeux().is_empty(), "{entrer:?} ne fait qu'y entrer");
        e.presser(Key::Return);
        assert_eq!(e.jeux(), [e.banc.chemin(FICHES[0])], "{entrer:?}");
        assert_eq!(e.fiches(), FICHES);
        e.remettre();
    }
}

/// Le tri et les options d'affichage : le pointeur qui bouge emmène le curseur du clavier.
#[test]
fn le_pointeur_emmene_le_curseur_des_options() {
    let e = Essai::neuf();
    e.choisir(&[FICHIER]);
    e.action(Action::OuvrirEmplacement);
    e.texte("5", true, true);
    let bouton = e.ui.invoke_vue_de_la_liste(UN);
    e.geste(|p| p.invoke_ouvrir_tri(UN));
    e.presser(Key::DownArrow);
    assert_eq!(e.curseur(), 0);
    let ligne = |rang: f32| bouton.tri_bas + MARGE + LIGNE * (rang + 0.5);
    e.pointer(bouton.tri_x + 50.0, ligne(2.0));
    assert_eq!(e.curseur(), 2);
    e.presser(Key::UpArrow);
    assert_eq!(e.curseur(), 1, "le clavier repart de là");
    e.presser(Key::Escape);

    let (droite, haut) = (600.0, 700.0);
    e.geste(|p| p.invoke_ouvrir_options(UN, droite, haut));
    let derniere = e.ui.get_menu_options().row_count() as i32 - 1;
    e.presser(Key::DownArrow);
    assert_eq!(e.curseur(), 0);
    // Le menu est à 6 px au-dessus du bouton ; les segments sont en tête.
    let bas = haut - 6.0 - MARGE - LIGNE / 2.0;
    e.pointer(droite - 50.0, bas);
    assert_eq!(e.curseur(), derniere);
    let options = derniere - 1;
    e.pointer(droite - 50.0, bas - LIGNE);
    assert_eq!(e.curseur(), options);
}
