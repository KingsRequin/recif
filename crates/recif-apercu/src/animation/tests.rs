//! Les essais du lecteur des GIF : des GIF faits par l'essai avec l'encodeur de `gif`, dans un
//! dossier temporaire. Les mesures de la mémoire sont dans `mesures`.

mod arret;
pub(crate) mod fabriques;
mod mesures;

use std::fs;

use gif::DisposalMethod::{Any, Background, Keep, Previous};

use self::fabriques::{Calque, ecrire_gif, unie};
use super::*;
use crate::com::ComDuFil;

/// La palette des essais : 0 noir (le transparent), 1 rouge, 2 vert, 3 bleu.
pub(super) const PALETTE: [u8; 12] = [0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255];
const VIDE: [u8; 4] = [0, 0, 0, 0];
const ROUGE: [u8; 4] = [255, 0, 0, 255];
const VERT: [u8; 4] = [0, 255, 0, 255];
const BLEU: [u8; 4] = [0, 0, 255, 255];

/// Un jeton que rien ne périme.
pub(super) fn jeton() -> Jeton {
    Jeton::new(Default::default(), 0)
}

/// Les pixels d'une image, ligne à ligne.
fn grille(image: &ImageRgba) -> Vec<Vec<[u8; 4]>> {
    image
        .pixels
        .chunks_exact(image.largeur as usize * 4)
        .map(|ligne| ligne.as_chunks::<4>().0.to_vec())
        .collect()
}

/// L'animation que donne la lecture d'un GIF qui se garde.
fn animee(lue: Result<Gif, Echec>) -> Result<Animation, Echec> {
    lue.map(|gif| match gif {
        Gif::Anime(animation) => animation,
        autre => panic!("un GIF animé en mémoire était attendu : {autre:?}"),
    })
}

/// La première image d'un GIF qui se compose au fil de l'eau.
fn au_fil(lue: Result<Gif, Echec>) -> Fil {
    match lue {
        Ok(Gif::AuFil(fil)) => fil,
        autre => panic!("un GIF au fil de l'eau était attendu : {autre:?}"),
    }
}

/// Les bornes de l'aperçu, à `budget` octets gardés au plus.
fn a_budget(budget: usize) -> Bornes {
    Bornes {
        budget,
        ..Bornes::default()
    }
}

/// Lit un GIF animé de l'essai pour un grand cadre, à l'échelle 1 : ses images à leur taille.
fn lire(chemin: &Path) -> Result<Animation, Echec> {
    animee(lire_gif(
        chemin,
        (1000, 1000),
        1.0,
        &Bornes::default(),
        &jeton(),
    ))
}

#[test]
fn gif_compose_les_images_selon_la_disposition() {
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("dispositions.gif");
    // 1 : tout rouge, gardée. 2 : un carré vert en haut à gauche, dont le pixel (1, 1) est
    // transparent, effacée ensuite (fond). 3 : un carré bleu en bas à droite, remis ensuite à
    // ce qui était dessous (précédente). 4 : un pixel vert en haut à droite.
    ecrire_gif(
        &chemin,
        (4, 4),
        &PALETTE,
        [
            unie((0, 0, 4, 4), 1, Any, 8),
            Calque {
                indices: vec![2, 2, 2, 0],
                transparent: Some(0),
                ..unie((0, 0, 2, 2), 2, Background, 8)
            },
            unie((2, 2, 2, 2), 3, Previous, 8),
            unie((3, 0, 1, 1), 2, Keep, 8),
        ],
    );
    let lue = lire(&chemin).expect("lue");
    assert_eq!(lue.taille_reelle, (4, 4));
    assert!(lue.complete);
    assert_eq!(lue.delais_ms, [80; 4]);
    let [r, v, b, o] = [ROUGE, VERT, BLEU, VIDE];
    let attendues = [
        [[r, r, r, r], [r, r, r, r], [r, r, r, r], [r, r, r, r]],
        [[v, v, r, r], [v, r, r, r], [r, r, r, r], [r, r, r, r]],
        [[o, o, r, r], [o, o, r, r], [r, r, b, b], [r, r, b, b]],
        [[o, o, r, v], [o, o, r, r], [r, r, r, r], [r, r, r, r]],
    ];
    assert_eq!(lue.images.len(), 4);
    for (rang, (image, attendue)) in lue.images.iter().zip(attendues).enumerate() {
        assert_eq!((image.largeur, image.hauteur), (4, 4));
        assert_eq!(
            grille(image),
            attendue.map(Vec::from).to_vec(),
            "image {rang}"
        );
    }
}

