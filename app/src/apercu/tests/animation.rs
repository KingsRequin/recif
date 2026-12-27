//! Les GIF animés dans le pilote (R267) : l'image montrée suit l'horloge de l'aperçu (R297)
//! depuis la réception, le tir ne se réarme que tant que l'aperçu se voit (R296), et une
//! animation se relit pour un autre cadre sans se zoomer ; puis ce qu'en montre le panneau. Ceux qui se
//! composent au fil de l'eau sont dans `au_fil.rs`.

mod au_fil;

use std::rc::Rc;

use recif_core::apercu::cadrage::Vue;
use recif_ui::GenreVue;

use super::*;
use crate::apercu::animation::{Defilement, Suite};
use crate::apercu::modele::{self, ANIMATION_TROP_LOURDE};
use crate::exterieur::{self, Exterieur, Fictif};
use crate::pixels::Pixels;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// Pose sur ce fil une horloge de l'aperçu arrêtée à `n` ms.
fn horloge_a(n: u64) {
    horloge::poser(Rc::new(move || ms(n)));
}

/// Montre `sujet` et remet à l'aperçu la réponse de sa lecture.
fn lue(b: &mut Banc, sujet: &Sujet) {
    b.montrer(sujet);
    let lecture = b.debut();
    lecture.lacher();
    let reponse = b.reponse();
    assert!(b.apercu.recevoir(reponse));
}

/// Le rang de l'image posée, que l'on reconnaît à son premier octet.
fn rang_pose(b: &Banc) -> u8 {
    let (_, trame) = b.apercu.etat().animation().expect("une animation");
    trame.as_bytes()[0]
}

#[test]
fn animation_suit_l_horloge_donnee() {
    let mut b = Banc::new(|d| match d.genre {
        Genre::Animation => Conduite::Animation(12, 80),
        _ => Conduite::Retenue,
    });
    horloge_a(1000);
    lue(&mut b, &gif("a.gif"));
    assert_eq!(
        b.apercu.etat().defilement,
        Some(Defilement {
            debut: ms(1000),
            rang: 0
        })
    );
    // 80 ms après sa réception : l'image 1, pour 80 ms.
    assert_eq!(b.apercu.avancer_animation(ms(1080)), Some(ms(80)));
    assert_eq!(rang_pose(&b), 1);
    // Un saut d'horloge tombe sur la bonne image : 960 ms, un tour entier, puis le début.
    assert_eq!(b.apercu.avancer_animation(ms(1960)), Some(ms(80)));
    assert_eq!(rang_pose(&b), 0);
    assert_eq!(b.apercu.avancer_animation(ms(2000)), Some(ms(40)));
    // Le cadrage montre l'image posée ; la vue garde la première, et ne change pas.
    let vue = modele::vue(b.apercu.etat());
    assert_eq!(vue.genre, GenreVue::Animation);
    assert!(vue.message.is_empty());
    b.apercu.avancer_animation(ms(1160));
    assert_eq!(rang_pose(&b), 2);
    assert_eq!(modele::vue(b.apercu.etat()), vue);
    let Some(Ok(Lu::Animation { images, .. })) = &b.apercu.etat().lu else {
        panic!("une animation");
    };
    assert_eq!(
        modele::cadrage(b.apercu.etat()).trame,
        Some(Pixels::from(images[2].clone()))
    );
    // Au sujet suivant, plus de tir.
    lue(&mut b, &photo("b.jpg"));
    assert_eq!(b.apercu.avancer_animation(ms(2100)), None);
    assert_eq!(b.apercu.etat().defilement, None);
    assert_eq!(modele::cadrage(b.apercu.etat()).trame, None);
}

#[test]
fn animation_sans_tir_quand_l_apercu_n_est_pas_visible() {
    let mut b = Banc::new(|_| Conduite::Animation(12, 80));
    horloge_a(0);
    lue(&mut b, &gif("a.gif"));
    assert_eq!(b.apercu.avancer_animation(ms(10)), Some(ms(70)));
    // Caché : aucun tir, et l'animation est oubliée.
    b.apercu.voir(Visibilite::Ferme);
    assert_eq!(b.apercu.avancer_animation(ms(100)), None);
    assert!(b.apercu.etat().lu.is_none());
    // Revenu : sa lecture repart ; le tir attend sa réponse, puis l'animation recommence à
    // l'heure de sa réception.
    b.apercu.voir(Visibilite::Vu);
    let lecture = b.debut();
    assert_eq!(lecture.demande.chemin, chemin(&gif("a.gif")));
    assert_eq!(b.apercu.avancer_animation(ms(200)), None);
    horloge_a(5000);
    lecture.lacher();
    let reponse = b.reponse();
    assert!(b.apercu.recevoir(reponse));
    assert_eq!(b.apercu.avancer_animation(ms(5000)), Some(ms(80)));
    assert_eq!(rang_pose(&b), 0);
}

#[test]
fn animations_coupees_la_premiere_image_sans_tir() {
    let fictif = Rc::new(Fictif::default());
    exterieur::poser(Exterieur::Fictif(Rc::clone(&fictif)));
    let mut b = Banc::new(|_| Conduite::Animation(12, 80));
    horloge_a(0);
    lue(&mut b, &gif("a.gif"));
    b.apercu.avancer_animation(ms(170));
    assert_eq!(rang_pose(&b), 2);
    fictif.animations.set(false);
    assert_eq!(b.apercu.avancer_animation(ms(250)), None);
    assert_eq!(rang_pose(&b), 0);
}

