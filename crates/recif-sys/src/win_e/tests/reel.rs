//! Le seul essai qui écoute le vrai clavier et envoie une vraie touche (la neutre, sans effet).

use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::super::reel::ACCORD;
use super::super::{Ordre, poser};

/// La variable d'environnement qui dit l'accord de l'utilisateur. Sans elle, `--ignored` tout court ne pose rien.
const ACCORD_ECRIT: &str = "RECIF_ACCORD_CLAVIER";
const DUREE: Duration = Duration::from_secs(60);

/// À lancer par le contrôleur seulement, **avec l'accord de l'utilisateur, qui est au clavier** ; jamais par un agent :
///
/// ```text
/// $env:RECIF_ACCORD_CLAVIER = 'oui'
/// cargo test -p recif-sys --release -j 1 --lib -- --ignored --exact --nocapture win_e::tests::reel::le_vrai_clavier
/// ```
///
/// Aucune fenêtre ne s'ouvre et aucun programme ne se lance : l'essai écrit « Win+E n° … » et, sans réponse une fois
/// sur deux, « ici, l'Explorateur ». Il n'écrit rien des autres touches. Au bout de 60 s, le crochet part.
#[test]
#[ignore = "écoute le vrai clavier : par le contrôleur, avec l'accord de l'utilisateur"]
fn le_vrai_clavier() {
    assert_eq!(
        std::env::var(ACCORD_ECRIT).as_deref(),
        Ok("oui"),
        "cet essai écoute le vrai clavier : il lui faut l'accord de l'utilisateur ({ACCORD_ECRIT}=oui)"
    );
    ACCORD.store(true, Ordering::SeqCst);
    let (envoi, reception) = mpsc::channel();
    let ecoute = poser(
        Ordre::NeutrePuisDemande,
        move |n| envoi.send(n).unwrap(),
        || println!("  1 s sans fenêtre : ici, l'Explorateur"),
    )
    .unwrap();
    println!("Crochet posé pour {} s.", DUREE.as_secs());
    let fin = Instant::now() + DUREE;
    let mut nombre = 0;
    while let Some(reste) = fin.checked_duration_since(Instant::now()) {
        let Ok(n) = reception.recv_timeout(reste) else {
            break;
        };
        nombre += 1;
        println!("Win+E n° {nombre}");
        if nombre % 2 == 1 {
            assert!(ecoute.montree(n));
        } else {
            // Une relève en plein Win+E : rien ne doit rester coincé.
            assert!(ecoute.reposer());
        }
    }
    drop(ecoute);
    ACCORD.store(false, Ordering::SeqCst);
    println!("Crochet retiré : Win+E ouvre de nouveau l'Explorateur. {nombre} Win+E vus.");
}
