//! Les mesures des PDF, sur de vrais documents nommés par l'utilisateur, lus sans rien y écrire :
//! `RECIF_MESURE_PDF="a.pdf|b.pdf" cargo test -p recif-apercu --release -- --ignored mesurer_des_pdf --nocapture`.
//! Seuls des tailles et des temps s'écrivent, jamais un nom.

use std::time::Instant;

use recif_core::apercu::pages::Pile;

use super::*;
use crate::image::tests::mesures::memoire;

#[test]
#[ignore = "mesure : lit les PDF de RECIF_MESURE_PDF, à lancer à la main"]
fn mesurer_des_pdf() {
    let _com = ComDuFil::initialiser().unwrap();
    let chemins = std::env::var("RECIF_MESURE_PDF").expect("RECIF_MESURE_PDF");
    for (i, chemin) in chemins.split('|').enumerate() {
        let debut = Instant::now();
        let document = Document::ouvrir(Path::new(chemin), &jeton()).unwrap();
        println!(
            "PDF {i} : {} Ko, {} pages, titre {}, ouvert en {:?}, mémoire {:?} Mo",
            document.source.taille() >> 10,
            document.tailles().len(),
            document.titre.is_some(),
            debut.elapsed(),
            memoire()
        );
        for (largeur, echelle) in [(506.0, 1.0), (1208.0, 1.5)] {
            let pile = Pile::poser(document.tailles(), largeur, echelle);
            let pages = document.tailles().len() as u32;
            let mut temps: Vec<u128> = (0..pages)
                .step_by((pages as usize / 200).max(1))
                .map(|numero| {
                    let taille = pile.page(numero).unwrap().taille;
                    let debut = Instant::now();
                    document.page(numero, taille, &jeton()).unwrap();
                    debut.elapsed().as_millis()
                })
                .collect();
            temps.sort_unstable();
            println!(
                "  {} px : {} pages, médiane {} ms, 95 % sous {} ms, au pire {} ms, mémoire {:?} Mo",
                pile.page(0).unwrap().taille.0,
                temps.len(),
                temps[temps.len() / 2],
                temps[temps.len() * 95 / 100],
                temps[temps.len() - 1],
                memoire()
            );
        }
        let debut = Instant::now();
        drop(document);
        let duree = debut.elapsed();
        std::thread::sleep(std::time::Duration::from_secs(1));
        println!("  lâché en {duree:?}, mémoire {:?} Mo", memoire());
    }
}
