//! La vue en grand dans le pilote (R286) : le contenu se relit une fois à la taille de la fenêtre,
//! une fois au retour, sans s'étirer en attendant (R380) ; elle se voit panneau fermé, et rien ne
//! tourne une fois tout fermé (R296).

use std::rc::Rc;

use recif_core::apercu::cadrage::{Placement, Vue};

use super::*;
use crate::apercu::modele;

const GRANDE: (u32, u32) = (6000, 4000);

/// La lecture du contenu dans la vue en grand du banc.
const DANS_LA_VUE: Quoi = Quoi::Contenu {
    cadre: CadreDeLecture {
        voulu: (1800, 1000),
        au_moins: CADRE,
    },
    echelle: Echelle::new(1.0),
};

/// Le banc d'images de `taille` pixels réels, dont `sujet` est lu et montré.
fn banc_sur(taille: (u32, u32), sujet: &Sujet) -> Banc {
    let mut b = Banc::new(move |_| Conduite::Image(taille));
    b.montrer(sujet);
    finir(&mut b);
    b
}

/// Laisse finir la prochaine lecture, montrée, et rend sa demande.
fn finir(b: &mut Banc) -> DemandeApercu {
    let lecture = b.debut();
    lecture.lacher();
    let reponse = b.reponse();
    assert!(b.apercu.recevoir(reponse));
    lecture.demande
}

fn place(b: &Banc) -> Placement {
    modele::cadrage(b.apercu.etat()).place_image
}

#[test]
fn en_grand_relit_une_fois_et_une_fois_au_retour() {
    let mut b = banc_sur(GRANDE, &photo("a.jpg"));
    b.apercu.ouvrir_en_grand();
    assert!(b.apercu.en_grand());
    // Slint pose la vue, et annonce son média : rien de plus ne part.
    b.apercu.zone(EN_GRAND.0, EN_GRAND.1);
    // En attendant, l'image du panneau, au milieu, un pixel décodé par pixel de l'écran.
    assert_eq!(
        place(&b),
        Placement {
            x: 600.0,
            y: 300.0,
            largeur: 600.0,
            hauteur: 400.0
        }
    );
    assert_eq!(finir(&mut b).quoi, DANS_LA_VUE);
    assert_eq!(b.apercu.etat().image(), Some((GRANDE, (1500, 1000))));
    assert_eq!((place(&b).largeur, place(&b).hauteur), (1500.0, 1000.0));
    assert!(b.apercu.attentes().is_empty());
    assert_eq!(b.releve().len(), 2, "le panneau, puis la vue");

    b.apercu.fermer_en_grand();
    b.apercu.zone(600.0, 478.0);
    assert!(!b.apercu.en_grand());
    assert_eq!(finir(&mut b).quoi, contenu(CADRE));
    assert_eq!(b.apercu.etat().image(), Some((GRANDE, (600, 400))));
    assert!(b.apercu.attentes().is_empty());
    assert_eq!(b.releve().len(), 3, "et une au retour");
}

#[test]
fn petite_image_en_grand_ne_se_relit_pas() {
    let mut b = banc_sur((300, 200), &photo("petite.png"));
    b.apercu.ouvrir_en_grand();
    assert_eq!((place(&b).x, place(&b).largeur), (750.0, 300.0));
    b.apercu.fermer_en_grand();
    assert!(b.apercu.attentes().is_empty());
    assert_eq!(b.releve().len(), 1);
}

#[test]
fn voisin_en_grand_lu_une_fois_pour_la_vue() {
    let mut b = banc_sur(GRANDE, &photo("a.jpg"));
    b.apercu.ouvrir_en_grand();
    finir(&mut b);
    b.montrer(&photo("b.jpg"));
    let demande = finir(&mut b);
    assert_eq!(demande.chemin, chemin(&photo("b.jpg")));
    assert_eq!(demande.quoi, DANS_LA_VUE);
    assert!(b.apercu.attentes().is_empty());
    assert_eq!(b.releve().len(), 3);
}

