//! Le thème, suivi par toutes les fenêtres (R2824, R2825).

use recif_core::reglages::{Changement, ChoixDuTheme};
use recif_sys::chrome::{BarreDeTitre, Habit};
use recif_ui::Balise;
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::{ComponentHandle, PhysicalSize, Rgb8Pixel};

use super::session::{Banc, DERNIERE};
use super::*;
use crate::exterieur::Fictif;
use crate::incidents::boucle_d_essai;
use crate::theme::windows_a_change;

/// Le boîtier (`Balise.boitier`), au coin haut gauche de chaque fenêtre.
const SOMBRE: (u8, u8, u8) = (0x16, 0x17, 0x1A);
const CLAIR: (u8, u8, u8) = (0xF1, 0xF2, 0xF4);

fn fictif() -> Rc<Fictif> {
    exterieur::avec(Exterieur::fictif).unwrap()
}

/// Le thème de chaque fenêtre, vrai pour le sombre, dans l'ordre de leur naissance ; cachées comprises.
fn themes(b: &Banc) -> Vec<bool> {
    b.vie(|vie| {
        let fenetres = vie.fenetres.iter();
        fenetres
            .map(|f| f.ui.global::<Balise>().get_sombre())
            .collect()
    })
}

/// Windows passe au clair ou au sombre : chaque fenêtre l'apprend, plusieurs fois.
fn windows_passe(clair: bool) {
    fictif().applis_en_clair.set(clair);
    for _ in 0..10 {
        windows_a_change(clair);
    }
}

/// Une fenêtre qui se dessine en mémoire, comme la vraie : seulement ce qui change.
pub(super) struct Toile {
    fenetre: Rc<MinimalSoftwareWindow>,
    large: usize,
    image: Vec<Rgb8Pixel>,
}

const TAILLE: (u32, u32) = (900, 600);

impl Toile {
    /// Celle de la dernière fenêtre ouverte, à cette taille.
    pub(super) fn derniere((large, haut): (u32, u32)) -> Self {
        let fenetre = DERNIERE.take().unwrap();
        fenetre.set_size(PhysicalSize::new(large, haut));
        Self {
            fenetre,
            large: large as usize,
            image: vec![Rgb8Pixel::default(); (large * haut) as usize],
        }
    }

    /// Dessine ce qui a changé ; la part de la fenêtre refaite, `None` si rien ne l'a demandé.
    pub(super) fn dessiner(&mut self) -> Option<f32> {
        let mut refait = None;
        self.fenetre.draw_if_needed(|moteur| {
            moteur.set_repaint_buffer_type(RepaintBufferType::ReusedBuffer);
            let zones = moteur.render(&mut self.image, self.large);
            let aire: u32 = zones.iter().map(|(_, t)| t.width * t.height).sum();
            refait = Some(aire as f32 / self.image.len() as f32);
        });
        refait
    }

    fn coin(&self) -> (u8, u8, u8) {
        let p = self.image[1 + self.large];
        (p.r, p.g, p.b)
    }
}

#[test]
fn comme_windows_suit_windows() {
    let _boucle = boucle_d_essai::tenir();
    let b = Banc::vide();
    b.ouvrir(Some("a"));
    assert_eq!(themes(&b), [true]);
    windows_passe(true);
    assert_eq!(themes(&b), [false]);
    windows_passe(false);
    assert_eq!(themes(&b), [true]);
}

#[test]
fn un_choix_ferme_ignore_windows() {
    let _boucle = boucle_d_essai::tenir();
    let b = Banc::vide();
    b.ouvrir(Some("a"));
    reglages::changer(Changement::Theme(ChoixDuTheme::Clair));
    assert_eq!(themes(&b), [false], "tout de suite");
    windows_passe(true);
    windows_passe(false);
    assert_eq!(themes(&b), [false]);
    reglages::changer(Changement::Theme(ChoixDuTheme::Sombre));
    windows_passe(true);
    assert_eq!(themes(&b), [true]);
    // Rendu à Windows, il est celui du moment.
    reglages::changer(Changement::Theme(ChoixDuTheme::CommeWindows));
    assert_eq!(themes(&b), [false]);
}

#[test]
fn dix_annonces_un_seul_changement() {
    let _boucle = boucle_d_essai::tenir();
    let b = Banc::vide();
    b.ouvrir(Some("a"));
    let mut toile = Toile::derniere(TAILLE);
    b.vivre(Duration::from_secs(1));
    // Ce que la première image a mis en route finit.
    while toile.dessiner().is_some() {
        b.vivre(Duration::from_secs(1));
    }
    assert_eq!(toile.coin(), SOMBRE);
    // Windows change dix fois son accent, le thème reste.
    for _ in 0..10 {
        windows_passe(false);
        b.passer(Duration::from_millis(20));
        assert_eq!(toile.dessiner(), None, "rien ne se repeint");
    }
    windows_passe(true);
    b.passer(Duration::from_millis(1));
    assert!(toile.dessiner().unwrap() > 0.95, "tout se repeint");
    let claire = toile.image.clone();
    assert_eq!(toile.coin(), CLAIR);
    // Au tour suivant, Slint revoit ce qui aurait pu se fondre ; après, plus rien, ni quand les fondus reviennent.
    for tour in 0..30 {
        windows_passe(true);
        b.passer(Duration::from_millis(10));
        let refait = toile.dessiner();
        assert!(tour == 0 || refait.is_none(), "tour {tour} : {refait:?}");
        assert!(claire == toile.image, "aucune image entre les deux thèmes");
    }
}

