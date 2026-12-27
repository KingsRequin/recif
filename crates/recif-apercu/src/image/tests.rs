//! Les essais du lecteur des images : de vraies images, faites par l'essai dans un dossier
//! temporaire (`fabriques`), ou les médias d'essai des rendus (`outils/rendus/medias/`). Les
//! mesures de la mémoire sont dans `mesures`.

pub(crate) mod fabriques;
pub(crate) mod mesures;

use std::fs;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use windows::Win32::Graphics::Imaging::{GUID_WICPixelFormat32bppRGBA, IWICBitmapSource, WICRect};
use windows::core::Interface;

use self::fabriques::{
    damier, degrade, entete_jpeg, entete_png, jpeg_progressif, media, png, png_entrelace, tiff,
};
use super::*;
use crate::com::ComDuFil;

/// Le portrait d'essai : 1200 × 800 stockés, orientation EXIF 6 ; quatre quarts rouge, vert,
/// bleu et blanc dans le repère stocké (`outils/rendus/medias/fabriquer.py`).
const ROUGE: [u8; 4] = [220, 40, 40, 255];
const VERT: [u8; 4] = [40, 180, 70, 255];
const BLEU: [u8; 4] = [40, 80, 220, 255];
const BLANC: [u8; 4] = [245, 245, 245, 255];

/// Un jeton que rien ne périme.
fn jeton() -> Jeton {
    Jeton::new(Default::default(), 0)
}

fn pixel(image: &ImageRgba, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * image.largeur + x) * 4) as usize;
    image.pixels[i..i + 4].try_into().unwrap()
}

fn proche(a: [u8; 4], b: [u8; 4], ecart: u8) -> bool {
    a.iter().zip(b).all(|(&x, y)| x.abs_diff(y) <= ecart)
}

#[test]
fn grande_image_decodee_a_la_taille_du_cadre() {
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("grande.png");
    png(&chemin, 6000, 4000, |x, y| {
        [(x % 251) as u8, (y % 241) as u8, 90, 255]
    });
    let lue = decoder(&chemin, (600, 600), 1.0, &jeton()).expect("lue");
    assert_eq!(lue.taille_reelle, (6000, 4000));
    assert_eq!((lue.image.largeur, lue.image.hauteur), (600, 400));
    assert_eq!(lue.image.pixels.len(), 600 * 400 * 4);
    // Les mêmes octets, gardés en mémoire (le PDF de la tâche 10).
    let lue = decoder_octets(&fs::read(&chemin).unwrap(), (300, 300), 1.0, &jeton()).expect("lue");
    assert_eq!(lue.taille_reelle, (6000, 4000));
    assert_eq!((lue.image.largeur, lue.image.hauteur), (300, 200));
}

#[test]
fn orientation_exif_appliquee() {
    let _com = ComDuFil::initialiser().unwrap();
    let lue = decoder(&media("portrait.jpg"), (600, 600), 1.0, &jeton()).expect("lue");
    assert_eq!(lue.taille_reelle, (800, 1200));
    assert_eq!((lue.image.largeur, lue.image.hauteur), (400, 600));
    // Un quart de tour à droite : le quart stocké en bas à gauche est vu en haut à gauche.
    for ((x, y), couleur, quart) in [
        ((100, 150), BLEU, "en haut à gauche"),
        ((300, 150), ROUGE, "en haut à droite"),
        ((100, 450), BLANC, "en bas à gauche"),
        ((300, 450), VERT, "en bas à droite"),
    ] {
        let p = pixel(&lue.image, x, y);
        assert!(
            proche(p, couleur, 8),
            "{quart} : {p:?} au lieu de {couleur:?}"
        );
    }
}

#[test]
fn pixels_premultiplies() {
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("voile.png");
    png(&chemin, 4, 4, |_, _| [255, 0, 0, 128]);
    let lue = decoder(&chemin, (600, 600), 1.0, &jeton()).expect("lue");
    let p = pixel(&lue.image, 1, 1);
    assert!(proche(p, [128, 0, 0, 128], 1), "{p:?}");
}