#[test]
fn sous_un_plein_ecran_l_image_se_fige_puis_repart_seule() {
    let fictif = Rc::new(Fictif::default());
    exterieur::poser(Exterieur::Fictif(Rc::clone(&fictif)));
    let mut b = Banc::new(|_| Conduite::Animation(12, 80));
    horloge_a(0);
    lue(&mut b, &gif("a.gif"));
    b.apercu.avancer_animation(ms(80));
    fictif.plein_ecran.set(true);
    assert_eq!(b.apercu.avancer_animation(ms(1080)), Some(ms(1000)));
    assert_eq!(rang_pose(&b), 1);
    assert_eq!(b.apercu.avancer_animation(ms(1580)), Some(ms(500)));
    assert_eq!(rang_pose(&b), 1);
    fictif.plein_ecran.set(false);
    assert_eq!(b.apercu.avancer_animation(ms(2080)), Some(ms(80)));
    assert_eq!(rang_pose(&b), 2);
    assert_eq!(fictif.ecran_demande.get(), 3);
}

#[test]
fn sans_rien_a_animer_la_question_du_plein_ecran_ne_se_pose_pas() {
    let fictif = Rc::new(Fictif::default());
    exterieur::poser(Exterieur::Fictif(Rc::clone(&fictif)));
    fictif.plein_ecran.set(true);
    horloge_a(0);
    for conduite in [
        Conduite::Animation(1, 80),
        Conduite::Animation(3, 0),
        Conduite::Image((40, 30)),
    ] {
        let mut b = Banc::new(move |_| conduite);
        lue(&mut b, &gif("a.gif"));
        assert_eq!(b.apercu.avancer_animation(ms(500)), None);
        b.apercu.voir(Visibilite::Ferme);
        assert_eq!(b.apercu.avancer_animation(ms(5000)), None);
    }
    assert_eq!(fictif.ecran_demande.get(), 0);
}

#[test]
fn une_seule_image_sans_tir() {
    let mut b = Banc::new(|_| Conduite::Animation(1, 80));
    horloge_a(0);
    lue(&mut b, &gif("a.gif"));
    assert_eq!(b.apercu.avancer_animation(ms(500)), None);
    assert_eq!(rang_pose(&b), 0);
}

#[test]
fn animation_aux_delais_nuls_sans_tir() {
    // Le lecteur n'en rend pas (un délai de 10 ms ou moins vaut 100 ms) ; sans délai, l'heure
    // ne donne aucune image suivante : la première, sans tir.
    let mut b = Banc::new(|_| Conduite::Animation(3, 0));
    horloge_a(0);
    lue(&mut b, &gif("a.gif"));
    assert_eq!(b.apercu.avancer_animation(ms(500)), None);
    assert_eq!(rang_pose(&b), 0);
}

#[test]
fn animation_relue_pour_un_autre_cadre_sans_zoom() {
    let mut b = Banc::new(|_| Conduite::Animation(3, 80));
    horloge_a(0);
    lue(&mut b, &gif("a.gif"));
    let cadre = b.apercu.etat().cadre_px();
    let (_, trame) = b.apercu.etat().animation().unwrap();
    assert_eq!(
        (trame.width(), trame.height()),
        taille_decodee(TOILE, cadre, 1.0)
    );
    // Ajustée dans le média ; la molette ne la zoome pas, rien n'est demandé.
    b.apercu.molette(10.0, (100.0, 100.0));
    assert_eq!(b.apercu.etat().vue_image, Vue::default());
    assert!(modele::cadrage(b.apercu.etat()).zoom.is_empty());
    assert!(b.apercu.attentes().is_empty());
    // Un cadre plus petit : elle se relit à sa nouvelle taille.
    b.apercu
        .carte(Some(super::carte((300, 200))), EN_GRAND, 1.0);
    let relue = b.debut();
    let Quoi::Contenu { cadre, .. } = relue.demande.quoi else {
        panic!("le contenu était attendu");
    };
    let cadre = cadre.voulu;
    assert_eq!(cadre, b.apercu.etat().cadre_px());
    relue.lacher();
    let reponse = b.reponse();
    assert!(b.apercu.recevoir(reponse));
    let (_, trame) = b.apercu.etat().animation().unwrap();
    assert_eq!(
        (trame.width(), trame.height()),
        taille_decodee(TOILE, cadre, 1.0)
    );
    // Le même cadre ne relit rien.
    b.apercu
        .carte(Some(super::carte((300, 200))), EN_GRAND, 1.0);
    assert!(b.apercu.attentes().is_empty());
}

#[test]
fn animation_trop_lourde_le_dit_sur_sa_premiere_image() {
    let image = |rang: u8| SharedPixelBuffer::clone_from_slice(&[rang; 4 * 4 * 4], 4, 4);
    let etat = |images: Vec<SharedPixelBuffer<_>>, complete| EtatApercu {
        sujet: gif("a.gif"),
        lu: Some(Ok(Lu::Animation {
            delais_ms: vec![80; images.len()],
            images,
            taille_reelle: (4, 4),
            voulue: (4, 4),
            complete,
            suite: None,
        })),
        ..EtatApercu::default()
    };
    let partielle = etat(vec![image(0)], false);
    let vue = modele::vue(&partielle);
    assert_eq!(vue.genre, GenreVue::Animation);
    assert_eq!(vue.message, ANIMATION_TROP_LOURDE);
    assert!(vue.image.is_some());
    // Toutes ses images : rien à dire.
    let entiere = etat(vec![image(0), image(1)], true);
    assert!(modele::vue(&entiere).message.is_empty());
    // Une seule image, complète : rien à dire non plus (le lecteur n'en rend pas, un GIF dont
    // une seule image se lit se lit comme une image).
    assert!(modele::vue(&etat(vec![image(0)], true)).message.is_empty());
}
