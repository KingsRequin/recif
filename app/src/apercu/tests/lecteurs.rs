//! Les vrais lecteurs (`lecteurs::lire`), dans un dossier temporaire ou sur les médias d'essai
//! des rendus : ce que disent les métadonnées avant tout lecteur de genre, puis les lecteurs des
//! images, des GIF animés et des SVG.

use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};

use recif_apercu::com::ComDuFil;
use recif_apercu::image::decoder;
use recif_apercu::proprietes::Fiche;
use recif_core::apercu::cadrage::Region;
use recif_core::image::ImageRgba;
use slint::Rgba8Pixel;

use super::*;
use crate::ailleurs::vignettes::tests::tiff;
use crate::apercu::{image, lecteurs};

/// Lit pour de bon, avec le jeton d'une lecture que personne n'annule.
fn lire(chemin: PathBuf, genre: Genre, quoi: Quoi) -> (Result<Lu, Echec>, Vec<Info>) {
    let jeton = Jeton::new(Arc::new(AtomicU64::new(1)), 1);
    lecteurs::lire(&demande(chemin, genre, quoi), &jeton)
}

const CADRE: Quoi = contenu((600, 400));

#[test]
fn fichier_vide_dit_vide() {
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("vide.jpg");
    fs::write(&chemin, b"").unwrap();
    let (lu, infos) = lire(chemin, Genre::Image, CADRE);
    assert!(matches!(lu, Err(Echec::Vide)), "{lu:?}");
    assert!(infos.is_empty());
}

#[test]
fn fichier_disparu_dit_illisible() {
    let dossier = tempfile::tempdir().unwrap();
    let (lu, _) = lire(dossier.path().join("parti.jpg"), Genre::Image, CADRE);
    assert!(matches!(lu, Err(Echec::Illisible)), "{lu:?}");
}

#[test]
fn une_photo_se_lit_a_la_taille_du_cadre_avec_ses_infos() {
    let photo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../outils/rendus/medias/photo.jpg");
    let (lu, infos) = lire(photo.clone(), Genre::Image, CADRE);
    let Ok(Lu::Image {
        image,
        taille_reelle,
        decodee,
        ..
    }) = lu
    else {
        panic!("une image était attendue : {lu:?}");
    };
    assert_eq!((taille_reelle, decodee), ((1200, 800), (600, 400)));
    assert_eq!((image.width(), image.height()), (600, 400));
    assert_eq!(
        infos.first(),
        Some(&Info::new("Dimensions", "1200 × 800".to_owned()))
    );
    // Au zoom, la région demandée, à sa taille de sortie, sans infos.
    let region = Region {
        x: 600,
        y: 400,
        largeur: 300,
        hauteur: 200,
    };
    let (lu, infos) = lire(
        photo,
        Genre::Image,
        Quoi::Region {
            region,
            sortie: (150, 100),
        },
    );
    let Ok(Lu::Region { image, region: lue }) = lu else {
        panic!("une région était attendue : {lu:?}");
    };
    assert_eq!(lue, region);
    assert_eq!((image.width(), image.height()), (150, 100));
    assert!(infos.is_empty());
}

/// Venue d'ailleurs, une image que Windows décoderait d'un bloc a une borne (R2726) ; d'ici, elle n'en a pas.
#[test]
fn une_image_d_ailleurs_enorme_ne_se_decode_pas_ici() {
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("enorme.tif");
    fs::write(&chemin, tiff(8300)).unwrap();
    let jeton = Jeton::new(Arc::new(AtomicU64::new(1)), 1);
    let decodee = |d_ailleurs| {
        let demande = DemandeApercu {
            d_ailleurs,
            ..demande(chemin.clone(), Genre::Image, CADRE)
        };
        matches!(lecteurs::lire(&demande, &jeton).0, Ok(Lu::Image { .. }))
    };
    assert!(decodee(false));
    assert!(!decodee(true));
}

/// Lit un « essai.<extension> » fait de `octets`, comme un document Office.
fn lire_un_document(extension: &str, octets: &[u8]) -> Result<Lu, Echec> {
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join(format!("essai.{extension}"));
    fs::write(&chemin, octets).unwrap();
    lire(chemin, Genre::Office, CADRE).0
}

