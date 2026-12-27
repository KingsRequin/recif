use super::*;

/// Une photo de 4000 × 3000 qui remplit tout juste un cadre de 400 × 300 à l'ajusté.
const PHOTO: (u32, u32) = (4000, 3000);
const TAILLE: (f32, f32) = (400.0, 300.0);
const CADRE: Cadre = Cadre::plein(TAILLE);

fn proche(a: f32, b: f32, ecart: f32) -> bool {
    (a - b).abs() <= ecart
}

/// Le point de l'image (en fraction) dessiné au point `point` du cadre.
fn sous_le_point(vue: &Vue, image: (u32, u32), cadre: Cadre, point: (f32, f32)) -> (f32, f32) {
    let p = placement(vue, image, cadre);
    ((point.0 - p.x) / p.largeur, (point.1 - p.y) / p.hauteur)
}

#[test]
fn petite_image_jamais_agrandie_a_l_ouverture() {
    assert_eq!(taille_ajustee((100, 50), TAILLE), (100.0, 50.0));
    assert_eq!(
        placement(&Vue::default(), (100, 50), CADRE),
        Placement {
            x: 150.0,
            y: 125.0,
            largeur: 100.0,
            hauteur: 50.0
        }
    );
    // Décodée à ses pixels à l'écran, même dans un grand cadre : telle quelle à l'échelle 1,
    // agrandie par WIC à l'échelle 1,5 (R335).
    assert_eq!(taille_decodee((100, 50), (600, 600), 1.0), (100, 50));
    assert_eq!(taille_decodee((100, 50), (600, 600), 1.5), (150, 75));
}

#[test]
fn grande_image_ajustee() {
    assert_eq!(taille_ajustee(PHOTO, TAILLE), (400.0, 300.0));
    assert_eq!(
        placement(&Vue::default(), PHOTO, CADRE),
        Placement {
            x: 0.0,
            y: 0.0,
            largeur: 400.0,
            hauteur: 300.0
        }
    );
    // Plus allongée que le cadre : à sa largeur, centrée en hauteur.
    assert_eq!(taille_ajustee((4000, 1000), TAILLE), (400.0, 100.0));
    assert_eq!(placement(&Vue::default(), (4000, 1000), CADRE).y, 100.0);
    // Décodée à la taille du cadre en pixels physiques, jamais en pleine taille.
    assert_eq!(taille_decodee((6000, 4000), (600, 600), 1.0), (600, 400));
    assert_eq!(taille_decodee((800, 1200), (600, 600), 1.5), (400, 600));
    // Un cadre vide décode au moins un pixel.
    assert_eq!(taille_decodee((6000, 4000), (0, 0), 1.0), (1, 1));
}

#[test]
fn ajustee_dans_son_cadre_centree_dans_la_zone() {
    // Le média d'une image laisse la place de ses neuf lignes d'infos (`ajuste`) ; sans EXIF,
    // elle n'en a que cinq, et la zone est plus haute : l'image garde la taille de son décodage
    // (dans 500 × 300 : 400 × 300, non 500 × 375 dans la zone) et se centre dans la zone, sans
    // bande vide sous elle (R332).
    let cadre = Cadre {
        zone: (500.0, 404.0),
        ajuste: (500.0, 300.0),
        agrandit: false,
    };
    assert_eq!(
        placement(&Vue::default(), PHOTO, cadre),
        Placement {
            x: 50.0,
            y: 52.0,
            largeur: 400.0,
            hauteur: 300.0
        }
    );
    assert_eq!(pourcentage(&Vue::default(), PHOTO, cadre, 1.0), 10);
    // Zoomée, elle se borne aux bords de la zone.
    let vue = zoomer(Vue::default(), 4.0, (250.0, 202.0), PHOTO, cadre, 1.0);
    let vue = deplacer(vue, (0.0, -10_000.0), PHOTO, cadre);
    let p = placement(&vue, PHOTO, cadre);
    assert!(proche(p.y + p.hauteur, 404.0, 1e-3), "{p:?}");
}