#[test]
fn region_decodee_aux_pixels_reels() {
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("damier.png");
    png(&chemin, 3000, 2000, damier);
    let region = Region {
        x: 1000,
        y: 1000,
        largeur: 500,
        hauteur: 400,
    };
    let image = decoder_region(&chemin, region, (500, 400), &jeton()).expect("région");
    assert_eq!((image.largeur, image.hauteur), (500, 400));
    for (x, y) in [(0, 0), (50, 50), (99, 0), (100, 0), (150, 250), (499, 399)] {
        assert_eq!(
            pixel(&image, x, y),
            damier(1000 + x, 1000 + y),
            "({x}, {y})"
        );
    }
    // Réduite de moitié : chaque case de 50 px garde sa couleur en son milieu.
    let moitie = decoder_region(&chemin, region, (250, 200), &jeton()).expect("région");
    assert_eq!((moitie.largeur, moitie.hauteur), (250, 200));
    for (x, y) in [(25, 25), (75, 25), (125, 175), (225, 125)] {
        let p = pixel(&moitie, x, y);
        let attendu = damier(1000 + 2 * x, 1000 + 2 * y);
        assert!(
            proche(p, attendu, 8),
            "({x}, {y}) : {p:?} au lieu de {attendu:?}"
        );
    }
}

#[test]
fn region_d_un_portrait_dans_le_repere_oriente() {
    let _com = ComDuFil::initialiser().unwrap();
    let coin = Region {
        x: 0,
        y: 0,
        largeur: 100,
        hauteur: 100,
    };
    let image = decoder_region(&media("portrait.jpg"), coin, (100, 100), &jeton()).expect("région");
    assert_eq!((image.largeur, image.hauteur), (100, 100));
    // Le quart vu en haut à gauche est le bleu, non le rouge stocké en haut à gauche.
    let p = pixel(&image, 50, 50);
    assert!(proche(p, BLEU, 8), "{p:?}");
    // Une région allongée garde son sens : 200 de large sur 50 de haut, vue en haut à droite
    // (le rouge).
    let bande = Region {
        x: 500,
        y: 100,
        largeur: 200,
        hauteur: 50,
    };
    let image = decoder_region(&media("portrait.jpg"), bande, (100, 25), &jeton()).expect("région");
    assert_eq!((image.largeur, image.hauteur), (100, 25));
    let p = pixel(&image, 50, 12);
    assert!(proche(p, ROUGE, 8), "{p:?}");
}

#[test]
fn codec_absent_rend_sans_lecteur() {
    assert_eq!(
        echec_de_wic(HRESULT(0x8898_2F50_u32 as i32)),
        Echec::SansLecteur
    );
    assert_eq!(
        echec_de_wic(HRESULT(0x8000_4005_u32 as i32)),
        Echec::Illisible
    );
    // Un fichier d'une extension qu'aucun codec installé ne lit (un HEIC sans son extension
    // Windows) garde sa fiche.
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("x.sanscodec");
    fs::write(&chemin, [0u8, 1, 2, 3, 4, 5, 6, 7]).unwrap();
    assert_eq!(
        decoder(&chemin, (600, 600), 1.0, &jeton()).err(),
        Some(Echec::SansLecteur)
    );
}

#[test]
fn image_corrompue_dit_illisible() {
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("x.jpg");
    fs::write(&chemin, "pas une image").unwrap();
    assert_eq!(
        decoder(&chemin, (600, 600), 1.0, &jeton()).err(),
        Some(Echec::Illisible)
    );
    // Un JPEG réduit à ses 200 premiers octets : son en-tête, sans image.
    let tronque = dossier.path().join("tronque.jpg");
    let octets = fs::read(media("photo.jpg")).unwrap();
    fs::write(&tronque, &octets[..200]).unwrap();
    assert_eq!(
        decoder(&tronque, (600, 600), 1.0, &jeton()).err(),
        Some(Echec::Illisible)
    );
}

#[test]
fn extension_qui_ment_dit_illisible() {
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    // WIC lit le contenu : un PNG nommé « x.jpg » se lit.
    let png_nomme_jpg = dossier.path().join("x.jpg");
    png(&png_nomme_jpg, 20, 10, |_, _| [10, 200, 30, 255]);
    let lue = decoder(&png_nomme_jpg, (600, 600), 1.0, &jeton()).expect("lue");
    assert_eq!(lue.taille_reelle, (20, 10));
    // Un texte nommé « x.png » est illisible.
    let texte = dossier.path().join("x.png");
    fs::write(&texte, "bonjour").unwrap();
    assert_eq!(
        decoder(&texte, (600, 600), 1.0, &jeton()).err(),
        Some(Echec::Illisible)
    );
}

