//! Les mesures de la mémoire et du temps des GIF : toiles à la garde et au-delà, images très
//! nombreuses, GIF tronqué, images plus grandes que l'écran logique. Chacun se lit dans un
//! processus à part, pour lire sa mémoire privée et sa pointe. À lancer à la main :
//! `cargo test -p recif-apercu --release -- --ignored memoire_des_gif --nocapture`. Le média fait
//! 600 × 600 pixels logiques, à l'échelle 1 sauf pour le budget (1,5).

use std::process::Command;
use std::time::Instant;

use super::*;
use crate::image::decoder;
use crate::image::tests::mesures::memoire;

/// L'essai lancé dans un processus à part par [`memoire_des_gif`].
const MESURE: &str = "animation::tests::mesures::mesurer_un_gif";

/// Le plus grand carré dont la toile RGBA tient dans la garde de 128 Mio.
const COTE_A_LA_GARDE: u16 = 5792;

/// Des indices variés (un dégradé et des rayures), pour des données LZW réalistes.
fn motif(largeur: u16, hauteur: u16, graine: u8) -> Vec<u8> {
    let largeur = usize::from(largeur);
    (0..largeur * usize::from(hauteur))
        .map(|i| (((i % largeur) / 64 + (i / largeur) / 64 + usize::from(graine)) % 4) as u8)
        .collect()
}

fn pleine(cote: (u16, u16), graine: u8, disposition: gif::DisposalMethod) -> Calque {
    Calque {
        indices: motif(cote.0, cote.1, graine),
        ..unie((0, 0, cote.0, cote.1), 0, disposition, 8)
    }
}

/// Récrit, dans le GIF `chemin`, la taille des descripteurs d'image placés en (0, 0) de
/// `de` pixels pour `a` pixels, à partir du `des_le`-ième : leurs données restent courtes.
fn agrandir_les_descripteurs(chemin: &Path, de: (u16, u16), a: (u16, u16), des_le: usize) {
    let mut octets = fs::read(chemin).unwrap();
    let cherche = [
        0x2C,
        0,
        0,
        0,
        0,
        de.0.to_le_bytes()[0],
        de.0.to_le_bytes()[1],
        de.1.to_le_bytes()[0],
        de.1.to_le_bytes()[1],
    ];
    let places: Vec<usize> = octets
        .windows(cherche.len())
        .enumerate()
        .filter(|(_, w)| *w == cherche)
        .map(|(i, _)| i)
        .collect();
    for &i in places.iter().skip(des_le) {
        octets[i + 5..i + 7].copy_from_slice(&a.0.to_le_bytes());
        octets[i + 7..i + 9].copy_from_slice(&a.1.to_le_bytes());
    }
    fs::write(chemin, octets).unwrap();
}

