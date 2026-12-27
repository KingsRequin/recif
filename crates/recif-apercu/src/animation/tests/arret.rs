//! L'arrêt vu pendant que le décodeur saute les blocs d'un GIF qui n'en finit pas.

use std::fs::{self, File};
use std::io::Seek;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use super::*;

/// Les octets de blocs sans image que le GIF de l'essai porte après sa première image.
const BLOCS: usize = 256 * 1024;

/// Écrit un GIF de deux images, dont celle de rang `rang` suit [`BLOCS`] octets de commentaires.
fn a_longs_blocs(chemin: &Path, rang: usize) {
    let images = [1, 2].map(|i| unie((0, 0, 8, 8), i, Keep, 8));
    ecrire_gif(chemin, (8, 8), &PALETTE, images);
    let octets = fs::read(chemin).unwrap();
    // Chaque image commence par son extension de contrôle.
    let debut = (0..octets.len())
        .filter(|&i| octets[i..].starts_with(&[0x21, 0xF9, 4]))
        .nth(rang)
        .unwrap();
    let mut longs = octets[..debut].to_vec();
    while longs.len() < debut + BLOCS {
        longs.extend_from_slice(&[0x21, 0xFE, 255]);
        longs.extend_from_slice(&[b' '; 255]);
        longs.push(0);
    }
    longs.extend_from_slice(&octets[debut..]);
    fs::write(chemin, longs).unwrap();
}

#[test]
fn l_arret_se_voit_pendant_un_saut_de_blocs() {
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("longs.gif");
    a_longs_blocs(&chemin, 1);
    assert_eq!(lire(&chemin).unwrap().images.len(), 2, "il se lit, sinon");

    let courante = Arc::new(AtomicU64::new(0));
    let jeton = Jeton::new(Arc::clone(&courante), 0);
    let fichier = File::open(&chemin).unwrap();
    let mut gif = decodeur(Flux::nouveau(&fichier, &jeton)).unwrap();
    let mut lecture = Lecture::nouvelle((8, 8), (8, 8), &jeton).unwrap();
    assert!(lecture.suivante(&mut gif).unwrap().is_some());
    let avant = (&fichier).stream_position().unwrap();
    courante.store(1, Ordering::Release);
    // Les blocs qui suivent ne se lisent plus, au tampon du décodeur près, déjà rempli.
    assert!(matches!(lecture.suivante(&mut gif), Err(Echec::Annule)));
    assert_eq!((&fichier).stream_position().unwrap(), avant);
}

#[test]
fn un_survol_annule_ne_passe_pas_pour_une_image_fixe() {
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("longs.gif");
    a_longs_blocs(&chemin, 0);
    // Rien que des blocs : aucune image ne fait voir l'arrêt.
    let fichier = File::options().write(true).open(&chemin).unwrap();
    fichier.set_len(BLOCS as u64 / 2).unwrap();
    let perime = Jeton::new(Arc::new(AtomicU64::new(1)), 0);
    let lue = lire_gif(&chemin, (100, 100), 1.0, &Bornes::default(), &perime);
    assert!(matches!(lue, Err(Echec::Annule)), "{lue:?}");
}
