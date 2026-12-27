use std::path::PathBuf;

use recif_core::apercu::Jeton;

use super::*;
use crate::com::ComDuFil;
use crate::image::decoder;

fn media(nom: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../outils/rendus/medias")
        .join(nom)
}

fn info(libelle: &'static str, valeur: &str) -> Info {
    Info::new(libelle, valeur.to_owned())
}

/// L'image `nom` des médias d'essai, décodée comme le fait l'aperçu.
fn lue(nom: &str) -> ImageLue {
    decoder(
        &media(nom),
        (600, 600),
        1.0,
        &Jeton::new(Default::default(), 0),
    )
    .expect("lue")
}

#[test]
fn infos_de_la_photo() {
    let _com = ComDuFil::initialiser().unwrap();
    // `photo.jpg` n'a pas d'objectif dans ses données EXIF : pas de ligne Objectif. La date est
    // celle que l'appareil a écrite (« 2026:07:14 18:32:05 »), lue par WIC avec l'image.
    let attendues = vec![
        info("Dimensions", "1200 × 800"),
        info("Prise le", "14/07/2026 à 18:32"),
        info("Appareil", "Canon EOS R6"),
        info("Prise de vue", "1/250 s, f/2,8, ISO 100, 35 mm"),
    ];
    let photo = lue("photo.jpg");
    assert_eq!(photo.prise_le.map(|d| (d.heure, d.minute)), Some((18, 32)));
    assert_eq!(
        infos_d_une_image(&media("photo.jpg"), Some(&photo), Fiche::Photo),
        attendues
    );
    // Sans image lue (WIC ne l'a pas décodée), le système de propriétés donne la taille et la
    // date.
    assert_eq!(
        infos_d_une_image(&media("photo.jpg"), None, Fiche::Photo),
        attendues
    );
}

#[test]
fn fiche_des_seules_dimensions() {
    // Un GIF n'a qu'une ligne lue (R350) : ses dimensions, de WIC ou du système de propriétés.
    let _com = ComDuFil::initialiser().unwrap();
    let attendues = vec![info("Dimensions", "1200 × 800")];
    let photo = lue("photo.jpg");
    for lue in [Some(&photo), None] {
        assert_eq!(
            infos_d_une_image(&media("photo.jpg"), lue, Fiche::Dimensions),
            attendues
        );
    }
}

#[test]
fn dimensions_d_un_portrait_telles_qu_on_le_voit() {
    // 1200 × 800 stockés, orientation 6 : vu 800 × 1200.
    let _com = ComDuFil::initialiser().unwrap();
    assert_eq!(
        infos_d_une_image(
            &media("portrait.jpg"),
            Some(&lue("portrait.jpg")),
            Fiche::Photo
        ),
        vec![info("Dimensions", "800 × 1200")]
    );
}

#[test]
fn rien_pour_un_fichier_absent() {
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    assert_eq!(
        infos_d_une_image(&dossier.path().join("parti.jpg"), None, Fiche::Photo),
        []
    );
}

#[test]
fn appareil_avec_sa_marque_quand_le_modele_ne_la_dit_pas() {
    assert_eq!(
        appareil(Some("Canon"), Some("Canon EOS R6")),
        Some("Canon EOS R6".into())
    );
    assert_eq!(
        appareil(Some("NIKON CORPORATION"), Some("NIKON D850")),
        Some("NIKON D850".into())
    );
    assert_eq!(
        appareil(Some("Apple"), Some("iPhone 15 Pro")),
        Some("Apple iPhone 15 Pro".into())
    );
    assert_eq!(appareil(None, Some("SM-S918B")), Some("SM-S918B".into()));
    assert_eq!(appareil(Some("Apple"), None), None);
}

#[test]
fn prise_de_vue_seulement_ce_qui_est_connu() {
    assert_eq!(
        prise_de_vue(Some(1.0 / 250.0), Some(2.8), Some(100), Some(35.0)),
        Some("1/250 s, f/2,8, ISO 100, 35 mm".into())
    );
    assert_eq!(
        prise_de_vue(None, Some(1.8), None, Some(6.86)),
        Some("f/1,8, 6,9 mm".into())
    );
    assert_eq!(prise_de_vue(None, None, None, None), None);
}

#[test]
fn infos_de_la_video() {
    let _com = ComDuFil::initialiser().unwrap();
    let (film, infos) = infos_d_une_video(&media("extrait.mp4"));
    let attendu = Film {
        taille: Some((640, 360)),
        duree: 2.0,
    };
    assert_eq!(film, attendu);
    assert_eq!(
        infos,
        [
            info("Durée", "2 s"),
            info("Dimensions", "640 × 360"),
            info("Format", "H.264"),
            info("Images par seconde", "25 images/s"),
        ]
    );
}

#[test]
fn infos_du_son() {
    let _com = ComDuFil::initialiser().unwrap();
    let (duree, infos) = infos_d_un_son(&media("chanson.mp3"));
    assert!((duree - 4.0).abs() < 0.1, "{duree}");
    assert_eq!(infos, [info("Durée", "4 s"), info("Débit", "96 kbit/s")]);
    let rien = (0.0, Vec::new());
    assert_eq!(infos_d_un_son(&media("notes.txt")), rien);
}

#[test]
fn un_fichier_qui_n_est_pas_une_video_n_a_pas_d_infos() {
    let _com = ComDuFil::initialiser().unwrap();
    let rien = (Film::default(), Vec::new());
    assert_eq!(infos_d_une_video(&media("notes.txt")), rien);
}

#[test]
fn codages_nommes() {
    let quatre = |lettres: &[u8; 4]| codage(u32::from_le_bytes(*lettres));
    for (lettres, nom) in [
        (b"H264", "H.264"),
        (b"avc1", "H.264"),
        (b"HEVC", "H.265 (HEVC)"),
        (b"hvc1", "H.265 (HEVC)"),
        (b"AV01", "AV1"),
        (b"VP90", "VP9"),
        (b"mp4v", "MPEG-4"),
        (b"XVID", "XVID"),
        (b"MJPG", "MJPG"),
    ] {
        assert_eq!(quatre(lettres).as_deref(), Some(nom));
    }
    assert_eq!(
        quatre(b"\0\x01ab"),
        None,
        "des octets qui ne sont pas des lettres"
    );
}

#[test]
fn une_video_se_mesure_telle_qu_on_la_voit() {
    let vue = |pixel, angle| vue_a_l_ecran((1920, 1080), pixel, angle);
    assert_eq!(vue((1, 1), 0), (1920, 1080));
    assert_eq!(vue((1, 1), 90), (1080, 1920), "un téléphone tenu debout");
    assert_eq!(vue((1, 1), 270), (1080, 1920));
    assert_eq!(vue((1, 1), 180), (1920, 1080));
    // DVD : 720 × 576 en 16:9, des pixels plus larges que hauts.
    assert_eq!(vue_a_l_ecran((720, 576), (64, 45), 0), (1024, 576));
    assert_eq!(vue((0, 0), 0), (1920, 1080), "un rapport inconnu");
}