#[test]
#[ignore = "mesure : écrit des GIF jusqu'à 8 000 × 8 000, à lancer à la main"]
fn memoire_des_gif() {
    use gif::DisposalMethod::{Keep, Previous};
    let dossier = tempfile::tempdir().unwrap();
    let chemin = |nom: &str| dossier.path().join(nom);
    let garde = (COTE_A_LA_GARDE, COTE_A_LA_GARDE);

    // La toile à la garde : trois images pleines ; puis la 2e à disposition « précédente », dont
    // la sauvegarde passerait la garde.
    ecrire_gif(
        &chemin("toile-5792.gif"),
        garde,
        &PALETTE,
        [
            pleine(garde, 0, Keep),
            pleine(garde, 1, Keep),
            pleine(garde, 2, Keep),
        ],
    );
    ecrire_gif(
        &chemin("toile-5792-precedente.gif"),
        garde,
        &PALETTE,
        [
            pleine(garde, 0, Keep),
            pleine(garde, 1, Previous),
            pleine(garde, 2, Keep),
        ],
    );
    // Une toile de 4 100 × 4 100 (67 Mo) dont la première image, « précédente », la couvre : sa
    // sauvegarde passerait la garde, elle est posée sans elle et gardée seule.
    let moitie = (4100, 4100);
    ecrire_gif(
        &chemin("toile-4100-precedente.gif"),
        moitie,
        &PALETTE,
        [
            pleine(moitie, 0, Previous),
            pleine(moitie, 1, Keep),
            pleine(moitie, 2, Keep),
        ],
    );
    // `toile-5792.gif`, tronqué au milieu de sa 3e image.
    let octets = fs::read(chemin("toile-5792.gif")).unwrap();
    fs::write(
        chemin("toile-5792-tronque.gif"),
        &octets[..octets.len() * 5 / 6],
    )
    .unwrap();

    // Au-delà de la garde : par le lecteur des images (WIC), ordinaire et entrelacé.
    let grand = (8000, 8000);
    ecrire_gif(
        &chemin("image-8000.gif"),
        grand,
        &PALETTE,
        [pleine(grand, 0, Keep), pleine(grand, 1, Keep)],
    );
    ecrire_gif(
        &chemin("image-8000-entrelacee.gif"),
        grand,
        &PALETTE,
        [Calque {
            entrelacee: true,
            ..pleine(grand, 0, Keep)
        }],
    );
    // Un écran logique de 65 535 × 65 535 et une image de 1 × 1.
    ecrire_gif(
        &chemin("ecran-65535.gif"),
        (65_535, 65_535),
        &PALETTE,
        [unie((0, 0, 1, 1), 1, Keep, 8)],
    );
    // Une première image qui se dit de 20 000 × 20 000, aux données courtes, sur un écran de
    // 100 × 100 : la toile passe la garde, WIC la lit.
    ecrire_gif(
        &chemin("premiere-20000.gif"),
        (100, 100),
        &PALETTE,
        [unie((0, 0, 2, 2), 1, Keep, 8)],
    );
    agrandir_les_descripteurs(&chemin("premiere-20000.gif"), (2, 2), (20_000, 20_000), 0);
    // La même, entrelacée : WIC garde ses indices jusqu'à la dernière passe.
    ecrire_gif(
        &chemin("premiere-20000-entrelacee.gif"),
        (100, 100),
        &PALETTE,
        [Calque {
            entrelacee: true,
            ..unie((0, 0, 2, 2), 1, Keep, 8)
        }],
    );
    agrandir_les_descripteurs(
        &chemin("premiere-20000-entrelacee.gif"),
        (2, 2),
        (20_000, 20_000),
        0,
    );
    // Des images qui se disent de 65 535 × 65 535 après une première de 100 × 100.
    let mut debordantes = vec![unie((0, 0, 100, 100), 1, Keep, 8)];
    debordantes.extend((0..50).map(|i| unie((0, 0, 2, 2), 2 + (i % 2) as u8, Keep, 8)));
    ecrire_gif(
        &chemin("debordantes.gif"),
        (100, 100),
        &PALETTE,
        debordantes,
    );
    agrandir_les_descripteurs(&chemin("debordantes.gif"), (2, 2), (65_535, 65_535), 0);

    // Des images très nombreuses : 2 048 de 60 × 60 (toutes dans le budget), puis 2 048 de
    // 1 000 × 1 000 (la première seule).
    let petites = (0..IMAGES_AU_PLUS).map(|i| pleine((60, 60), i as u8, Keep));
    ecrire_gif(&chemin("innombrables-60.gif"), (60, 60), &PALETTE, petites);
    // Une toile à la garde, étroite (600 × 19 au cadre : 700 images tiennent dans le budget),
    // et 700 images de 1 × 1 : chacune réduirait toute la toile (61 s sans plafond du travail).
    let points = |n| (0..n).map(|i| unie((0, 0, 1, 1), (i % 4) as u8, Keep, 8));
    ecrire_gif(
        &chemin("travail-32768.gif"),
        (32_768, 1024),
        &PALETTE,
        points(700),
    );
    // La plus large des toiles à la garde, 65 535 × 512, et deux images : le réducteur de WIC
    // garde des lignes entières de la toile.
    ecrire_gif(
        &chemin("large-65535.gif"),
        (65_535, 512),
        &PALETTE,
        points(2),
    );
    let grandes = (0..IMAGES_AU_PLUS).map(|i| unie((0, 0, 1000, 1000), (i % 4) as u8, Keep, 8));
    ecrire_gif(
        &chemin("innombrables-1000.gif"),
        (1000, 1000),
        &PALETTE,
        grandes,
    );
    // Au budget, à l'échelle 1,5 : 115 images de 480 × 270, lues en 720 × 405 (1,17 Mo
    // chacune), le tiennent ; 116 le passent.
    let video = (480, 270);
    for nombre in [115, 116] {
        let images = (0..nombre).map(|i| pleine(video, i as u8, Keep));
        let nom = format!("budget-480-{nombre}.gif");
        ecrire_gif(&chemin(&nom), video, &PALETTE, images);
    }

    for (nom, echelle) in [
        ("toile-5792.gif", 1.0),
        ("toile-5792-precedente.gif", 1.0),
        ("toile-4100-precedente.gif", 1.0),
        ("toile-5792-tronque.gif", 1.0),
        ("image-8000.gif", 1.0),
        ("image-8000-entrelacee.gif", 1.0),
        ("ecran-65535.gif", 1.0),
        ("premiere-20000.gif", 1.0),
        ("premiere-20000-entrelacee.gif", 1.0),
        ("debordantes.gif", 1.0),
        ("innombrables-60.gif", 1.0),
        ("innombrables-1000.gif", 1.0),
        ("travail-32768.gif", 1.0),
        ("large-65535.gif", 1.0),
        ("budget-480-115.gif", 1.5),
        ("budget-480-116.gif", 1.5),
    ] {
        let chemin = chemin(nom);
        let taille = fs::metadata(&chemin).unwrap().len() >> 10;
        let sortie = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", MESURE, "--ignored", "--nocapture"])
            .env("RECIF_MESURE_GIF", &chemin)
            .env("RECIF_MESURE_ECHELLE", echelle.to_string())
            .output()
            .unwrap();
        let texte = String::from_utf8_lossy(&sortie.stdout);
        assert!(sortie.status.success(), "{nom} : {texte}");
        for ligne in texte.lines().filter(|l| l.starts_with("mesure")) {
            println!("{nom} ({taille} Ko) : {ligne}");
        }
    }
}

