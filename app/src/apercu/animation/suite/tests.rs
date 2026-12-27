//! La suite d'une animation, sans aperçu autour.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use recif_apercu::animation::{Bornes, Gif, lire_gif};
use recif_apercu::com::ComDuFil;
use recif_core::apercu::Jeton;

use super::*;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

#[test]
fn une_image_en_retard_se_revoit_de_moins_en_moins_souvent() {
    let delais = [0, 14, 15, 40, 249, 250, 900].map(|retard| revoir(ms(retard)));
    assert_eq!(delais, [15, 15, 15, 40, 249, 250, 250].map(ms));
}

#[test]
fn un_ouvrier_qui_ne_nait_pas_ne_se_retente_pas() {
    let _com = ComDuFil::initialiser().unwrap();
    let gif = Path::new(env!("CARGO_MANIFEST_DIR")).join("../outils/rendus/medias/anime.gif");
    let bornes = Bornes {
        images: 1,
        ..Bornes::default()
    };
    let jeton = Jeton::new(Default::default(), 0);
    let Ok(Gif::AuFil(fil)) = lire_gif(&gif, (100, 100), 1.0, &bornes, &jeton) else {
        panic!("au fil de l'eau");
    };
    let mut suite = Suite::nouvelle(fil.source);
    let naissances = Arc::new(AtomicU32::new(0));
    suite.naitre_par(Box::new({
        let naissances = Arc::clone(&naissances);
        move |_| {
            naissances.fetch_add(1, Ordering::SeqCst);
            Err(io::Error::other("panne simulée"))
        }
    }));
    let mut defilement = Defilement {
        debut: ms(0),
        rang: 0,
    };
    for n in 0..5 {
        assert_eq!(suite.avancer(&mut defilement, 80, ms(n * 100)), None);
    }
    assert_eq!(naissances.load(Ordering::SeqCst), 1);
    assert!(suite.est_finie() && suite.montree().is_none());
}