#[test]
fn zoom_autour_du_pointeur() {
    let point = (100.0, 80.0);
    let avant = sous_le_point(&Vue::default(), PHOTO, CADRE, point);
    let vue = zoomer(Vue::default(), 1.0, point, PHOTO, CADRE, 1.0);
    assert!(proche(vue.zoom, PAS_DE_ZOOM, 1e-6), "{vue:?}");
    let p = placement(&vue, PHOTO, CADRE);
    let (x, y) = (p.x + avant.0 * p.largeur, p.y + avant.1 * p.hauteur);
    assert!(
        proche(x, point.0, 0.5) && proche(y, point.1, 0.5),
        "le point de l'image est passé de {point:?} à ({x}, {y})"
    );
    // Un second cran, ailleurs, garde aussi son point.
    let point = (310.0, 240.0);
    let avant = sous_le_point(&vue, PHOTO, CADRE, point);
    let vue = zoomer(vue, 1.0, point, PHOTO, CADRE, 1.0);
    let apres = sous_le_point(&vue, PHOTO, CADRE, point);
    assert!(
        proche(avant.0 * 4000.0, apres.0 * 4000.0, 0.5)
            && proche(avant.1 * 3000.0, apres.1 * 3000.0, 0.5),
        "{avant:?} puis {apres:?}"
    );
}

#[test]
fn zoom_borne_a_800_pour_cent_des_pixels_reels() {
    let vue = zoomer(Vue::default(), 40.0, (200.0, 150.0), PHOTO, CADRE, 1.0);
    assert_eq!(pourcentage(&vue, PHOTO, CADRE, 1.0), 800);
    // À l'échelle 1,5, la borne reste 800 % des pixels réels : un zoom plus petit.
    let vue_150 = zoomer(Vue::default(), 40.0, (200.0, 150.0), PHOTO, CADRE, 1.5);
    assert_eq!(pourcentage(&vue_150, PHOTO, CADRE, 1.5), 800);
    assert!(vue_150.zoom < vue.zoom);
    // Une petite image, déjà à 100 % à l'ajusté, ne va pas au-delà de 8 fois.
    let petite = zoomer(Vue::default(), 40.0, (200.0, 150.0), (100, 50), CADRE, 1.0);
    assert_eq!(pourcentage(&petite, (100, 50), CADRE, 1.0), 800);
    assert!(proche(petite.zoom, 8.0, 1e-4), "{petite:?}");
}

#[test]
fn zoom_ne_descend_pas_sous_l_ajuste() {
    let vue = zoomer(Vue::default(), -5.0, (100.0, 80.0), PHOTO, CADRE, 1.0);
    assert_eq!(vue.zoom, 1.0);
    assert_eq!(vue, Vue::default());
    // Agrandie de 3 crans, puis réduite de 5 : de nouveau ajustée et centrée.
    let vue = zoomer(Vue::default(), 3.0, (100.0, 80.0), PHOTO, CADRE, 1.0);
    let vue = zoomer(vue, -5.0, (300.0, 200.0), PHOTO, CADRE, 1.0);
    assert_eq!(vue, Vue::default());
}

#[test]
fn deplacement_borne_aux_bords() {
    let vue = zoomer(Vue::default(), 4.0, (200.0, 150.0), PHOTO, CADRE, 1.0);
    let vue = deplacer(vue, (10_000.0, 0.0), PHOTO, CADRE);
    let p = placement(&vue, PHOTO, CADRE);
    assert!(
        proche(p.x, 0.0, 1e-3),
        "le bord gauche de l'image touche celui du cadre : {p:?}"
    );
    let vue = deplacer(vue, (-10_000.0, -10_000.0), PHOTO, CADRE);
    let p = placement(&vue, PHOTO, CADRE);
    assert!(proche(p.x + p.largeur, 400.0, 1e-3), "{p:?}");
    assert!(proche(p.y + p.hauteur, 300.0, 1e-3), "{p:?}");
    // Un petit glisser suit le pointeur.
    let avant = placement(&vue, PHOTO, CADRE);
    let p = placement(&deplacer(vue, (12.0, 7.0), PHOTO, CADRE), PHOTO, CADRE);
    assert!(proche(p.x, avant.x + 12.0, 1e-2) && proche(p.y, avant.y + 7.0, 1e-2));
    // À l'ajusté, l'image tient dans le cadre : elle ne bouge pas.
    assert_eq!(
        deplacer(Vue::default(), (50.0, -30.0), PHOTO, CADRE),
        Vue::default()
    );
}

#[test]
fn pourcentage_en_pixels_reels() {
    // 4000 px montrés sur 400 px logiques.
    assert_eq!(pourcentage(&Vue::default(), PHOTO, CADRE, 1.0), 10);
    assert_eq!(pourcentage(&Vue::default(), PHOTO, CADRE, 1.5), 15);
}

