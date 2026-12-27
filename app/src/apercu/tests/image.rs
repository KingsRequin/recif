//! L'image dans le pilote (R266) : lue à la taille du média et relue quand elle change, zoomée
//! à la molette avec sa région visible redécodée, remise à l'ajusté au sujet suivant ; une
//! réponse pour un cadre ou une région dépassés est jetée (R298).

use recif_core::apercu::cadrage::{PAS_DE_ZOOM, Placement, Region, Vue};
use recif_ui::GenreVue;

use super::*;
use crate::apercu::modele;

/// Une photo de 6000 × 4000 pixels réels.
const GRANDE: (u32, u32) = (6000, 4000);

/// Le banc d'une grande photo : chaque lecture attend son feu vert.
fn banc() -> Banc {
    Banc::new(|_| Conduite::Image(GRANDE))
}

/// Laisse finir `lecture` et remet sa réponse à l'aperçu : vrai si elle est montrée.
fn finir(b: &mut Banc, lecture: &Debut) -> bool {
    lecture.lacher();
    let reponse = b.reponse();
    assert_eq!(reponse.demande, lecture.demande);
    b.apercu.recevoir(reponse)
}

/// Montre `sujet` et laisse sa lecture finir.
fn lue(b: &mut Banc, sujet: &Sujet) {
    b.montrer(sujet);
    let lecture = b.debut();
    assert!(finir(b, &lecture));
}

fn region_demandee(lecture: &Debut) -> (Region, (u32, u32)) {
    match lecture.demande.quoi {
        Quoi::Region { region, sortie } => (region, sortie),
        ref autre => panic!("une région était attendue : {autre:?}"),
    }
}

#[test]
fn zoom_redemande_la_region_visible() {
    let mut b = banc();
    let a = photo("a.jpg");
    lue(&mut b, &a);
    assert_eq!(b.apercu.etat().image(), Some((GRANDE, (600, 400))));
    assert!(
        b.apercu.attentes().is_empty(),
        "à l'ajusté, l'image lue suffit"
    );

    // Dix crans au centre : 1,25¹⁰ ≈ 9,31 fois l'ajusté, 93 % des pixels réels.
    b.apercu.molette(10.0, (300.0, 200.0));
    let lecture = b.debut();
    assert_eq!(lecture.demande.chemin, chemin(&a));
    assert_eq!(lecture.demande.genre, Genre::Image);
    let (region, sortie) = region_demandee(&lecture);
    // Le centre de l'image, à 600 / 5587 de sa largeur.
    assert!(
        (region.x + region.largeur / 2).abs_diff(3000) <= 1,
        "{region:?}"
    );
    assert!(
        (region.y + region.hauteur / 2).abs_diff(2000) <= 1,
        "{region:?}"
    );
    assert!(region.largeur.abs_diff(645) <= 1, "{region:?}");
    // Décodée aux pixels de l'écran : le média entier, à l'arrondi vers l'extérieur près.
    assert!(
        sortie.0.abs_diff(600) <= 2 && sortie.1.abs_diff(400) <= 2,
        "{sortie:?}"
    );
    assert_eq!(modele::cadrage(b.apercu.etat()).zoom, "93 %");

    assert!(finir(&mut b, &lecture));
    let montree = b.apercu.etat().region.as_ref().expect("la région");
    assert_eq!(montree.region, region);
    assert!(modele::cadrage(b.apercu.etat()).region.is_some());
    assert!(b.apercu.attentes().is_empty());

    // Le double-clic : l'ajusté, sans région ni pastille.
    b.apercu.remettre();
    assert_eq!(b.apercu.etat().vue_image, Vue::default());
    assert!(b.apercu.etat().region.is_none());
    assert_eq!(modele::cadrage(b.apercu.etat()).zoom, "");
    assert!(b.apercu.attentes().is_empty());
}

