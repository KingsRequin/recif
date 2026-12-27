//! La copie par bandes : chaque bande à sa place, et le jeton regardé entre deux (R347).

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use super::*;

/// 200 lignes de 8 octets : quatre bandes, de 64, 64, 64 et 8 lignes.
const LIGNE: u32 = 8;
const LIGNES: usize = 200;

#[test]
fn chaque_bande_a_sa_place() {
    let mut tampon = vec![0; LIGNES * LIGNE as usize];
    let mut bandes = Vec::new();
    par_bandes(&mut tampon, LIGNE, None, |y, hauteur, bande| {
        bandes.push((y, hauteur, bande.len()));
        bande.fill(u8::try_from(y).unwrap() + 1);
        Ok(())
    })
    .unwrap();
    assert_eq!(
        bandes,
        [(0, 64, 512), (64, 64, 512), (128, 64, 512), (192, 8, 64)]
    );
    // Chaque bande a écrit ses lignes, et seulement elles.
    for (ligne, attendu) in [
        (0, 1),
        (63, 1),
        (64, 65),
        (191, 129),
        (192, 193),
        (199, 193),
    ] {
        assert_eq!(tampon[ligne * LIGNE as usize], attendu, "ligne {ligne}");
    }
}

#[test]
fn jeton_perime_entre_deux_bandes_arrete_la_copie() {
    // Un autre sujet est choisi pendant la copie de la première bande : la lecture s'arrête
    // avant la deuxième, sans finir l'image.
    let courante = Arc::new(AtomicU64::new(1));
    let jeton = Jeton::new(Arc::clone(&courante), 1);
    let mut tampon = vec![0; LIGNES * LIGNE as usize];
    let mut copiees = 0;
    let resultat = par_bandes(&mut tampon, LIGNE, Some(&jeton), |_, _, _| {
        copiees += 1;
        courante.store(2, Ordering::Release);
        Ok(())
    });
    assert_eq!(resultat, Err(Echec::Annule));
    assert_eq!(copiees, 1, "une seule bande copiée");
}