#[test]
fn un_faux_document_ne_va_pas_a_office() {
    for extension in ["doc", "docx", "xlsx", "pptx"] {
        let lu = lire_un_document(extension, &[0; 3000]);
        assert!(
            matches!(lu, Err(Echec::FauxDocument)),
            "{extension} : {lu:?}"
        );
    }
    let phrase = "Ce fichier n'est pas un vrai document Office.";
    assert_eq!(Echec::FauxDocument.message(), Some(phrase));
}

#[test]
fn un_document_dont_l_extension_ment_se_montre() {
    // Du RTF nommé « .doc » : Word le montre. Du texte : Récif, lui-même.
    let lu = lire_un_document("doc", br"{\rtf1 Bonjour}");
    assert!(matches!(lu, Ok(Lu::Office { .. })), "{lu:?}");
    let lu = lire_un_document("doc", "Déjà écrit.\r\nFin.".as_bytes());
    let Ok(Lu::Texte(texte)) = lu else {
        panic!("un texte était attendu : {lu:?}");
    };
    let lignes: Vec<_> = texte.lignes.iter().map(|l| l.texte.as_str()).collect();
    assert_eq!(lignes, ["Déjà écrit.", "Fin."]);
}

#[test]
fn un_dossier_n_est_pas_vide() {
    // Windows donne 0 octet à un dossier : il se parcourt quand même.
    let dossier = tempfile::tempdir().unwrap();
    let (lu, _) = lire(dossier.path().to_path_buf(), Genre::Autre, Quoi::Parcours);
    assert!(lu.is_ok(), "{lu:?}");
}