#[test]
fn gif_entrelace_et_debordant_compose_a_sa_place() {
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("entrelace.gif");
    // Une image entrelacée de 1 × 8 dont la ligne y porte la couleur y % 4 ; puis une image de
    // 3 × 3 posée en (1, 6), qui déborde de la toile de 2 × 8 à droite et en bas.
    let rangs: Vec<u8> = (0..8).map(|rang| (ligne(rang) % 4) as u8).collect();
    let entrelacee = Calque {
        indices: rangs,
        entrelacee: true,
        ..unie((0, 0, 1, 8), 0, Keep, 8)
    };
    ecrire_gif(
        &chemin,
        (2, 8),
        &PALETTE,
        [entrelacee, unie((1, 6, 3, 3), 3, Keep, 8)],
    );
    let lue = lire(&chemin).expect("lue");
    assert_eq!(lue.taille_reelle, (2, 8));
    let couleurs = [[0, 0, 0, 255], ROUGE, VERT, BLEU];
    let premiere = grille(&lue.images[0]);
    for (y, ligne) in premiere.iter().enumerate() {
        assert_eq!(ligne[0], couleurs[y % 4], "ligne {y}");
        assert_eq!(ligne[1], VIDE, "ligne {y}");
    }
    let seconde = grille(&lue.images[1]);
    assert_eq!(seconde[5][1], VIDE);
    assert_eq!(seconde[6][1], BLEU);
    assert_eq!(seconde[7][1], BLEU);
    assert_eq!(seconde[7][0], couleurs[3]);

    /// La ligne de l'image que porte le rang `rang` d'une image entrelacée de 8 lignes.
    fn ligne(rang: u32) -> u32 {
        [0, 4, 2, 6, 1, 3, 5, 7][rang as usize]
    }
}

#[test]
fn gif_au_dela_du_budget_se_compose_au_fil_de_l_eau() {
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("lourd.gif");
    ecrire_gif(
        &chemin,
        (32, 32),
        &PALETTE,
        (1..=3).map(|i| unie((0, 0, 32, 32), i, Keep, 8)),
    );
    let lire = |cadre, budget| lire_gif(&chemin, cadre, 1.0, &a_budget(budget), &jeton());
    // Le budget compte les images à la taille du cadre : trois de 32 × 32, au ras, se gardent.
    for (cadre, taille) in [((1000, 1000), (32, 32)), ((8, 8), (8, 8))] {
        let ras = 3 * (octets(taille) as usize + PAR_IMAGE);
        let lue = animee(lire(cadre, ras)).expect("lue");
        assert_eq!((lue.images.len(), lue.complete), (3, true));
        // Un octet de moins : la première, à la même taille, et les suivantes au fil de l'eau.
        let fil = au_fil(lire(cadre, ras - 1));
        assert_eq!((fil.premiere.largeur, fil.premiere.hauteur), taille);
        assert_eq!(grille(&fil.premiere)[0][0], ROUGE);
        assert_eq!((fil.taille_reelle, fil.delai_ms), ((32, 32), 80));
    }
}

#[test]
fn gif_d_une_seule_image_fixe_sans_rien_decoder() {
    // Une seule image : fixe, au-delà du budget comme en deçà ; le lecteur des images la lit.
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let seule = dossier.path().join("seule.gif");
    ecrire_gif(
        &seule,
        (32, 32),
        &PALETTE,
        [unie((0, 0, 32, 32), 1, Keep, 8)],
    );
    for budget in [1024, BUDGET_ANIMATION] {
        let lue = lire_gif(&seule, (1000, 1000), 1.0, &a_budget(budget), &jeton());
        assert!(matches!(lue, Ok(Gif::Fixe)), "{lue:?}");
    }
    // Même sur un écran logique que la garde refuserait : la toile n'est jamais faite.
    ecrire_gif(
        &seule,
        (65_535, 65_535),
        &PALETTE,
        [unie((0, 0, 1, 1), 1, Keep, 8)],
    );
    let lue = lire_gif(&seule, (1000, 1000), 1.0, &Bornes::default(), &jeton());
    assert!(matches!(lue, Ok(Gif::Fixe)), "{lue:?}");
}

#[test]
fn gif_aux_images_innombrables_se_compose_au_fil_de_l_eau() {
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("innombrable.gif");
    // De toutes petites images, bien dans le budget, mais plus que ce qu'une lecture compose.
    let images: Vec<Calque> = (0..=IMAGES_AU_PLUS)
        .map(|i| unie((0, 0, 1, 1), 1 + (i % 3) as u8, Keep, 2))
        .collect();
    ecrire_gif(&chemin, (1, 1), &PALETTE, images);
    au_fil(lire_gif(
        &chemin,
        (1000, 1000),
        1.0,
        &Bornes::default(),
        &jeton(),
    ));
}