#[test]
fn chaque_vue_s_ouvre_a_l_ajuste_et_se_zoome() {
    let mut b = banc_sur(GRANDE, &photo("a.jpg"));
    b.apercu.molette(10.0, (300.0, 200.0));
    finir(&mut b);
    b.apercu.ouvrir_en_grand();
    assert_eq!(b.apercu.etat().vue_image, Vue::default());
    assert!(b.apercu.etat().region.is_none());
    finir(&mut b);
    assert!(b.apercu.attentes().is_empty(), "aucune région à l'ajusté");
    // Six crans au milieu de la vue : sa région, à ses pixels.
    b.apercu.molette(6.0, (900.0, 500.0));
    let Quoi::Region { sortie, .. } = finir(&mut b).quoi else {
        panic!("une région était attendue");
    };
    assert!(
        sortie.0.abs_diff(1800) <= 2 && sortie.1.abs_diff(1000) <= 2,
        "{sortie:?}"
    );
    b.apercu.fermer_en_grand();
    assert_eq!(b.apercu.etat().vue_image, Vue::default());
    assert_eq!(finir(&mut b).quoi, contenu(CADRE));
}

#[test]
fn gif_en_grand_bouge_panneau_ferme_et_s_arrete_a_la_fermeture() {
    let ms = Duration::from_millis;
    horloge::poser(Rc::new(Duration::default));
    let mut b = Banc::new(|_| Conduite::Animation(12, 80));
    b.apercu.voir(Visibilite::Ferme);
    b.montrer(&gif("a.gif"));
    // Panneau fermé : la vue s'ouvre, puis l'aperçu se voit, une seule lecture.
    b.apercu.ouvrir_en_grand();
    b.apercu.voir(Visibilite::Vu);
    let Quoi::Contenu { cadre, .. } = finir(&mut b).quoi else {
        panic!("le contenu était attendu");
    };
    // Son média du panneau, plus haut que celui d'une photo : il a moins d'infos.
    assert_eq!(cadre.voulu, (1800, 1000));
    assert!(cadre.au_moins.0 == CADRE.0 && cadre.au_moins.1 > CADRE.1);
    assert_eq!(b.apercu.avancer_animation(ms(90)), Some(ms(70)));
    // Fermée, plus rien ne se voit : aucun tir, aucune lecture.
    b.apercu.voir(Visibilite::Ferme);
    b.apercu.fermer_en_grand();
    assert_eq!(b.apercu.avancer_animation(ms(200)), None);
    assert!(b.apercu.attentes().is_empty());
    assert_eq!(b.releve().len(), 1);
}

#[test]
fn animation_reduite_en_grand_se_pose_a_ses_pixels_sans_se_relire() {
    // 800 × 600, réduite à 400 × 300 pour tenir d'avance en mémoire : au milieu, jamais étirée.
    let mut b = Banc::new(|_| Conduite::Retenue);
    b.montrer(&gif("a.gif"));
    finir(&mut b);
    b.apercu.ouvrir_en_grand();
    let image = SharedPixelBuffer::clone_from_slice(&vec![9; 400 * 300 * 4], 400, 300);
    b.apercu.etat.lu = Some(Ok(Lu::Animation {
        images: vec![image.clone(), image],
        delais_ms: vec![80; 2],
        taille_reelle: (800, 600),
        voulue: (800, 600),
        complete: true,
        suite: None,
    }));
    assert_eq!(
        place(&b),
        Placement {
            x: 700.0,
            y: 350.0,
            largeur: 400.0,
            hauteur: 300.0
        }
    );
    // La fenêtre s'élargit sans changer la taille voulue : elle ne se relit pas.
    b.apercu.carte(Some(carte(CADRE)), (1900.0, 1000.0), 1.0);
    assert!(b.apercu.attentes().is_empty());
    assert_eq!(b.releve().len(), 1);
}

type Taille = (u32, u32);