/// Un JPEG progressif de 20 000 × 20 000 dont seul l'en-tête est écrit : son décodage
/// prendrait trop de mémoire, l'aperçu le refuse sans le décoder (R342).
fn jpeg_trop_lourd(dossier: &Path) -> PathBuf {
    let mut octets = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 16];
    octets.extend_from_slice(b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
    // SOF2, progressif : 8 bits, 20 000 × 20 000, trois composantes en 4:2:0.
    octets.extend_from_slice(&[0xFF, 0xC2, 0, 17, 8]);
    octets.extend_from_slice(&20_000u16.to_be_bytes());
    octets.extend_from_slice(&20_000u16.to_be_bytes());
    octets.extend_from_slice(&[3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
    let chemin = dossier.join("immense.jpg");
    fs::write(&chemin, octets).unwrap();
    chemin
}

/// Une vignette grise de `largeur` × `hauteur`.
fn vignette_grise(largeur: u32, hauteur: u32) -> ImageRgba {
    ImageRgba {
        largeur,
        hauteur,
        pixels: vec![128; (largeur * hauteur * 4) as usize],
    }
}

#[test]
fn image_trop_lourde_montre_la_vignette_de_windows() {
    // COM en MTA, comme sur les ouvriers de l'aperçu (`lecteurs::lire` l'y entre).
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = jpeg_trop_lourd(dossier.path());
    let jeton = Jeton::new(Arc::new(AtomicU64::new(1)), 1);
    let mut demandee = None;
    let (lu, _) = image::lire_avec(
        &chemin,
        (600, 400),
        decoder(&chemin, (600, 400), 1.0, &jeton),
        Fiche::Photo,
        &jeton,
        |c, cadre| {
            demandee = Some((c.to_path_buf(), cadre));
            Some(vignette_grise(600, 400))
        },
    );
    assert_eq!(demandee, Some((chemin.clone(), (600, 400))));
    let Ok(Lu::Vignette { image, cadre }) = lu else {
        panic!("une vignette était attendue : {lu:?}");
    };
    assert_eq!(
        (image.width(), image.height(), cadre),
        (600, 400, (600, 400))
    );
    // Sans vignette de Windows, la fiche dit pourquoi.
    let (lu, _) = image::lire_avec(
        &chemin,
        (600, 400),
        decoder(&chemin, (600, 400), 1.0, &jeton),
        Fiche::Photo,
        &jeton,
        |_, _| None,
    );
    assert!(matches!(lu, Err(Echec::TropGros)), "{lu:?}");
    // Un autre sujet est choisi pendant que Windows la fait : annulée.
    let courante = Arc::new(AtomicU64::new(1));
    let jeton = Jeton::new(Arc::clone(&courante), 1);
    let (lu, infos) = image::lire_avec(
        &chemin,
        (600, 400),
        decoder(&chemin, (600, 400), 1.0, &jeton),
        Fiche::Photo,
        &jeton,
        |_, _| {
            courante.store(2, Ordering::Release);
            Some(vignette_grise(600, 400))
        },
    );
    assert!(matches!(lu, Err(Echec::Annule)), "{lu:?}");
    assert!(infos.is_empty());
}

#[test]
fn image_qui_se_decode_ne_demande_pas_de_vignette() {
    let _com = ComDuFil::initialiser().unwrap();
    let photo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../outils/rendus/medias/photo.jpg");
    let jeton = Jeton::new(Arc::new(AtomicU64::new(1)), 1);
    let (lu, _) = image::lire_avec(
        &photo,
        (600, 400),
        decoder(&photo, (600, 400), 1.0, &jeton),
        Fiche::Photo,
        &jeton,
        |_, _| panic!("une image qui se décode n'a pas besoin de sa vignette"),
    );
    assert!(matches!(lu, Ok(Lu::Image { .. })), "{lu:?}");
}

/// Un média d'essai des rendus.
fn media(nom: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../outils/rendus/medias")
        .join(nom)
}

#[test]
fn un_gif_anime_se_lit_en_animation() {
    // 160 × 120, douze images de 80 ms : à leur taille dans un cadre plus grand.
    let (lu, infos) = lire(media("anime.gif"), Genre::Animation, CADRE);
    let Ok(Lu::Animation {
        images,
        delais_ms,
        taille_reelle,
        voulue,
        complete,
        suite: None,
    }) = lu
    else {
        panic!("une animation était attendue : {lu:?}");
    };
    assert_eq!((taille_reelle, complete), ((160, 120), true));
    assert_eq!(voulue, (160, 120));
    assert_eq!(delais_ms, [80; 12]);
    assert!(images.iter().all(|i| (i.width(), i.height()) == (160, 120)));
    // La bille se déplace : deux images voisines diffèrent.
    assert_ne!(images[0].as_bytes(), images[1].as_bytes());
    assert_eq!(infos, [Info::new("Dimensions", "160 × 120".to_owned())]);
}

/// Le plus petit GIF, sans sa fin (`;`) : un pixel rouge, une seule image.
const UN_PIXEL_ROUGE: [u8; 34] = [
    0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 1, 0, 1, 0, 0x80, 0, 0, 0xFF, 0, 0, 0, 0, 0, 0x2C, 0, 0, 0,
    0, 1, 0, 1, 0, 0, 2, 2, 0x44, 1, 0,
];

/// Lit le GIF `octets` comme le fait l'aperçu, et rend ce qui se lit comme une image : son
/// image et ses infos.
fn lire_un_gif_fixe(octets: &[u8]) -> (SharedPixelBuffer<Rgba8Pixel>, (u32, u32), Vec<Info>) {
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("fixe.gif");
    fs::write(&chemin, octets).unwrap();
    let (lu, infos) = lire(chemin, Genre::Animation, CADRE);
    let Ok(Lu::Image {
        image,
        taille_reelle,
        ..
    }) = lu
    else {
        panic!("une image était attendue : {lu:?}");
    };
    (image, taille_reelle, infos)
}

#[test]
fn un_gif_d_une_seule_image_se_lit_comme_une_image() {
    let (image, taille_reelle, infos) = lire_un_gif_fixe(&[&UN_PIXEL_ROUGE[..], b";"].concat());
    assert_eq!(taille_reelle, (1, 1));
    assert_eq!(image.as_bytes(), [255, 0, 0, 255]);
    // Une seule ligne d'infos, celle que son genre réserve sous le média (R350).
    assert_eq!(infos, [Info::new("Dimensions", "1 × 1".to_owned())]);
}

#[test]
fn un_gif_dont_la_seconde_image_est_coupee_se_lit_comme_une_image() {
    // Deux images annoncées, la seconde coupée dans ses données : une seule se compose, il se
    // zoome comme une image.
    let seconde_coupee = [0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x44];
    let (image, taille_reelle, infos) =
        lire_un_gif_fixe(&[&UN_PIXEL_ROUGE[..], &seconde_coupee].concat());
    assert_eq!(taille_reelle, (1, 1));
    assert_eq!(image.as_bytes(), [255, 0, 0, 255]);
    assert_eq!(infos, [Info::new("Dimensions", "1 × 1".to_owned())]);
}

#[test]
fn un_svg_remplit_son_cadre_et_sa_region_se_redessine() {
    // 320 × 120 unités, dessinées à la largeur du cadre de 600 × 400.
    let (lu, infos) = lire(media("logo.svg"), Genre::Vectoriel, CADRE);
    let Ok(Lu::Image {
        image,
        taille_reelle,
        decodee,
        ..
    }) = lu
    else {
        panic!("une image était attendue : {lu:?}");
    };
    assert_eq!((taille_reelle, decodee), ((320, 120), (600, 225)));
    assert_eq!((image.width(), image.height()), (600, 225));
    assert_eq!(infos, [Info::new("Dimensions", "320 × 120".to_owned())]);
    // Zoomé, la région se redessine par resvg à sa taille de sortie.
    let region = Region {
        x: 160,
        y: 0,
        largeur: 80,
        hauteur: 60,
    };
    let (lu, infos) = lire(
        media("logo.svg"),
        Genre::Vectoriel,
        Quoi::Region {
            region,
            sortie: (240, 180),
        },
    );
    let Ok(Lu::Region { image, region: lue }) = lu else {
        panic!("une région était attendue : {lu:?}");
    };
    assert_eq!(lue, region);
    assert_eq!((image.width(), image.height()), (240, 180));
    assert!(infos.is_empty());
}

#[test]
fn un_dessin_reduit_garde_la_taille_voulue() {
    // Seize calques emboîtés passent la garde à 3 712 × 1 856 : il se dessine plus petit (R379).
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("calques.svg");
    let (debut, fin) = ("<g opacity=\"0.9\">".repeat(16), "</g>".repeat(16));
    fs::write(
        &chemin,
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 50\">{debut}\
             <rect width=\"100\" height=\"50\" fill=\"red\"/>\
             <rect width=\"50\" height=\"50\" fill=\"blue\"/>{fin}</svg>"
        ),
    )
    .unwrap();
    let cadre = CadreDeLecture {
        voulu: (3712, 2104),
        au_moins: (507, 714),
    };
    let quoi = Quoi::Contenu {
        cadre,
        echelle: Echelle::new(1.0),
    };
    let (lu, _) = lire(chemin, Genre::Vectoriel, quoi);
    let Ok(Lu::Image {
        voulue, decodee, ..
    }) = lu
    else {
        panic!("un dessin était attendu : {lu:?}");
    };
    assert_eq!(voulue, (3712, 1856));
    assert!(decodee.0 < voulue.0, "{decodee:?}");
}

/// Windows lirait « a.txt » pour « a.txt. » : rien ne se montre, plutôt que lui.
#[test]
fn un_nom_que_windows_change_ne_montre_pas_son_voisin() {
    let dossier = tempfile::tempdir().unwrap();
    fs::write(dossier.path().join("a.txt"), "le voisin").unwrap();
    fs::create_dir(dossier.path().join("d")).unwrap();
    for (nom, genre, quoi) in [
        ("a.txt.", Genre::Texte, CADRE),
        ("d.", Genre::Autre, Quoi::Parcours),
        ("d.", Genre::Autre, Quoi::Taille),
    ] {
        let (lu, infos) = lire(dossier.path().join(nom), genre, quoi);
        assert!(matches!(lu, Err(Echec::Illisible)), "{nom} : {lu:?}");
        assert!(infos.is_empty(), "{nom}");
    }
}