#[test]
fn gif_au_travail_demesure_se_compose_au_fil_de_l_eau() {
    // Chaque image gardée réduit toute la toile : 513 images sur une toile de 1 024 × 1 024
    // passent les 2²⁹ pixels de toile qu'une lecture réduit au plus (un GIF de 15 Ko en prenait
    // 61 s). Hors de tout budget, au fil de l'eau ; une de moins, et toutes.
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("travail.gif");
    let points =
        |nombre: usize| (0..nombre).map(|i| unie((0, 0, 1, 1), 1 + (i % 3) as u8, Keep, 2));
    ecrire_gif(&chemin, (1024, 1024), &PALETTE, points(513));
    au_fil(lire_gif(
        &chemin,
        (8, 8),
        1.0,
        &a_budget(usize::MAX),
        &jeton(),
    ));
    ecrire_gif(&chemin, (1024, 1024), &PALETTE, points(512));
    let lue = animee(lire_gif(
        &chemin,
        (8, 8),
        1.0,
        &a_budget(usize::MAX),
        &jeton(),
    ))
    .expect("lue");
    assert_eq!((lue.images.len(), lue.complete), (512, true));
}

/// Sur une toile de 4 100 × 4 100 (67 Mo), dont la sauvegarde entière passerait la garde des
/// images (128 Mio) : les images `images`, chacune « précédente » (toute la toile, couleur
/// `indice`) ou un point gardé ; lues hors de tout budget.
fn lire_sur_la_toile_a_la_garde(images: [(bool, u8); 2]) -> Animation {
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("precedente.gif");
    let cote = 4100;
    let images = images.map(|(precedente, indice)| {
        if precedente {
            unie((0, 0, cote, cote), indice, Previous, 8)
        } else {
            unie((0, 0, 1, 1), indice, Keep, 8)
        }
    });
    ecrire_gif(&chemin, (cote, cote), &PALETTE, images);
    animee(lire_gif(
        &chemin,
        (8, 8),
        1.0,
        &a_budget(usize::MAX),
        &jeton(),
    ))
    .expect("lue")
}

#[test]
fn derniere_image_a_disposition_precedente_lue_sans_sauvegarde() {
    // Rien ne la remet : sa sauvegarde ne sert à rien, toutes les images sont gardées.
    let lue = lire_sur_la_toile_a_la_garde([(false, 1), (true, 2)]);
    assert_eq!((lue.images.len(), lue.complete), (2, true));
    assert_eq!(grille(&lue.images[1])[4][4], VERT);
}

#[test]
fn premiere_image_a_disposition_precedente_gardee_seule() {
    // Sa sauvegarde ne tient pas : elle est posée sans elle, et gardée seule.
    let lue = lire_sur_la_toile_a_la_garde([(true, 1), (false, 2)]);
    assert_eq!((lue.images.len(), lue.complete), (1, false));
    assert_eq!(grille(&lue.images[0])[4][4], ROUGE);
}

#[test]
fn sauvegarde_au_dela_de_la_garde_reperee_avant_de_derouler() {
    // La deuxième image ne pourrait pas se remettre : le GIF ne bouge pas, même au-delà des bornes.
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("precedente.gif");
    let cote = 4100;
    let point = |indice| unie((0, 0, 1, 1), indice, Keep, 8);
    let pleine = unie((0, 0, cote, cote), 2, Previous, 8);
    ecrire_gif(
        &chemin,
        (cote, cote),
        &PALETTE,
        [point(1), pleine, point(3)],
    );
    let bornes = Bornes {
        images: 1,
        ..Bornes::default()
    };
    let lue = animee(lire_gif(&chemin, (8, 8), 1.0, &bornes, &jeton())).expect("lue");
    assert_eq!((lue.images.len(), lue.complete), (1, false));
}