#[test]
fn trois_fenetres_et_la_reserve() {
    let _boucle = boucle_d_essai::tenir();
    let b = Banc::vide();
    for nom in ["a", "b", "c"] {
        b.ouvrir(Some(nom));
        b.naitre();
    }
    b.vie(|vie| vie.preparer_en_fond(Instant::now()));
    assert_eq!((b.montrees().len(), themes(&b)), (3, vec![true; 4]));
    let montrees = b.montrees();
    // Leur première image, réserve comprise.
    b.passer(Duration::from_millis(1));
    windows_passe(true);
    assert_eq!(themes(&b), [false; 4], "toutes dans le même tour");
    reglages::changer(Changement::Theme(ChoixDuTheme::Sombre));
    assert_eq!(themes(&b), [true; 4]);
    b.passer(Duration::from_millis(1));
    assert_eq!(b.montrees(), montrees, "la réserve ne se montre pas");
}

#[test]
fn une_fenetre_nait_dans_son_theme() {
    let _boucle = boucle_d_essai::tenir();
    let b = Banc::vide();
    fictif().applis_en_clair.set(true);
    b.ouvrir(Some("a"));
    let mut toile = Toile::derniere(TAILLE);
    toile.dessiner();
    assert_eq!(toile.coin(), CLAIR, "dès la première image");
    // Windows a changé sans que rien ne l'annonce : la suivante le relit, et les autres avec elle.
    fictif().applis_en_clair.set(false);
    b.ouvrir(Some("b"));
    b.naitre();
    assert_eq!(themes(&b), [true, true]);
    let mut toile = Toile::derniere(TAILLE);
    toile.dessiner();
    assert_eq!(toile.coin(), SOMBRE);
}

#[test]
fn rouverte_une_fenetre_relit_le_theme_de_windows() {
    let _boucle = boucle_d_essai::tenir();
    let b = Banc::vide();
    b.ouvrir(Some("a"));
    b.vivre(Duration::ZERO);
    b.fermer(b.montrees()[0]);
    fictif().applis_en_clair.set(true);
    b.ouvrir(Some("a"));
    assert_eq!((b.montrees().len(), themes(&b)), (1, vec![false]));
}

/// Le cadre de chaque fenêtre, dans l'ordre de leur naissance.
fn cadres(b: &Banc) -> Vec<Rc<BarreDeTitre>> {
    b.vie(|vie| vie.fenetres.iter().map(|f| Rc::clone(&f.barre)).collect())
}

/// De l'annonce que reçoit la procédure d'une fenêtre jusqu'aux cadres et aux menus de Windows.
#[test]
fn l_annonce_d_une_fenetre_change_tout() {
    let boucle = boucle_d_essai::tenir();
    let b = Banc::vide();
    b.ouvrir(Some("a"));
    b.ouvrir(Some("b"));
    b.naitre();
    let dits = |sombre, fond| {
        let habits = cadres(&b).iter().map(|c| c.habit()).collect::<Vec<_>>();
        assert_eq!(habits, [Some(Habit { sombre, fond }); 2]);
        assert_eq!(fictif().menus_sombres.get(), Some(sombre));
        assert_eq!(themes(&b), [sombre; 2]);
    };
    dits(true, 0x16_171A);
    fictif().applis_en_clair.set(true);
    cadres(&b)[1].feindre_un_changement_de_mode();
    dits(true, 0x16_171A); // rien depuis la procédure de fenêtre
    boucle.try_iter().for_each(|travail| travail());
    dits(false, 0xF1_F2F4);
}

/// Windows change deux fois de suite, et une fenêtre naît entre l'annonce du premier et son tour.
#[test]
fn une_annonce_en_retard_ne_rend_pas_l_ancien_theme() {
    let boucle = boucle_d_essai::tenir();
    let b = Banc::vide();
    b.ouvrir(Some("a"));
    fictif().applis_en_clair.set(true);
    cadres(&b)[0].feindre_un_changement_de_mode();
    fictif().applis_en_clair.set(false);
    b.ouvrir(Some("b"));
    b.naitre();
    boucle.try_iter().for_each(|travail| travail());
    assert_eq!(themes(&b), [true, true]);
}

#[test]
fn rouverte_avec_une_image_d_avant_elle_se_voile() {
    let _boucle = boucle_d_essai::tenir();
    let b = Banc::vide();
    b.ouvrir(Some("a"));
    b.vivre(Duration::ZERO);
    let cadre = Rc::clone(&cadres(&b)[0]);
    for vieille in [false, true] {
        cadre.feindre_une_peinture();
        b.fermer(b.montrees()[0]);
        if vieille {
            cadre.feindre_une_image_d_avant();
        }
        b.ouvrir(Some("a"));
        assert!(Rc::ptr_eq(&cadre, &cadres(&b)[0]), "la même");
        assert_eq!(cadre.est_voilee(), vieille);
    }
}

/// Trois fenêtres en plein écran, de l'annonce de Windows à la dernière repeinte : à lancer seul et à la main, en
/// `--release`.
#[test]
#[ignore = "une mesure"]
fn combien_coute_un_changement_de_theme() {
    let _boucle = boucle_d_essai::tenir();
    let b = Banc::vide();
    let mut toiles = Vec::new();
    for nom in ["a", "b", "c"] {
        b.ouvrir(Some(nom));
        b.naitre();
        toiles.push(Toile::derniere((1920, 1030)));
    }
    for clair in [true, false, true, false, true, false] {
        b.passer(Duration::from_millis(1));
        for toile in &mut toiles {
            toile.dessiner();
        }
        let debut = Instant::now();
        windows_passe(clair);
        b.passer(Duration::from_millis(1));
        let pose = debut.elapsed();
        for toile in &mut toiles {
            assert!(toile.dessiner().unwrap() > 0.95);
        }
        eprintln!("posé en {pose:.1?}, repeint en {:.1?}", debut.elapsed());
    }
}