#[test]
fn chaque_orientation_tourne_comme_le_repere_le_dit() {
    // Une image de 7 × 5 dont chaque pixel dit sa place : orientée par WIC, le pixel vu en
    // `(x, y)` doit être celui que `region_stockee` désigne pour la région 1 × 1 en `(x, y)`.
    let _com = ComDuFil::initialiser().unwrap();
    let wic = fabrique().expect("fabrique");
    let (l, h) = (7u32, 5u32);
    let mut octets = Vec::new();
    for y in 0..h {
        for x in 0..l {
            octets.extend_from_slice(&[x as u8, y as u8, 0, 255]);
        }
    }
    // SAFETY: le tampon local vit pendant l'appel ; WIC en fait une copie.
    let bitmap =
        unsafe { wic.CreateBitmapFromMemory(l, h, &GUID_WICPixelFormat32bppRGBA, l * 4, &octets) }
            .unwrap();
    let source: IWICBitmapSource = bitmap.cast().unwrap();
    for orientation in 1..=8u16 {
        let vu = if cotes_echanges(orientation) {
            (h, l)
        } else {
            (l, h)
        };
        let orientee = orienter(&wic, &source, orientation).expect("orientée");
        let mut pixels = vec![0u8; (vu.0 * vu.1 * 4) as usize];
        let tout = WICRect {
            X: 0,
            Y: 0,
            Width: vu.0 as i32,
            Height: vu.1 as i32,
        };
        // SAFETY: le tampon local a la taille de l'image orientée.
        unsafe { orientee.CopyPixels(&tout, vu.0 * 4, &mut pixels) }.unwrap();
        for y in 0..vu.1 {
            for x in 0..vu.0 {
                let un = Region {
                    x,
                    y,
                    largeur: 1,
                    hauteur: 1,
                };
                let stocke = region_stockee(un, orientation, (l, h));
                let i = ((y * vu.0 + x) * 4) as usize;
                assert_eq!(
                    (u32::from(pixels[i]), u32::from(pixels[i + 1])),
                    (stocke.x, stocke.y),
                    "orientation {orientation}, pixel vu ({x}, {y})"
                );
            }
        }
    }
}

#[test]
fn petite_image_agrandie_par_wic_a_l_echelle() {
    // 100 × 50, à l'échelle 1,5 : décodée sur ses 150 × 75 pixels de l'écran, en bicubique.
    // Au plus proche, 100 valeurs se répéteraient sur 150 pixels ; le bicubique en fait presque
    // autant que de pixels.
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("petite.png");
    png(&chemin, 100, 50, |x, _| [(x * 2) as u8, 60, 90, 255]);
    let lue = decoder(&chemin, (600, 600), 1.5, &jeton()).expect("lue");
    assert_eq!(lue.taille_reelle, (100, 50));
    assert_eq!((lue.image.largeur, lue.image.hauteur), (150, 75));
    let mut rouges: Vec<u8> = (0..150).map(|x| pixel(&lue.image, x, 37)[0]).collect();
    assert!(rouges.windows(2).all(|p| p[0] <= p[1]), "{rouges:?}");
    rouges.dedup();
    assert!(rouges.len() > 130, "{} valeurs : {rouges:?}", rouges.len());
}

#[test]
fn region_agrandie_aux_pixels_de_l_ecran() {
    // 100 × 80 pixels réels à 400 % : 400 × 320, agrandis en bicubique. La frontière de deux
    // cases du damier (x = 1000 réel, 200 dans la sortie) passe par des teintes mêlées, que le
    // plus proche ne ferait jamais ; loin d'elle, chaque case garde sa couleur.
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("damier.png");
    png(&chemin, 3000, 2000, damier);
    let region = Region {
        x: 950,
        y: 920,
        largeur: 100,
        hauteur: 60,
    };
    let image = decoder_region(&chemin, region, (400, 240), &jeton()).expect("région");
    assert_eq!((image.largeur, image.hauteur), (400, 240));
    assert!(proche(pixel(&image, 100, 200), damier(975, 970), 2));
    assert!(proche(pixel(&image, 300, 200), damier(1025, 970), 2));
    let meles = (190..210)
        .map(|x| pixel(&image, x, 200)[0])
        .filter(|&r| (40..190).contains(&r))
        .count();
    assert!(meles >= 2, "aucune teinte mêlée à la frontière");
}

