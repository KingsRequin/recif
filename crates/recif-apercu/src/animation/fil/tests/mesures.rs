//! Ce que coûte une image composée d'avance, et la mémoire que tient le fil de l'eau, file pleine. Chaque
//! GIF se lit dans un processus à part. À lancer à la main :
//! `cargo test -p recif-apercu --release -- --ignored cout_du_fil --nocapture`.

use std::process::Command;

use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

use super::*;
use crate::image::tests::mesures::memoire;

/// L'essai lancé dans un processus à part par [`cout_du_fil`].
const MESURE: &str = "animation::fil::tests::mesures::mesurer_le_fil";

/// Les images prises pour en faire la moyenne.
const PRISES: u32 = 60;

/// Le temps de processeur du processus, en millisecondes.
fn processeur_ms() -> f64 {
    let [mut nee, mut finie, mut noyau, mut a_nous] = [FILETIME::default(); 4];
    // SAFETY: le pseudo-handle du processus courant ; les quatre dates vivent pendant l'appel.
    unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut nee,
            &mut finie,
            &mut noyau,
            &mut a_nous,
        )
    }
    .unwrap();
    let ms = |t: FILETIME| {
        (u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime)) as f64 / 10_000.0
    };
    ms(noyau) + ms(a_nous)
}

/// Une image pleine de bruit (le pire pour LZW) : `cote` pixels, des indices qui ne se répètent pas.
fn bruit(cote: (u16, u16), mut graine: u32) -> Calque {
    let indices = (0..u32::from(cote.0) * u32::from(cote.1))
        .map(|_| {
            graine = graine.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (graine >> 30) as u8
        })
        .collect();
    Calque {
        indices,
        ..unie((0, 0, cote.0, cote.1), 0, Keep, 2)
    }
}

#[test]
#[ignore = "mesure : écrit quelques Mo, à lancer à la main"]
fn cout_du_fil() {
    let dossier = tempfile::tempdir().unwrap();
    let plein = |cote: (u16, u16), indice, fin| unie((0, 0, cote.0, cote.1), indice, fin, 2);
    let hd = (1920, 1080);
    let garde = (5792, 5792);
    let moitie = (4096, 4096);
    let etroite = (32_768, 1024);
    let cas = [
        ("uni 1920", hd, vec![plein(hd, 1, Keep), plein(hd, 2, Keep)]),
        ("bruit 1920", hd, vec![bruit(hd, 1), bruit(hd, 2)]),
        (
            "toile a la garde",
            garde,
            vec![plein(garde, 1, Keep), plein(garde, 2, Keep)],
        ),
        // La toile et sa sauvegarde tiennent juste dans la garde.
        (
            "sauvegarde",
            moitie,
            vec![plein(moitie, 1, Previous), plein(moitie, 2, Previous)],
        ),
        (
            "points 32768",
            etroite,
            (0..8).map(|i| unie((i, 0, 1, 1), 1, Keep, 2)).collect(),
        ),
    ];
    for (nom, toile, images) in cas {
        let chemin = dossier.path().join("mesure.gif");
        ecrire_gif(&chemin, toile, &PALETTE, images);
        let taille = fs::metadata(&chemin).unwrap().len() >> 10;
        // Le panneau, puis la vue en grand d'un écran 4K.
        for cadre in ["760", "3840"] {
            let sortie = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", MESURE, "--ignored", "--nocapture"])
                .env("RECIF_MESURE_FIL", &chemin)
                .env("RECIF_MESURE_CADRE", cadre)
                .output()
                .unwrap();
            let texte = String::from_utf8_lossy(&sortie.stdout);
            assert!(sortie.status.success(), "{nom} : {texte}");
            for ligne in texte.lines().filter(|l| l.contains("mesure du fil")) {
                println!("{nom} ({taille} Ko), cadre {cadre} : {ligne}");
            }
        }
    }
}

#[test]
#[ignore = "lancé par cout_du_fil, dans un processus à part"]
fn mesurer_le_fil() {
    let Some(chemin) = std::env::var_os("RECIF_MESURE_FIL") else {
        return;
    };
    let largeur: u32 = std::env::var("RECIF_MESURE_CADRE")
        .unwrap()
        .parse()
        .unwrap();
    let cadre = (largeur, largeur * 9 / 16);
    let _com = ComDuFil::initialiser().unwrap();
    let (avant, _) = memoire();
    let bornes = Bornes {
        images: 1,
        ..Bornes::default()
    };
    let Ok(Gif::AuFil(fil)) = lire_gif(Path::new(&chemin), cadre, 1.0, &bornes, &jeton()) else {
        panic!("au fil de l'eau");
    };
    let (largeur, hauteur) = (fil.premiere.largeur, fil.premiere.hauteur);
    let places = fil.source.places;
    let deroulement = fil.source.derouler(ImageRgba::clone).unwrap();
    suivante(&deroulement).unwrap();
    let (cpu, debut) = (processeur_ms(), Instant::now());
    for _ in 0..PRISES {
        // Sans tourner à vide : l'attente fausserait le temps de processeur.
        while deroulement.a_sec() {
            thread::sleep(Duration::from_millis(1));
        }
        deroulement.prendre().unwrap();
    }
    let par_image = |ms: f64| ms / f64::from(PRISES);
    let (cpu, duree) = (
        par_image(processeur_ms() - cpu),
        par_image(debut.elapsed().as_secs_f64() * 1000.0),
    );
    jusqu_a("la file pleine", || {
        deroulement.partage.etat().file.len() == places
    });
    let (pleine, haut) = memoire();
    let au_repos = processeur_ms();
    thread::sleep(Duration::from_secs(2));
    let au_repos = processeur_ms() - au_repos;
    deroulement.arreter();
    jusqu_a("sa fin", || deroulement.est_fini());
    let (apres, _) = memoire();
    println!(
        "mesure du fil : {largeur} × {hauteur}, {places} places ; {cpu:.1} ms de processeur et {duree:.1} ms \
         par image ; mémoire privée {avant} Mo avant, {pleine} file pleine, {haut} au plus haut, {apres} une \
         fois arrêté ; {au_repos:.0} ms de processeur en 2 s, file pleine"
    );
}
