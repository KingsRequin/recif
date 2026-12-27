//! L'image du glisser, rendue en mémoire.

use recif_core::famille::pictos_des_familles;
use slint::{Rgba8Pixel, SharedPixelBuffer};

use super::*;

const FOND: slint::Color = slint::Color::from_rgb_u8(0x1A, 0x1C, 0x1F);
const PASTILLE_CLAIRE: slint::Color = slint::Color::from_rgb_u8(0xE8, 0xEC, 0xF2);
const DOCUMENT: slint::Color = slint::Color::from_rgb_u8(0x98, 0xBA, 0xFF);

/// Celles du thème sombre.
fn couleurs() -> Couleurs {
    Couleurs {
        fond: FOND,
        trait_: slint::Color::from_rgb_u8(0x7A, 0x82, 0x8D),
        pastille: PASTILLE_CLAIRE,
        chiffres: slint::Color::from_rgb_u8(0x0B, 0x0C, 0x0E),
    }
}

fn texte() -> Signe {
    Signe::Picto("file-text", DOCUMENT)
}

fn pixel(glisse: &ImageDuGlisser, x: u32, y: u32) -> [u8; 4] {
    glisse.image.pixels.as_chunks::<4>().0[(y * glisse.image.largeur + x) as usize]
}

fn opaque(couleur: slint::Color) -> [u8; 4] {
    [couleur.red(), couleur.green(), couleur.blue(), 255]
}

/// Combien de pixels ont exactement cette couleur.
fn combien(glisse: &ImageDuGlisser, couleur: slint::Color) -> usize {
    let (pixels, _) = glisse.image.pixels.as_chunks::<4>();
    pixels.iter().filter(|&&p| p == opaque(couleur)).count()
}

#[test]
fn a_chaque_echelle_l_icone_et_le_nombre() {
    for (echelle, cote) in [(1.0, 64), (1.5, 96), (2.0, 128)] {
        let seul = dessiner(&texte(), 1, echelle, &couleurs()).unwrap();
        assert_eq!((seul.image.largeur, seul.image.hauteur), (cote, cote));
        assert_eq!(pixel(&seul, 0, 0), [0; 4], "un coin transparent");
        assert_eq!(pixel(&seul, cote / 2, cote / 10), opaque(FOND));
        assert!(combien(&seul, DOCUMENT) > 0, "le pictogramme à sa couleur");
        assert_eq!(combien(&seul, PASTILLE_CLAIRE), 0);
        let (x, y) = seul.prise;
        assert_eq!(x, cote as i32 / 2);
        assert!(y < cote as i32 && y > cote as i32 * 4 / 5, "{y}");

        let plusieurs = dessiner(&texte(), 12, echelle, &couleurs()).unwrap();
        assert!(plusieurs.image.largeur > cote && plusieurs.image.hauteur > cote);
        assert_eq!(pixel(&plusieurs, 0, 0), [0; 4]);
        assert!(combien(&plusieurs, PASTILLE_CLAIRE) > 0);
        // Un autre nombre, une autre image.
        let treize = dessiner(&texte(), 13, echelle, &couleurs()).unwrap();
        assert_ne!(plusieurs.image, treize.image);
    }
    // La plus large des pastilles tient dans l'image.
    let beaucoup = dessiner(&texte(), 1000, 1.0, &couleurs()).unwrap();
    assert_eq!(
        beaucoup,
        dessiner(&texte(), 50_000, 1.0, &couleurs()).unwrap()
    );
    assert_eq!(pixel(&beaucoup, 0, 0), [0; 4]);
}

/// Une vignette, plus grande que sa boîte ou non, garde ses proportions.
#[test]
fn l_image_en_memoire_se_pose_entiere() {
    let rouge = slint::Color::from_rgb_u8(200, 0, 0);
    let unie = |l, h| {
        let mut tampon = SharedPixelBuffer::<Rgba8Pixel>::new(l, h);
        tampon.make_mut_slice().fill(Rgba8Pixel {
            r: 200,
            g: 0,
            b: 0,
            a: 255,
        });
        Signe::Image(Image::from_rgba8_premultiplied(tampon))
    };
    for (l, h, attendus) in [(16, 16, 16 * 16), (48, 24, 48 * 24), (400, 200, 48 * 24)] {
        let glisse = dessiner(&unie(l, h), 1, 1.0, &couleurs()).unwrap();
        let vus = combien(&glisse, rouge);
        // Le bord d'une réduction se mélange au fond.
        assert!(
            (attendus - 150..=attendus).contains(&vus),
            "{l} × {h} : {vus}"
        );
    }
    // Sans canal de transparence, comme `Pixels::Opaques`.
    let rgb = SharedPixelBuffer::<slint::Rgb8Pixel>::new(4, 4);
    assert!(dessiner(&Signe::Image(Image::from_rgb8(rgb)), 1, 1.0, &couleurs()).is_some());
}