#[test]
fn zoom_remis_a_l_ajuste_au_sujet_suivant() {
    let mut b = banc();
    lue(&mut b, &photo("a.jpg"));
    // 25 fois l'ajusté de 600 px : 250 % des 6000 pixels réels.
    b.apercu
        .molette(25f32.ln() / PAS_DE_ZOOM.ln(), (300.0, 200.0));
    assert_eq!(modele::cadrage(b.apercu.etat()).zoom, "250 %");
    let region = b.debut();
    assert!(finir(&mut b, &region));

    b.montrer(&photo("b.jpg"));
    assert_eq!(b.apercu.etat().vue_image, Vue::default());
    assert!(b.apercu.etat().region.is_none());
    let lecture = b.debut();
    assert!(finir(&mut b, &lecture));
    assert_eq!(modele::cadrage(b.apercu.etat()).zoom, "");
    assert!(
        b.apercu.attentes().is_empty(),
        "B à l'ajusté ne veut pas de région"
    );
}

#[test]
fn cadre_change_redemande_l_image() {
    let mut b = banc();
    let a = photo("a.jpg");
    b.montrer(&a);
    let premiere = b.debut();
    assert_eq!(premiere.demande.quoi, contenu((600, 400)));
    b.apercu.carte(Some(carte((900, 600))), EN_GRAND, 1.0);
    let seconde = b.debut();
    assert_eq!(seconde.demande.quoi, contenu((900, 600)));
    assert_eq!(
        seconde.demande.generation, premiere.demande.generation,
        "le même sujet : rien n'est annulé"
    );
    assert!(!finir(&mut b, &premiere), "lue pour l'ancien cadre");
    assert!(finir(&mut b, &seconde));
    assert_eq!(b.apercu.etat().image(), Some((GRANDE, (900, 600))));
}

#[test]
fn ancien_cadre_jete_apres_le_nouveau() {
    let mut b = banc();
    lue(&mut b, &photo("a.jpg"));
    b.apercu.carte(Some(carte((900, 600))), EN_GRAND, 1.0);
    let premiere = b.debut();
    b.apercu.carte(Some(carte((1200, 800))), EN_GRAND, 1.0);
    let seconde = b.debut();
    // La réponse du cadre dépassé arrive la dernière : jetée, l'image montrée reste.
    seconde.lacher();
    let voulue = b.reponse();
    assert!(!finir(&mut b, &premiere), "cadre dépassé");
    assert_eq!(b.apercu.etat().image(), Some((GRANDE, (600, 400))));
    assert!(b.apercu.recevoir(voulue));
    assert_eq!(b.apercu.etat().image(), Some((GRANDE, (1200, 800))));
    assert!(b.apercu.attentes().is_empty());
}

#[test]
fn cadre_qui_ne_change_pas_le_decodage_ne_relit_pas() {
    // Le média s'élargit, mais l'image tient par sa hauteur : décodée à la même taille.
    let mut b = banc();
    lue(&mut b, &photo("a.jpg"));
    b.apercu.carte(Some(carte((700, 400))), EN_GRAND, 1.0);
    assert!(b.apercu.attentes().is_empty());
    // Une petite image, lue en entier, ne dépend pas du cadre.
    let mut b = Banc::new(|_| Conduite::Image((300, 200)));
    lue(&mut b, &photo("petite.png"));
    b.apercu.carte(Some(carte((900, 600))), EN_GRAND, 1.0);
    assert!(b.apercu.attentes().is_empty());
    assert_eq!(b.releve().len(), 1);
}

#[test]
fn image_attend_la_taille_du_media() {
    let mut b = banc();
    b.apercu.carte(None, EN_GRAND, 1.0);
    b.montrer(&photo("a.jpg"));
    assert!(b.apercu.attentes().is_empty(), "pas de lecture sans média");
    b.apercu.carte(Some(carte((600, 400))), EN_GRAND, 1.0);
    let lecture = b.debut();
    assert_eq!(lecture.demande.quoi, contenu((600, 400)));
    assert!(finir(&mut b, &lecture));
}