#[test]
fn gif_tronque_garde_les_images_lues() {
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let entier = dossier.path().join("entier.gif");
    // Trois images de 16 × 16 aux pixels variés (leurs données LZW sont longues).
    let melee = |graine: u8| Calque {
        indices: (0..256u32)
            .map(|i| ((i * 7 + u32::from(graine)) % 4) as u8)
            .collect(),
        ..unie((0, 0, 16, 16), 0, Keep, 8)
    };
    ecrire_gif(&entier, (16, 16), &PALETTE, [melee(0), melee(1), melee(2)]);
    let octets = fs::read(&entier).unwrap();
    // Les descripteurs des trois images (0x2C, puis leur place) ; le GIF est coupé 20 octets
    // après l'un d'eux, au milieu des données de son image.
    let descripteurs: Vec<usize> = octets
        .iter()
        .enumerate()
        .filter(|&(i, &o)| o == 0x2C && lire_descripteur(&octets, i) == Some((0, 0, 16, 16)))
        .map(|(i, _)| i)
        .collect();
    assert_eq!(descripteurs.len(), 3);
    let tronque = dossier.path().join("tronque.gif");
    let lire_coupe = |descripteur: usize| {
        fs::write(&tronque, &octets[..descripteurs[descripteur] + 20]).unwrap();
        lire_gif(&tronque, (1000, 1000), 1.0, &Bornes::default(), &jeton())
    };
    // Dans la 3e : les deux premières.
    let lue = animee(lire_coupe(2)).expect("lue");
    assert_eq!(lue.images.len(), 2);
    assert_eq!(lue.delais_ms.len(), 2);
    // Dans la 2e, une seule se compose ; dans la 1re, une seule se compte : fixes, le lecteur
    // des images les lit.
    for descripteur in [1, 0] {
        let lue = lire_coupe(descripteur);
        assert!(matches!(lue, Ok(Gif::Fixe)), "{descripteur} : {lue:?}");
    }
    // Pas un GIF : aucune image ne s'y compte.
    fs::write(&tronque, b"GIF89a").unwrap();
    let lue = lire_gif(&tronque, (1000, 1000), 1.0, &Bornes::default(), &jeton());
    assert!(matches!(lue, Ok(Gif::Fixe)), "{lue:?}");

    /// La place lue dans le descripteur d'image qui commencerait à `i`.
    fn lire_descripteur(octets: &[u8], i: usize) -> Option<(u16, u16, u16, u16)> {
        let mot = |j: usize| {
            Some(u16::from_le_bytes(
                octets.get(i + j..i + j + 2)?.try_into().ok()?,
            ))
        };
        Some((mot(1)?, mot(3)?, mot(5)?, mot(7)?))
    }
}

#[test]
fn delai_trop_court_vaut_100_ms() {
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("delais.gif");
    // 0, 10, 20 et 1 000 ms.
    ecrire_gif(
        &chemin,
        (2, 2),
        &PALETTE,
        [
            unie((0, 0, 2, 2), 1, Keep, 0),
            unie((0, 0, 2, 2), 2, Keep, 1),
            unie((0, 0, 2, 2), 3, Keep, 2),
            unie((0, 0, 2, 2), 1, Keep, 100),
        ],
    );
    let lue = lire(&chemin).expect("lue");
    assert_eq!(lue.delais_ms, [100, 100, 20, 1000]);
}

#[test]
fn gif_reduit_a_la_taille_du_cadre_jamais_agrandi_sauf_a_l_echelle() {
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("grand.gif");
    ecrire_gif(
        &chemin,
        (400, 200),
        &PALETTE,
        [
            unie((0, 0, 400, 200), 1, Keep, 8),
            unie((0, 0, 400, 200), 3, Keep, 8),
        ],
    );
    // Réduit au cadre, comme une image (R335) ; agrandi par WIC à l'échelle 1,5.
    let lue = animee(lire_gif(
        &chemin,
        (100, 100),
        1.0,
        &Bornes::default(),
        &jeton(),
    ))
    .expect("lue");
    assert_eq!(lue.taille_reelle, (400, 200));
    assert!(
        lue.images
            .iter()
            .all(|i| (i.largeur, i.hauteur) == (100, 50))
    );
    assert_eq!(grille(&lue.images[1])[25][50], BLEU);
    let lue = animee(lire_gif(
        &chemin,
        (1000, 1000),
        1.5,
        &Bornes::default(),
        &jeton(),
    ))
    .expect("lue");
    assert!(
        lue.images
            .iter()
            .all(|i| (i.largeur, i.hauteur) == (600, 300))
    );
    // Un jeton périmé arrête la lecture.
    let perime = Jeton::new(Default::default(), 1);
    assert!(matches!(
        lire_gif(&chemin, (100, 100), 1.0, &Bornes::default(), &perime),
        Err(Echec::Annule)
    ));
}

#[test]
fn toile_au_dela_de_la_garde_trop_grosse() {
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("geant.gif");
    // Un écran logique de 65 535 × 65 535 (16 Gio en RGBA) et deux images de 1 × 1 : la toile
    // n'est jamais allouée, le GIF passe par le lecteur des images.
    ecrire_gif(
        &chemin,
        (65_535, 65_535),
        &PALETTE,
        [
            unie((0, 0, 1, 1), 1, Keep, 8),
            unie((0, 0, 1, 1), 2, Keep, 8),
        ],
    );
    assert!(matches!(lire(&chemin), Err(Echec::TropGros)));
}