#[test]
fn jeton_perime_arrete_la_lecture() {
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("grande.png");
    png(&chemin, 2000, 1500, damier);
    let perime = Jeton::new(Arc::new(AtomicU64::new(1)), 0);
    assert_eq!(
        decoder(&chemin, (600, 600), 1.0, &perime).err(),
        Some(Echec::Annule)
    );
    let region = Region {
        x: 0,
        y: 0,
        largeur: 400,
        hauteur: 300,
    };
    assert_eq!(
        decoder_region(&chemin, region, (400, 300), &perime).err(),
        Some(Echec::Annule)
    );
}

#[test]
fn l_image_se_renomme_pendant_sa_lecture() {
    // Récif ouvre le fichier sans rien interdire : on le renomme pendant que WIC le lit, et la
    // lecture finit sur le fichier ouvert.
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("photo.png");
    png(&chemin, 400, 300, damier);
    let wic = fabrique().expect("fabrique");
    let ouverte = ouvrir(&wic, &chemin).expect("ouverte");
    let autre = dossier.path().join("renommee.png");
    fs::rename(&chemin, &autre).expect("renommée pendant la lecture");
    let lue = decoder_entiere(&wic, &ouverte, (400, 300), 1.0, &jeton()).expect("lue");
    assert_eq!(pixel(&lue.image, 150, 50), damier(150, 50));
    drop(ouverte);
    fs::remove_file(&autre).expect("effacée une fois lue");
}

#[test]
fn progressif_et_entrelace_se_lisent_sous_la_garde() {
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let progressif = dossier.path().join("progressif.jpg");
    jpeg_progressif(&progressif, 600);
    let lue = decoder(&progressif, (300, 300), 1.0, &jeton()).expect("lue");
    assert_eq!((lue.image.largeur, lue.image.hauteur), (300, 300));
    assert!(proche(
        pixel(&lue.image, 150, 75),
        degrade(300, 150, 600),
        10
    ));
    let entrelace = dossier.path().join("entrelace.png");
    png_entrelace(&entrelace, 300);
    let lue = decoder(&entrelace, (300, 300), 1.0, &jeton()).expect("lue");
    for (x, y) in [(0, 0), (17, 3), (299, 299), (150, 77)] {
        assert_eq!(pixel(&lue.image, x, y), degrade(x, y, 300), "({x}, {y})");
    }
}

#[test]
fn geant_progressif_ou_entrelace_refuse_d_apres_son_en_tete() {
    // Les seuls en-têtes de 20 000 × 20 000 : refusés avant WIC (R342), quand l'image entière
    // ne l'est pas (elle se lirait par bandes, et ici, sans données, serait illisible).
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    for (nom, octets, attendu) in [
        ("entrelace.png", entete_png(true), Echec::TropGros),
        ("simple.png", entete_png(false), Echec::Illisible),
        ("progressif.jpg", entete_jpeg(0xC2), Echec::TropGros),
        ("simple.jpg", entete_jpeg(0xC0), Echec::Illisible),
    ] {
        let chemin = dossier.path().join(nom);
        fs::write(&chemin, &octets).unwrap();
        assert_eq!(
            decoder(&chemin, (600, 600), 1.0, &jeton()).err(),
            Some(attendu),
            "{nom}"
        );
        assert_eq!(
            decoder_octets(&octets, (600, 600), 1.0, &jeton()).err(),
            Some(attendu),
            "{nom} en mémoire"
        );
    }
}

/// WIC décode un TIFF, un HEIC ou un WebP comme il l'entend : la borne en juge sur sa taille. Lue par bandes, une image n'en dépend pas.
#[test]
fn une_image_d_un_bloc_tient_sous_sa_borne() {
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let lire = |nom: &str, octets: &[u8], memoire| {
        let chemin = dossier.path().join(nom);
        fs::write(&chemin, octets).unwrap();
        let ici = decoder_sous(&chemin, (60, 60), 1.0, memoire, &jeton());
        let en_memoire = decoder_octets_sous(octets, (60, 60), 1.0, memoire, &jeton());
        [ici, en_memoire].map(|lue| lue.map(|lue| lue.taille_reelle))
    };
    let octets = tiff(3000);
    let entiere = 3000 * 3000 * 4;
    assert_eq!(lire("a.tif", &octets, entiere), [Ok((3000, 3000)); 2]);
    assert_eq!(
        lire("a.tif", &octets, entiere - 1),
        [Err(Echec::TropGros); 2]
    );
    let chemin = dossier.path().join("a.png");
    png(&chemin, 400, 300, damier);
    let octets = fs::read(&chemin).unwrap();
    assert_eq!(lire("b.png", &octets, 1), [Ok((400, 300)); 2]);
}
