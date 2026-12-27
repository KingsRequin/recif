//! Ce que les en-têtes disent du décodage, sans WIC : des en-têtes faits à la main.

use std::io::Cursor;

use super::*;
use crate::image::tests::fabriques::{entete_jpeg, entete_png};

fn memoire(octets: &[u8]) -> Option<u64> {
    memoire_du_decodage(&mut Cursor::new(octets)).unwrap()
}

#[test]
fn png_entrelace_compte_ses_lignes_brutes() {
    // 20 000 × 20 000 en RGBA de 8 bits : 1,6 milliard d'octets.
    assert_eq!(memoire(&entete_png(true)), Some(1_600_000_000));
    // Entrelacé ou non, selon l'octet 28 ; un PNG ordinaire se lit par bandes.
    assert_eq!(memoire(&entete_png(false)), None);
    // En niveaux de gris de 16 bits (type 0) : deux octets par pixel.
    let mut gris = entete_png(true);
    gris[24] = 16;
    gris[25] = 0;
    assert_eq!(memoire(&gris), Some(800_000_000));
    // Tronqué avant la fin de son IHDR : rien à dire.
    assert_eq!(memoire(&entete_png(true)[..20]), None);
}

#[test]
fn jpeg_progressif_compte_ses_coefficients() {
    // 4:2:0 : la luminance a 2 500 × 2 500 blocs, chaque chrominance 1 250 × 1 250 ; 128 octets
    // par bloc. 1,2 milliard d'octets, 3 par pixel.
    assert_eq!(memoire(&entete_jpeg(0xC2)), Some(1_200_000_000));
    // Ordinaire (SOF0) : lu par bandes.
    assert_eq!(memoire(&entete_jpeg(0xC0)), None);
    // En 4:4:4, deux fois plus.
    let mut plein = entete_jpeg(0xC2);
    let n = plein.len();
    plein[n - 8] = 0x11;
    assert_eq!(memoire(&plein), Some(2_400_000_000));
    // Des octets de remplissage `FF` avant un marqueur, et un segment APP1 de plus : sautés.
    let mut long = vec![0xFF, 0xD8, 0xFF, 0xFF, 0xE1, 0, 6, 1, 2, 3, 4];
    long.extend_from_slice(&entete_jpeg(0xC2)[2..]);
    assert_eq!(memoire(&long), Some(1_200_000_000));
    // Les données (SOS) avant toute image, un fichier tronqué ou autre chose : rien à dire.
    assert_eq!(memoire(&[0xFF, 0xD8, 0xFF, 0xDA, 0, 2]), None);
    assert_eq!(memoire(&entete_jpeg(0xC2)[..12]), None);
    assert_eq!(memoire(b"GIF89a"), None);
    assert_eq!(memoire(&[]), None);
}

#[test]
fn la_garde_laisse_passer_ce_qui_tient() {
    // Un JPEG progressif de 6 000 × 6 000 en 4:2:0 (108 Mo) passe ; 8 000 × 6 000 (144 Mo),
    // non.
    let jpeg = |l: u16, h: u16| {
        let mut octets = entete_jpeg(0xC2);
        let i = octets.len() - 14;
        octets[i..i + 2].copy_from_slice(&h.to_be_bytes());
        octets[i + 2..i + 4].copy_from_slice(&l.to_be_bytes());
        memoire(&octets).unwrap()
    };
    assert!(jpeg(6_000, 6_000) <= MEMOIRE_AU_PLUS);
    assert!(jpeg(8_000, 6_000) > MEMOIRE_AU_PLUS);
}

/// Un GIF de 20 000 × 20 000, sa palette globale de deux couleurs, une extension de commentaire
/// puis le descripteur de sa première image, entrelacée ou non.
fn entete_gif(entrelacee: bool) -> Vec<u8> {
    let mut octets = b"GIF89a".to_vec();
    octets.extend_from_slice(&[0x20, 0x4E, 0x20, 0x4E, 0x80, 0, 0, 0, 0, 0, 255, 255, 255]);
    octets.extend_from_slice(&[0x21, 0xFE, 3, b'a', b'b', b'c', 0]);
    octets.extend_from_slice(&[0x21, 0xF9, 4, 0, 8, 0, 0, 0]);
    let drapeaux = if entrelacee { 0x40 } else { 0 };
    octets.extend_from_slice(&[0x2C, 0, 0, 0, 0, 0x20, 0x4E, 0x20, 0x4E, drapeaux, 2]);
    octets
}

#[test]
fn gif_entrelace_compte_ses_indices() {
    // WIC garde un octet par pixel de la première image jusqu'à sa dernière passe (388 Mo au
    // plus haut mesurés pour 20 000 × 20 000) ; ordinaire, il la lit par bandes (6 Mo).
    assert_eq!(memoire(&entete_gif(true)), Some(400_000_000));
    assert_eq!(memoire(&entete_gif(false)), None);
    // En GIF87a aussi ; tronqué avant son descripteur, ou sans image : rien à dire.
    let mut ancien = entete_gif(true);
    ancien[4] = b'7';
    assert_eq!(memoire(&ancien), Some(400_000_000));
    assert_eq!(memoire(&entete_gif(true)[..30]), None);
    assert_eq!(memoire(b"GIF89a\x01\x00\x01\x00\x00\x00\x00\x3B"), None);
}