#[test]
fn une_region_a_la_fois_au_glisser() {
    let mut b = banc();
    lue(&mut b, &photo("a.jpg"));
    b.apercu.molette(10.0, (300.0, 200.0));
    let premiere = b.debut();
    // Glissée deux fois pendant sa lecture : la suivante attend sa réponse.
    b.apercu.glisser((-100.0, -50.0));
    b.apercu.glisser((-40.0, -20.0));
    // Dépassée, mais à l'échelle de la vue : elle se pose (à sa place dans la vue), puis la
    // dernière voulue part.
    assert!(finir(&mut b, &premiere));
    assert_eq!(
        b.apercu.etat().region.as_ref().map(|r| r.region),
        Some(region_demandee(&premiere).0)
    );
    let seconde = b.debut();
    assert_ne!(region_demandee(&seconde), region_demandee(&premiere));
    assert!(finir(&mut b, &seconde));
    assert_eq!(
        b.apercu.etat().region.as_ref().map(|r| r.region),
        Some(region_demandee(&seconde).0)
    );
    assert!(b.apercu.attentes().is_empty());
    assert_eq!(b.releve().len(), 3, "le contenu et deux régions");
}

#[test]
fn region_d_une_autre_echelle_jetee() {
    // Un cran de molette pendant la lecture d'une région : elle revient à l'ancienne échelle,
    // ses pixels ne tomberaient plus un à un sur l'écran. Jetée, la région de la nouvelle part.
    let mut b = banc();
    lue(&mut b, &photo("a.jpg"));
    b.apercu.molette(10.0, (300.0, 200.0));
    let premiere = b.debut();
    b.apercu.molette(1.0, (300.0, 200.0));
    assert!(!finir(&mut b, &premiere));
    assert!(b.apercu.etat().region.is_none());
    let seconde = b.debut();
    assert_ne!(region_demandee(&seconde).0, region_demandee(&premiere).0);
    assert!(finir(&mut b, &seconde));
    assert!(b.apercu.attentes().is_empty());
}

#[test]
fn region_en_echec_laisse_l_image() {
    let mut b = Banc::new(|demande| match demande.quoi {
        Quoi::Region { .. } => Conduite::RetenueEnEchec,
        _ => Conduite::Image(GRANDE),
    });
    lue(&mut b, &photo("a.jpg"));
    b.apercu.molette(10.0, (300.0, 200.0));
    let region = b.debut();
    assert!(!finir(&mut b, &region));
    assert_eq!(b.apercu.etat().image(), Some((GRANDE, (600, 400))));
    assert!(b.apercu.etat().region.is_none());
}

#[test]
fn la_zone_du_media_qui_change_apres_montrer_ne_relit_pas() {
    // Slint pose le média d'après les infos montrées : sa zone change juste après `montrer`
    // (les quatre immédiates de l'image), puis à la réponse (les lues). L'image se lit une fois,
    // pour le cadre que la carte laisse aux neuf lignes de son genre (R332).
    let mut b = banc();
    b.apercu.zone(600.0, 530.0);
    b.montrer(&photo("a.jpg"));
    let lecture = b.debut();
    assert_eq!(lecture.demande.quoi, contenu((600, 400)));
    b.apercu.zone(600.0, 504.0);
    assert!(finir(&mut b, &lecture));
    // Une photo sans EXIF : cinq lignes, une zone plus haute que le cadre.
    b.apercu.zone(600.0, 478.0);
    assert!(b.apercu.attentes().is_empty());
    assert_eq!(b.releve().len(), 1, "une seule lecture");
    // Ajustée à 600 × 400, elle se centre dans la zone : pas de bande vide sous elle.
    let place = modele::cadrage(b.apercu.etat()).place_image;
    assert_eq!((place.y, place.hauteur), (39.0, 400.0));
}

#[test]
fn lecture_en_route_gardee_si_son_decodage_ne_change_pas() {
    let mut b = banc();
    lue(&mut b, &photo("a.jpg"));
    b.apercu.carte(Some(carte((900, 600))), EN_GRAND, 1.0);
    let relecture = b.debut();
    // Plus large, mais l'image tient par sa hauteur : la lecture en route a déjà la bonne
    // taille.
    b.apercu.carte(Some(carte((950, 600))), EN_GRAND, 1.0);
    assert!(finir(&mut b, &relecture));
    assert_eq!(b.apercu.etat().image(), Some((GRANDE, (900, 600))));
    assert!(b.apercu.attentes().is_empty());
    assert_eq!(b.releve().len(), 2);
}

