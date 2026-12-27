//! Le vrai processus des PDF : `recif.exe` relancé avec son argument (R423).

#[path = "../src/apercu/processus.rs"]
#[expect(dead_code, reason = "la part de l'enfant sert dans l'exe")]
mod processus;

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use recif_apercu::Echec;
use recif_apercu::pdf::Atelier;
use recif_apercu::pdf::atelier::{ARGUMENT, Besoin};
use recif_apercu::processus::Controle;
use recif_core::apercu::Jeton;
use recif_core::apercu::pages::Pile;
use recif_sys::enfant::{Enfant, Lance, lancer};
use recif_sys::systeme::memoire_privee;

/// Contre un blocage seulement.
const GARDE_FOU: Duration = Duration::from_secs(30);

fn recif() -> PathBuf {
    env!("CARGO_BIN_EXE_recif").into()
}

fn bilan() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../outils/rendus/medias/bilan.pdf")
}

fn jeton() -> Jeton {
    Jeton::new(Arc::new(AtomicU64::new(1)), 1)
}

/// Un incident s'y dit sur la sortie de l'essai.
fn atelier() -> Atelier {
    Atelier::nouveau(
        processus::lanceur(|| Ok(recif()), &[ARGUMENT]),
        Box::new(|note| eprintln!("{note}")),
    )
}

fn attendre_la_fin(enfant: &Enfant) {
    let debut = Instant::now();
    while !enfant.fini() {
        assert!(debut.elapsed() < GARDE_FOU, "il vit encore");
        std::thread::yield_now();
    }
}

#[test]
fn recif_lance_a_part_lit_les_pdf() {
    let atelier = atelier();
    let document = atelier.ouvrir(&bilan(), &jeton()).unwrap();
    assert_eq!(
        (document.tailles().len(), document.titre()),
        (2, Some("Bilan 2026"))
    );
    // Assez de pixels pour que le tube se remplisse plusieurs fois.
    for (numero, taille) in [(0, (1800, 2547)), (1, (600, 849))] {
        let image = atelier.page(&document, numero, taille, &jeton()).unwrap();
        assert_eq!((image.largeur, image.hauteur), taille);
        assert_eq!(image.pixels.len(), (taille.0 * taille.1 * 4) as usize);
        assert_eq!(image.pixels[..4], [255; 4], "du papier");
        assert!(image.pixels.iter().any(|&o| o < 128), "et de l'encre");
    }
    atelier.besoin(Besoin::Aucun);
    let cache = atelier.page(&document, 0, (60, 85), &jeton());
    assert_eq!(cache.unwrap_err(), Echec::Annule);
}

#[test]
fn le_processus_finit_avec_son_entree_ou_tue() {
    let lance = || lancer(&recif(), &[ARGUMENT.into()]).unwrap();
    let Lance { enfant, entree, .. } = lance();
    drop(entree);
    attendre_la_fin(&enfant);
    let Lance { enfant, .. } = lance();
    enfant.tuer();
    attendre_la_fin(&enfant);
}