#[test]
fn region_seulement_au_dela_de_la_resolution_decodee() {
    let (image, decodee, cadre) = ((6000, 4000), (600, 400), Cadre::plein((600.0, 400.0)));
    assert_eq!(
        region_a_decoder(&Vue::default(), image, decodee, cadre, 1.0),
        None
    );
    // À 50 % : 3000 × 2000 montrés, centrés ; on voit les pixels réels de 2400 à 3600 en
    // largeur et de 1600 à 2400 en hauteur.
    let vue = Vue {
        zoom: 5.0,
        centre: (0.5, 0.5),
    };
    assert_eq!(pourcentage(&vue, image, cadre, 1.0), 50);
    let region = Region {
        x: 2400,
        y: 1600,
        largeur: 1200,
        hauteur: 800,
    };
    assert_eq!(
        region_a_decoder(&vue, image, decodee, cadre, 1.0),
        Some(region)
    );
    // Décodée à sa taille à l'écran : 600 × 400 pixels physiques, 900 × 600 à l'échelle 1,5.
    assert_eq!(
        sortie_de_la_region(region, &vue, image, cadre, 1.0),
        (600, 400)
    );
    assert_eq!(
        sortie_de_la_region(region, &vue, image, cadre, 1.5),
        (900, 600)
    );
    // Elle se dessine sur tout le cadre.
    let place = place_de_la_region(region, &vue, image, cadre);
    assert!(
        proche(place.x, 0.0, 1e-3)
            && proche(place.y, 0.0, 1e-3)
            && proche(place.largeur, 600.0, 1e-3)
            && proche(place.hauteur, 400.0, 1e-3),
        "{place:?}"
    );
    // Au-delà de 100 %, aux pixels de l'écran : 150 × 100 pixels réels à 400 %, agrandis par
    // WIC sur les 600 × 400 du média (R335).
    let pres = Vue {
        zoom: 40.0,
        centre: (0.5, 0.5),
    };
    assert_eq!(pourcentage(&pres, image, cadre, 1.0), 400);
    let region = region_a_decoder(&pres, image, decodee, cadre, 1.0).expect("région");
    assert_eq!((region.largeur, region.hauteur), (150, 100));
    assert_eq!(
        sortie_de_la_region(region, &pres, image, cadre, 1.0),
        (600, 400)
    );
    // Même lue en entier, une image montrée sur plus de pixels qu'elle n'en a veut sa région.
    assert_eq!(
        region_a_decoder(&pres, image, image, cadre, 1.0),
        Some(region)
    );
}

#[test]
fn dessin_vectoriel_remplit_son_cadre() {
    // Un SVG de 100 × 50 unités se redessine net à toute taille : il remplit le cadre, agrandi
    // au-delà de sa taille, et se dessine aux pixels physiques de cet ajusté.
    assert_eq!(taille_dessinee((100, 50), (400, 400)), (400, 200));
    assert_eq!(taille_dessinee((100, 50), (600, 600)), (600, 300));
    assert_eq!(taille_dessinee((1000, 50), (400, 400)), (400, 20));
    assert_eq!(taille_dessinee((100, 50), (0, 0)), (1, 1));
    let dessin = (100, 50);
    let cadre = Cadre {
        agrandit: true,
        ..Cadre::plein((400.0, 400.0))
    };
    assert_eq!(
        placement(&Vue::default(), dessin, cadre),
        Placement {
            x: 0.0,
            y: 100.0,
            largeur: 400.0,
            hauteur: 200.0
        }
    );
    // Le pourcentage compte ses unités : 400 % à l'ajusté. Il se zoome jusqu'à 8 fois son
    // ajusté, quelle que soit sa taille nominale : 3 200 % ici.
    assert_eq!(pourcentage(&Vue::default(), dessin, cadre, 1.0), 400);
    let au_plus = zoomer(Vue::default(), 20.0, (200.0, 200.0), dessin, cadre, 1.0);
    assert_eq!(au_plus.zoom, ZOOM_MAX);
    assert_eq!(pourcentage(&au_plus, dessin, cadre, 1.0), 3200);
    let vue = Vue {
        zoom: 2.0,
        centre: (0.5, 0.5),
    };
    assert_eq!(pourcentage(&vue, dessin, cadre, 1.0), 800);
    // À l'ajusté, le dessin lu suffit ; zoomé, la région visible, en unités du dessin, se
    // redessine aux pixels de l'écran.
    assert_eq!(
        region_a_decoder(&Vue::default(), dessin, (400, 200), cadre, 1.0),
        None
    );
    let region = Region {
        x: 25,
        y: 0,
        largeur: 50,
        hauteur: 50,
    };
    assert_eq!(
        region_a_decoder(&vue, dessin, (400, 200), cadre, 1.0),
        Some(region)
    );
    assert_eq!(
        sortie_de_la_region(region, &vue, dessin, cadre, 1.0),
        (400, 400)
    );
    // Le même cadre sans `agrandit` (une image) garde ses 100 × 50 pixels réels.
    assert_eq!(
        placement(&Vue::default(), dessin, Cadre::plein((400.0, 400.0))).largeur,
        100.0
    );
}