#[test]
fn petite_image_relue_quand_l_echelle_change() {
    // 300 × 200 pixels réels : décodée telle quelle à l'échelle 1, sur ses 450 × 300 pixels de
    // l'écran à 1,5 (agrandie par WIC, R335).
    let mut b = Banc::new(|_| Conduite::Image((300, 200)));
    lue(&mut b, &photo("petite.png"));
    assert_eq!(b.apercu.etat().image(), Some(((300, 200), (300, 200))));
    b.apercu.carte(Some(carte((600, 400))), EN_GRAND, 1.5);
    let relecture = b.debut();
    assert_eq!(
        relecture.demande.quoi,
        Quoi::Contenu {
            cadre: CadreDeLecture::seul((900, 600)),
            echelle: Echelle::new(1.5)
        }
    );
    assert!(finir(&mut b, &relecture));
    assert_eq!(b.apercu.etat().image(), Some(((300, 200), (450, 300))));
}

#[test]
fn relecture_d_un_fichier_change_redemandee_au_cadre_suivant() {
    // Le fichier a changé sur le disque (R314) : sa relecture part pour le cadre montré. Le
    // cadre s'agrandit pendant qu'elle lit ; pour la photo montrée, de 6000 × 4000, le décodage
    // ne changerait pas de taille, mais le fichier est maintenant un portrait, qui en
    // changerait : la relecture en route n'est pas gardée sur les dimensions d'un autre fichier.
    let mut b = Banc::new(|d| {
        Conduite::Image(if d.revision == 0 {
            GRANDE
        } else {
            (4000, 6000)
        })
    });
    let a = photo("a.jpg");
    lue(&mut b, &a);
    b.montrer(&avec_taille(&a, 1_234_567));
    let relecture = b.debut();
    assert_eq!(relecture.demande.revision, 1);
    assert_eq!(relecture.demande.quoi, contenu((600, 400)));
    b.apercu.carte(Some(carte((600, 500))), EN_GRAND, 1.0);
    let suivante = b.debut();
    assert_eq!(suivante.demande.quoi, contenu((600, 500)));
    assert!(!finir(&mut b, &relecture), "lue pour l'ancien cadre");
    assert!(finir(&mut b, &suivante));
    assert_eq!(b.apercu.etat().image(), Some(((4000, 6000), (333, 500))));
}

#[test]
fn vignette_d_une_image_trop_lourde_ajustee_sans_zoom() {
    // Une image trop lourde pour l'aperçu montre sa vignette de Windows, faite pour le cadre
    // (R342) : ajustée dans le média comme une image, mais sans zoom ni région ; un autre cadre
    // la fait refaire.
    let mut b = Banc::new(|_| Conduite::Vignette(GRANDE));
    lue(&mut b, &photo("a.jpg"));
    let etat = b.apercu.etat();
    assert_eq!((etat.vignette(), etat.image()), (Some((600, 400)), None));
    let vue = modele::vue(etat);
    assert_eq!(vue.genre, GenreVue::Image);
    assert!(vue.image.is_some() && vue.message.is_empty(), "{vue:?}");
    let ajustee = modele::cadrage(etat);
    assert_eq!(
        ajustee,
        modele::Cadrage {
            place_image: Placement {
                x: 0.0,
                y: 0.0,
                largeur: 600.0,
                hauteur: 400.0,
            },
            ..modele::Cadrage::default()
        }
    );
    // La molette ni le glisser ne zooment : rien n'est demandé, la pastille reste vide.
    b.apercu.molette(10.0, (300.0, 200.0));
    b.apercu.glisser((40.0, 0.0));
    assert_eq!(b.apercu.etat().vue_image, Vue::default());
    assert_eq!(modele::cadrage(b.apercu.etat()), ajustee);
    assert!(b.apercu.attentes().is_empty());
    // Un autre cadre : la vignette se refait à sa taille.
    b.apercu.carte(Some(carte((900, 600))), EN_GRAND, 1.0);
    let refaite = b.debut();
    assert_eq!(refaite.demande.quoi, contenu((900, 600)));
    assert!(finir(&mut b, &refaite));
    assert_eq!(b.apercu.etat().vignette(), Some((900, 600)));
}