#[test]
fn chaque_famille_a_son_dessin() {
    for &nom in pictos_des_familles() {
        let attendu = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("icones/lucide-fin/{nom}.svg"));
        assert_eq!(svg_du_picto(nom), std::fs::read_to_string(attendu).unwrap());
        assert!(dessiner(&Signe::Picto(nom, DOCUMENT), 1, 1.0, &couleurs()).is_some());
    }
}

/// Celles du thème clair, et de ses pictogrammes : un document, un dossier.
fn theme_clair() -> (Couleurs, [slint::Color; 2]) {
    let couleurs = Couleurs {
        fond: slint::Color::from_rgb_u8(0xFF, 0xFF, 0xFF),
        trait_: slint::Color::from_rgb_u8(0xAC, 0xB1, 0xB8),
        pastille: slint::Color::from_rgb_u8(0x1B, 0x1D, 0x21),
        chiffres: slint::Color::from_rgb_u8(0xFF, 0xFF, 0xFF),
    };
    let document = slint::Color::from_rgb_u8(0x5A, 0x78, 0xB9);
    (
        couleurs,
        [document, slint::Color::from_rgb_u8(0x45, 0x4A, 0x52)],
    )
}

/// Des images à relire, chaque thème sur un fond sombre et un fond clair. `RECIF_IMAGES_DU_GLISSER` dit dans quel
/// dossier.
#[test]
#[ignore = "écrit des images à relire"]
fn planche() {
    let dossier = std::env::var_os("RECIF_IMAGES_DU_GLISSER").expect("le dossier des images");
    let mut vignette = SharedPixelBuffer::<Rgba8Pixel>::new(180, 120);
    for (i, p) in vignette.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = (i % 180, i / 180);
        *p = Rgba8Pixel {
            r: (x + 60) as u8,
            g: (y + 90) as u8,
            b: 160,
            a: 255,
        };
    }
    let vignette = Image::from_rgba8_premultiplied(vignette);
    let sombre = (
        couleurs(),
        [DOCUMENT, slint::Color::from_rgb_u8(0xE3, 0xE7, 0xEC)],
    );
    let themes = [("sombre", sombre), ("clair", theme_clair())];
    for (theme, (couleurs, [document, repertoire])) in themes {
        let signes = [
            (Signe::Picto("file-text", document), 1),
            (Signe::Picto("folder", repertoire), 4),
            (Signe::Picto("file-text", document), 128),
            (Signe::Image(vignette.clone()), 2500),
        ];
        for echelle in [1.0_f32, 1.5, 2.0] {
            let case = (100.0 * echelle) as u32;
            let mut planche = Pixmap::new(case * signes.len() as u32, case * 2).unwrap();
            for (rangee, gris) in [(0, 0x10), (1, 0xFF)] {
                let bande = Rect::from_xywh(
                    0.0,
                    (rangee * case) as f32,
                    planche.width() as f32,
                    case as f32,
                );
                let mut encre = Paint::default();
                encre.set_color(Color::from_rgba8(gris, gris, gris, 255));
                planche.fill_rect(bande.unwrap(), &encre, Transform::identity(), None);
                for (colonne, (signe, nombre)) in signes.iter().enumerate() {
                    let glisse = dessiner(signe, *nombre, echelle, &couleurs).unwrap().image;
                    let taille =
                        resvg::tiny_skia::IntSize::from_wh(glisse.largeur, glisse.hauteur).unwrap();
                    let image = Pixmap::from_vec(glisse.pixels, taille).unwrap();
                    planche.draw_pixmap(
                        colonne as i32 * case as i32 + 10,
                        (rangee * case) as i32 + 10,
                        image.as_ref(),
                        &PixmapPaint::default(),
                        Transform::identity(),
                        None,
                    );
                }
            }
            let nom = format!("image-du-glisser-{theme}-{}.png", (echelle * 100.0) as u32);
            let chemin = std::path::Path::new(&dossier).join(nom);
            std::fs::write(chemin, planche.encode_png().unwrap()).unwrap();
        }
    }
}
