//! La place de l'aperçu dans la fenêtre (R263, R329, R330) et le média de sa carte (R332).

use super::PlaceApercu::{Bas, Cachee, Droite};
use super::*;

/// La largeur de la barre latérale jusqu'au rail du plan 5 (R263).
const COTE: f32 = 212.0;

#[test]
fn place_a_droite_selon_la_maquette() {
    // 28 % de (largeur − 8), arrondis vers le bas, bornés à 300 et 720 px (R263) : 535 px à
    // 1920, mesurés sur capture-simple-1920.png.
    assert_eq!(place_de_l_apercu(1920.0, 1030.0, COTE), Droite(535.0));
    assert_eq!(place_de_l_apercu(2560.0, 1400.0, COTE), Droite(714.0));
    assert_eq!(place_de_l_apercu(1000.0, 700.0, COTE), Droite(300.0));
    assert_eq!(place_de_l_apercu(4000.0, 2000.0, COTE), Droite(720.0));
}

#[test]
fn place_en_bas_quand_nettement_plus_haute_que_large() {
    // 40 % de la zone sous la barre de titre (hauteur − 40), bornés à 276 et 560 px.
    assert_eq!(place_de_l_apercu(1100.0, 1600.0, COTE), Bas(560.0));
    // Rapport 1,25 tout juste : en bas.
    assert_eq!(place_de_l_apercu(800.0, 1000.0, COTE), Bas(384.0));
    // La demi-largeur d'un écran 1080p (rapport 1,07) : à droite, comme capture-simple-960.
    assert_eq!(place_de_l_apercu(960.0, 1030.0, COTE), Droite(300.0));
    // Plus haute que large, mais pas nettement : à droite, où la liste garderait 104 px.
    assert_eq!(place_de_l_apercu(640.0, 720.0, COTE), Cachee);
}

#[test]
fn apercu_cache_quand_la_liste_garderait_moins_de_360_px() {
    // À droite : largeur − 212 − 3 × 8 − 300 ; 359 px à 895, 360 à 896.
    assert_eq!(place_de_l_apercu(895.0, 700.0, COTE), Cachee);
    assert_eq!(place_de_l_apercu(896.0, 700.0, COTE), Droite(300.0));
    assert_eq!(place_de_l_apercu(640.0, 400.0, COTE), Cachee);
    // En bas, la liste perd l'aperçu et deux écarts. La fenêtre a au moins 640 px de large
    // (`fenetre.slint`), et l'aperçu en bas au moins 645 (le média, R330) : il veut alors 807 px
    // de haut, où la liste garde 807 − 40 − 306 − 2 × 8 = 445 px. La règle ne joue donc jamais
    // dans une vraie fenêtre ; elle reste pour la place, qui ne connaît pas ce minimum.
    assert_eq!(place_de_l_apercu(645.0, 807.0, COTE), Bas(306.0));
}

#[test]
fn apercu_cache_quand_le_media_aurait_moins_de_160_px() {
    // À droite, la carte va de 40 à un écart du bas : le média y perd la tête, le pied, ses
    // marges, les traits et quatre lignes d'infos, quel que soit le genre (R329, R332) :
    // 1 + 46 + 14 + 14 + 40 + 1 + 126 = 242 px. Hauteur − 40 − 8 − 242 : 159 px à 449, 160 à
    // 450 ; à 1000 × 400, 110 px.
    assert_eq!(place_de_l_apercu(1000.0, 449.0, COTE), Cachee);
    assert_eq!(place_de_l_apercu(1000.0, 450.0, COTE), Droite(300.0));
    assert_eq!(place_de_l_apercu(1000.0, 400.0, COTE), Cachee);
    assert_eq!(place_de_l_apercu(1920.0, 449.0, COTE), Cachee);
    // En bas, les infos sont à côté : le média a la hauteur de l'aperçu moins 116 px. L'aperçu
    // en a au moins 276 ; dans une fenêtre d'au moins 645 px de large, il en a plus (306 px).
    assert_eq!(place_de_l_apercu(800.0, 1040.0, COTE), Bas(400.0));
}

#[test]
fn en_bas_apercu_cache_quand_le_media_aurait_moins_de_160_px_de_large() {
    // La carte va d'un écart après la barre latérale à un écart du bord : largeur − 212 − 16.
    // Ses trois traits pris et les infos à 228 px (R330), le média garde 13 px de chaque côté :
    // à 640, la carte a 412 px, le média 412 − 3 − 228 − 2 × 13 = 155 de large ; 159 à 644,
    // 160 à 645.
    assert_eq!(place_de_l_apercu(640.0, 820.0, COTE), Cachee);
    assert_eq!(place_de_l_apercu(644.0, 820.0, COTE), Cachee);
    assert_eq!(place_de_l_apercu(645.0, 820.0, COTE), Bas(312.0));
}