#[test]
fn petite_image_zoomee_agrandie_par_wic() {
    // 100 × 50 pixels, lus en entier à l'ajusté ; à 200 %, toute l'image se décode sur ses
    // 200 × 100 pixels de l'écran, 300 × 150 à l'échelle 1,5.
    let petite = (100, 50);
    let vue = Vue {
        zoom: 2.0,
        centre: (0.5, 0.5),
    };
    assert_eq!(
        region_a_decoder(&Vue::default(), petite, petite, CADRE, 1.0),
        None
    );
    let entiere = Region {
        x: 0,
        y: 0,
        largeur: 100,
        hauteur: 50,
    };
    assert_eq!(
        region_a_decoder(&vue, petite, petite, CADRE, 1.0),
        Some(entiere)
    );
    assert_eq!(
        sortie_de_la_region(entiere, &vue, petite, CADRE, 1.0),
        (200, 100)
    );
    assert_eq!(
        region_a_decoder(&vue, petite, (150, 75), CADRE, 1.5),
        Some(entiere)
    );
    assert_eq!(
        sortie_de_la_region(entiere, &vue, petite, CADRE, 1.5),
        (300, 150)
    );
}

/// Chaque orientation EXIF : où va le pixel stocké `(x, y)` d'une image de `l × h` stockée.
fn oriente(orientation: u16, (x, y): (u32, u32), (l, h): (u32, u32)) -> (u32, u32) {
    match orientation {
        2 => (l - 1 - x, y),
        3 => (l - 1 - x, h - 1 - y),
        4 => (x, h - 1 - y),
        5 => (y, x),
        6 => (h - 1 - y, x),
        7 => (h - 1 - y, l - 1 - x),
        8 => (y, l - 1 - x),
        _ => (x, y),
    }
}

#[test]
fn region_du_repere_vu_ramenee_au_repere_stocke() {
    // Le portrait d'essai : 1200 × 800 stockés, orientation 6, vu 800 × 1200. Le coin vu en
    // haut à gauche est le coin stocké en bas à gauche.
    let coin = Region {
        x: 0,
        y: 0,
        largeur: 100,
        hauteur: 100,
    };
    assert_eq!(
        region_stockee(coin, 6, (1200, 800)),
        Region {
            x: 0,
            y: 700,
            largeur: 100,
            hauteur: 100
        }
    );
    assert!(cotes_echanges(6) && cotes_echanges(5) && cotes_echanges(8));
    assert!(!cotes_echanges(1) && !cotes_echanges(3) && !cotes_echanges(0));
    // Pour chaque orientation, la région stockée contient exactement les pixels qui, orientés,
    // tombent dans la région vue.
    let stockee = (7, 5);
    let vue = Region {
        x: 1,
        y: 2,
        largeur: 2,
        hauteur: 3,
    };
    for orientation in 1..=8 {
        let r = region_stockee(vue, orientation, stockee);
        let vu = if cotes_echanges(orientation) {
            (stockee.1, stockee.0)
        } else {
            stockee
        };
        for y in 0..stockee.1 {
            for x in 0..stockee.0 {
                let (ox, oy) = oriente(orientation, (x, y), stockee);
                assert!(ox < vu.0 && oy < vu.1);
                let dans_la_vue = (vue.x..vue.x + vue.largeur).contains(&ox)
                    && (vue.y..vue.y + vue.hauteur).contains(&oy);
                let dans_le_stocke =
                    (r.x..r.x + r.largeur).contains(&x) && (r.y..r.y + r.hauteur).contains(&y);
                assert_eq!(
                    dans_la_vue, dans_le_stocke,
                    "orientation {orientation}, pixel stocké ({x}, {y}) : {r:?}"
                );
            }
        }
    }
}