/// Des images dont un côté s'arrondit au décodage : leur taille, l'échelle, et la taille lue pour
/// le média de 1792 × 974 d'une fenêtre de 1920 × 1030.
const ETROITES: [(Taille, f32, Taille); 4] = [
    ((1080, 8000), 1.0, (131, 974)),
    ((800, 12000), 1.5, (97, 1461)),
    ((1080, 2400), 1.5, (657, 1461)),
    ((12000, 800), 1.0, (1792, 119)),
];

/// `place` en pixels de l'écran.
fn en_pixels(place: Placement, echelle: f32) -> (f32, f32) {
    (place.largeur * echelle, place.hauteur * echelle)
}

#[test]
fn image_etroite_posee_pixel_pour_pixel() {
    let mut ecarts = Vec::new();
    for (taille, echelle, lue) in ETROITES {
        let mut b = Banc::new(move |_| Conduite::Image(taille));
        b.apercu.carte(Some(carte(CADRE)), (1792.0, 974.0), echelle);
        b.montrer(&photo("a.jpg"));
        finir(&mut b);
        let dans_le_panneau = b.apercu.etat().image().unwrap().1;
        let mut verifier = |b: &Banc, lue: (u32, u32), vue: &str| {
            let (l, h) = en_pixels(place(b), echelle);
            if (l - lue.0 as f32).abs() > 0.01 || (h - lue.1 as f32).abs() > 0.01 {
                ecarts.push(format!(
                    "{taille:?} à {echelle}, {vue} : {lue:?} lus, {l} × {h} posés"
                ));
            }
        };
        verifier(&b, dans_le_panneau, "le panneau");
        b.apercu.ouvrir_en_grand();
        finir(&mut b);
        assert_eq!(b.apercu.etat().image(), Some((taille, lue)));
        verifier(&b, lue, "en grand");
    }
    assert!(ecarts.is_empty(), "{ecarts:#?}");
}

#[test]
fn gif_etroit_reduit_reste_a_ses_pixels() {
    // 1080 × 8000, voulu à 131 × 974, réduit à 65 × 487 pour tenir d'avance en mémoire.
    let mut b = Banc::new(|_| Conduite::Retenue);
    b.apercu.carte(Some(carte(CADRE)), (1792.0, 974.0), 1.0);
    b.montrer(&gif("a.gif"));
    finir(&mut b);
    b.apercu.ouvrir_en_grand();
    let image = SharedPixelBuffer::clone_from_slice(&vec![9; 65 * 487 * 4], 65, 487);
    b.apercu.etat.lu = Some(Ok(Lu::Animation {
        images: vec![image.clone(), image],
        delais_ms: vec![80; 2],
        taille_reelle: (1080, 8000),
        voulue: (131, 974),
        complete: true,
        suite: None,
    }));
    assert_eq!(en_pixels(place(&b), 1.0), (65.0, 487.0));
}

#[test]
fn dessin_reduit_en_grand_ne_se_redessine_qu_a_une_autre_taille() {
    // Seize calques emboîtés : 1 800 × 900 voulus, dessinés plus petits (R379).
    let mut b = Banc::new(|_| Conduite::Retenue);
    b.montrer(&Sujet::Fichier {
        element: element("calques.svg", false),
        genre: Genre::Vectoriel,
    });
    finir(&mut b);
    b.apercu.ouvrir_en_grand();
    b.apercu.etat.lu = Some(Ok(Lu::Image {
        image: SharedPixelBuffer::new(900, 450),
        taille_reelle: (100, 50),
        voulue: (1800, 900),
        decodee: (900, 450),
    }));
    // La fenêtre s'allonge : le dessin y garde la même largeur.
    b.apercu.carte(Some(carte(CADRE)), (1800.0, 1100.0), 1.0);
    assert!(b.apercu.attentes().is_empty(), "la même taille voulue");
    b.apercu.carte(Some(carte(CADRE)), (1700.0, 1100.0), 1.0);
    assert!(!b.apercu.attentes().is_empty(), "une autre");
}