/// La mémoire de l'enfant, PDF après PDF, comme on les parcourt : une dizaine de pages au panneau,
/// deux en grand. Se lance comme [`mesurer_l_atelier`].
#[test]
#[ignore = "mesure : lit les PDF de RECIF_MESURE_PDF, à lancer à la main"]
fn mesurer_la_memoire_de_l_enfant() {
    let chemins = std::env::var("RECIF_MESURE_PDF").expect("RECIF_MESURE_PDF");
    let nes: Arc<Mutex<Vec<Arc<dyn Controle>>>> = Arc::default();
    let lancer = processus::lanceur(|| Ok(recif()), &[ARGUMENT]);
    let atelier = Atelier::nouveau(
        Box::new({
            let nes = Arc::clone(&nes);
            move || {
                let ne = lancer()?;
                nes.lock().unwrap().push(Arc::clone(&ne.controle));
                Ok(ne)
            }
        }),
        Box::new(|note| panic!("{note}")),
    );
    let releve = || {
        let nes = nes.lock().unwrap();
        let memoire = nes.last().and_then(|p| p.memoire()).unwrap_or(0) >> 20;
        format!("{memoire} Mo (processus {})", nes.len())
    };
    for (i, chemin) in chemins.split('|').enumerate() {
        let debut = Instant::now();
        let document = atelier.ouvrir(Path::new(chemin), &jeton()).unwrap();
        let (ouvert, a_l_ouverture) = (debut.elapsed().as_millis(), releve());
        let pages = document.tailles().len();
        let pas = (pages / 10).max(1);
        for (largeur, echelle, combien) in [(506.0, 1.0, 10), (1208.0, 1.5, 2)] {
            for numero in (0..pages).step_by(pas).take(combien) {
                let page = Pile::poser(document.tailles(), largeur, echelle).page(numero as u32);
                let taille = page.unwrap().taille;
                let _ = atelier.page(&document, numero as u32, taille, &jeton());
            }
        }
        println!(
            "PDF {i}, {pages} pages : ouvert en {ouvert} ms, {a_l_ouverture} ; lu, {}",
            releve()
        );
    }
}

/// Récif, avant, pendant et après trois documents : ce programme d'essai tient sa place.
/// `RECIF_MESURE_PDF="a.pdf|b.pdf" cargo test -p recif --release --test atelier_pdf -- --ignored --nocapture`.
/// Seuls des tailles et des temps s'écrivent, jamais un nom.
#[test]
#[ignore = "mesure : lit les PDF de RECIF_MESURE_PDF, à lancer à la main"]
fn mesurer_l_atelier() {
    let memoire = || memoire_privee().map(|octets| octets >> 20);
    let chemins = std::env::var("RECIF_MESURE_PDF").expect("RECIF_MESURE_PDF");
    println!("avant : {:?} Mo", memoire());
    let atelier = atelier();
    for (i, chemin) in chemins.split('|').enumerate() {
        // Chacun d'abord dans un processus neuf : la première page, lancement compris.
        atelier.besoin(Besoin::Aucun);
        atelier.besoin(Besoin::Montre);
        let taille = |tailles: &[(f32, f32)], largeur, echelle, numero| {
            let page = Pile::poser(tailles, largeur, echelle).page(numero);
            page.unwrap().taille
        };
        let debut = Instant::now();
        let document = atelier.ouvrir(Path::new(chemin), &jeton()).unwrap();
        let ouvert = debut.elapsed().as_millis();
        let premiere = taille(document.tailles(), 506.0, 1.0, 0);
        atelier.page(&document, 0, premiere, &jeton()).unwrap();
        println!(
            "PDF {i}, {} pages : ouvert en {ouvert} ms, première page à {} ms",
            document.tailles().len(),
            debut.elapsed().as_millis()
        );
        let debut = Instant::now();
        let encore = atelier.ouvrir(Path::new(chemin), &jeton()).unwrap();
        atelier.page(&encore, 0, premiere, &jeton()).unwrap();
        println!(
            "  processus déjà là : première page à {} ms",
            debut.elapsed().as_millis()
        );
        for (largeur, echelle) in [(506.0, 1.0), (1208.0, 1.5)] {
            let pages = document.tailles().len();
            let mut temps: Vec<u128> = (0..pages)
                .step_by((pages / 50).max(1))
                .map(|numero| {
                    let numero = numero as u32;
                    let taille = taille(document.tailles(), largeur, echelle, numero);
                    let debut = Instant::now();
                    atelier.page(&document, numero, taille, &jeton()).unwrap();
                    debut.elapsed().as_millis()
                })
                .collect();
            temps.sort_unstable();
            println!(
                "  à {largeur} × {echelle} : médiane {} ms, 95 % sous {} ms, Récif {:?} Mo",
                temps[temps.len() / 2],
                temps[temps.len() * 95 / 100],
                memoire()
            );
        }
    }
    atelier.besoin(Besoin::Aucun);
    println!("après : {:?} Mo", memoire());
}