#[test]
fn en_bas_les_infos_gardent_de_quoi_voir_une_date_entiere() {
    // La part du média, entre le trait gauche de la carte et celui des infos : 60 % du dedans de
    // la carte (sans ses deux traits), tant que les infos gardent 228 px (R330). À 645 : la
    // carte a 417 px, 60 % de 415 feraient 249, le média n'en a que 186.
    assert_eq!(part_du_media_en_bas(645.0, COTE), 186.0);
    // À 800 : carte de 572, 60 % de 570 = 342, mais 572 − 3 − 228 = 341.
    assert_eq!(part_du_media_en_bas(800.0, COTE), 341.0);
    // À 1100 : carte de 872, 60 % de 870 = 522 ; les infos ont le reste, moins les trois
    // traits (347 px).
    assert_eq!(part_du_media_en_bas(1100.0, COTE), 522.0);
}

#[test]
fn le_media_de_la_carte_suit_ses_lignes_d_infos() {
    let carte = |l: f32, h: f32| {
        CarteApercu::a_sa_place(place_de_l_apercu(l, h, COTE), l, h, COTE, false).expect("visible")
    };
    // À droite, en 1920 × 1030 : la carte de 535 × 982 ; le média garde ses deux traits et
    // 13 px de chaque côté (507 px, de 1391 à 1898 dans le rendu `apercu-image`) et perd 116 px
    // autour de lui, puis les infos : 126 px pour quatre lignes, 256 pour les neuf d'une image
    // (R332).
    let droite = carte(1920.0, 1030.0);
    assert_eq!(droite.largeur, 535.0);
    assert_eq!(droite.hauteur, 982.0);
    assert_eq!(droite.media(4), (507.0, 740.0));
    assert_eq!(droite.media(9), (507.0, 610.0));
    assert_eq!(droite.media(0), (507.0, 866.0));
    // À 450 px de haut, quatre lignes laissent au média ses 160 px tout juste ; neuf ne lui en
    // laisseraient que 30 : il garde 160 px, les infos défilent.
    let basse = carte(1000.0, 450.0);
    assert_eq!(basse.media(4).1, 160.0);
    assert_eq!(basse.media(9).1, 160.0);
    // En bas, en 800 × 1040 : le média est à côté des infos, dans sa part (341 px), quel que soit
    // leur nombre.
    let bas = carte(800.0, 1040.0);
    assert_eq!(bas.part_en_bas, Some(341.0));
    assert_eq!(bas.media(4), (315.0, 284.0));
    assert_eq!(bas.media(9), (315.0, 284.0));
    assert_eq!(
        CarteApercu::a_sa_place(
            place_de_l_apercu(1000.0, 400.0, COTE),
            1000.0,
            400.0,
            COTE,
            false
        ),
        None
    );
}

#[test]
fn la_ligne_d_origine_se_prend_sur_le_media() {
    let carte = |place, l, h, origine| {
        CarteApercu::a_sa_place(place, l, h, COTE, origine).expect("visible")
    };
    // À droite : 32 px de moins en haut, la même largeur, et toujours 160 px au moins.
    let sans = carte(Droite(458.0), 1920.0, 1030.0, false).media(4);
    let avec = carte(Droite(458.0), 1920.0, 1030.0, true).media(4);
    assert_eq!(avec, (sans.0, sans.1 - 32.0));
    assert_eq!(carte(Droite(300.0), 1000.0, 450.0, true).media(4).1, 160.0);
    // En bas aussi.
    let sans = carte(Bas(400.0), 800.0, 1040.0, false).media(4);
    let avec = carte(Bas(400.0), 800.0, 1040.0, true).media(4);
    assert_eq!(avec, (sans.0, sans.1 - 32.0));
}

#[test]
fn en_double_l_apercu_prend_24_pour_cent() {
    // 24 % de (largeur − 8), arrondis vers le bas, bornés à 300 et 560 px (R605).
    assert_eq!(place_en_double(1920.0, 1030.0, COTE), Droite(458.0));
    assert_eq!(place_en_double(960.0, 1030.0, COTE), Droite(300.0));
    assert_eq!(place_en_double(3840.0, 2080.0, COTE), Droite(560.0));
    // Il ne juge pas la place des panneaux, mais du média, sous la ligne d'origine : 160 px à
    // 482 de haut (450 en simple), 159 à 481.
    assert_eq!(place_en_double(640.0, 482.0, COTE), Droite(300.0));
    assert_eq!(place_en_double(1920.0, 481.0, COTE), Cachee);
    // En bas, comme en simple.
    assert_eq!(place_en_double(1100.0, 1600.0, COTE), Bas(560.0));
    assert_eq!(place_en_double(640.0, 1000.0, COTE), Cachee);
}

#[test]
fn le_media_en_grand_prend_la_fenetre_sous_sa_tete() {
    // Dessin B : la tête (40), la grille 56 | 1fr | 56, la marge 0 8 16.
    assert_eq!(media_en_grand(1920.0, 1030.0), (1792.0, 974.0));
    assert_eq!(media_en_grand(640.0, 400.0), (512.0, 344.0));
    // Une fenêtre réduite à rien n'a pas de média négatif.
    assert_eq!(media_en_grand(0.0, 0.0), (0.0, 0.0));
}