#[test]
#[ignore = "lancé par memoire_des_gif, dans un processus à part"]
fn mesurer_un_gif() {
    let Some(chemin) = std::env::var_os("RECIF_MESURE_GIF") else {
        return;
    };
    let chemin = Path::new(&chemin);
    // Un média de 600 × 600 pixels logiques, à l'échelle de l'écran donnée.
    let echelle: f32 = std::env::var("RECIF_MESURE_ECHELLE")
        .ok()
        .and_then(|e| e.parse().ok())
        .unwrap_or(1.0);
    let cote = (600.0 * echelle).round() as u32;
    let cadre = (cote, cote);
    let _com = ComDuFil::initialiser().unwrap();
    let (avant, _) = memoire();
    let debut = Instant::now();
    let lue = lire_gif(chemin, cadre, echelle, &Bornes::default(), &jeton());
    let duree = debut.elapsed().as_millis();
    let (apres, haut) = memoire();
    let resultat = match &lue {
        Ok(Gif::Anime(lue)) => format!(
            "toile {:?}, {} images de {} × {}, complète : {}",
            lue.taille_reelle,
            lue.images.len(),
            lue.images[0].largeur,
            lue.images[0].hauteur,
            lue.complete
        ),
        Ok(Gif::AuFil(fil)) => format!(
            "toile {:?}, au fil de l'eau, {} places de {} × {}",
            fil.taille_reelle, fil.source.places, fil.premiere.largeur, fil.premiere.hauteur
        ),
        Ok(Gif::Fixe) => "fixe".to_owned(),
        Err(echec) => format!("{echec:?}"),
    };
    println!(
        "mesure de l'animation : {resultat} en {duree} ms ; mémoire privée {avant} Mo avant, \
         {apres} Mo après, {haut} Mo au plus haut"
    );
    if !matches!(lue, Ok(Gif::Fixe) | Err(Echec::TropGros)) {
        return;
    }
    // Par le lecteur des images, comme le fait l'aperçu.
    let debut = Instant::now();
    let lue = decoder(chemin, cadre, echelle, &jeton());
    let duree = debut.elapsed().as_millis();
    let (apres, haut) = memoire();
    let resultat = match &lue {
        Ok(lue) => format!(
            "{:?} décodée en {} × {}",
            lue.taille_reelle, lue.image.largeur, lue.image.hauteur
        ),
        Err(echec) => format!("{echec:?}"),
    };
    println!(
        "mesure par WIC : {resultat} en {duree} ms ; mémoire privée {apres} Mo après, {haut} Mo \
         au plus haut"
    );
}
