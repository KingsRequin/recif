//! L'ouvrier des GIF lourds : de petits GIF, que des bornes abaissées font passer au fil de l'eau.

mod mesures;

use std::fs::{self, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::atomic::AtomicUsize;
use std::thread;
use std::time::{Duration, Instant};

use gif::DisposalMethod::{Any, Background, Keep, Previous};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_OFFLINE, SetFileAttributesW};
use windows::core::HSTRING;

use super::super::tests::fabriques::{Calque, ecrire_gif, unie};
use super::super::tests::{PALETTE, jeton};
use super::super::{Animation, Bornes, Gif, PAR_IMAGE, lire_gif};
use super::*;
use crate::com::ComDuFil;

/// Contre un blocage seulement.
const GARDE_FOU: Duration = Duration::from_secs(30);

/// Des bornes que tout GIF animé dépasse, et une file de `file` images.
fn au_fil(file: usize) -> Bornes {
    Bornes {
        images: 1,
        file,
        ..Bornes::default()
    }
}

fn lire_au_fil(chemin: &Path, bornes: &Bornes) -> Fil {
    match lire_gif(chemin, (1000, 1000), 1.0, bornes, &jeton()) {
        Ok(Gif::AuFil(fil)) => fil,
        autre => panic!("au fil de l'eau était attendu : {autre:?}"),
    }
}

/// Attend que `vrai` le soit.
fn jusqu_a(quoi: &str, vrai: impl Fn() -> bool) {
    let debut = Instant::now();
    while !vrai() {
        assert!(debut.elapsed() < GARDE_FOU, "{quoi} : toujours pas");
        thread::yield_now();
    }
}

/// L'image suivante ; `None` quand l'ouvrier est parti sans en laisser.
fn suivante<T>(deroulement: &Deroulement<T>) -> Option<(T, u32)> {
    jusqu_a("une image", || !deroulement.a_sec());
    deroulement.prendre()
}

/// `nombre` images de 8 × 8, d'une couleur chacune.
fn unies(chemin: &Path, nombre: u8) {
    let images = (0..nombre).map(|i| unie((0, 0, 8, 8), i % 4, Keep, 8));
    ecrire_gif(chemin, (8, 8), &PALETTE, images);
}

/// Vrai si personne d'autre ne tient le fichier.
fn lache(chemin: &Path) -> bool {
    OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(chemin)
        .is_ok()
}

#[test]
fn au_fil_ou_en_memoire_les_memes_images() {
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("dispositions.gif");
    // La première ne couvre pas la toile : ce que la dernière y laisse se verrait au tour suivant.
    let images = || {
        [
            unie((0, 0, 3, 4), 1, Any, 8),
            Calque {
                indices: vec![2, 2, 2, 0],
                transparent: Some(0),
                ..unie((0, 0, 2, 2), 2, Background, 2)
            },
            unie((2, 2, 4, 4), 3, Previous, 0),
            Calque {
                indices: vec![1, 3, 2, 1],
                entrelacee: true,
                ..unie((1, 0, 1, 4), 0, Keep, 5)
            },
            unie((3, 0, 1, 4), 2, Keep, 8),
        ]
    };
    // Une fin par disposition : le tour suivant repart d'une toile vide, quoi qu'elle demande.
    for fin in [Any, Keep, Background, Previous] {
        let calques = images().into_iter().chain([unie((3, 3, 1, 1), 1, fin, 7)]);
        ecrire_gif(&chemin, (4, 4), &PALETTE, calques);
        // À leur taille, puis réduites.
        for cadre in [(1000, 1000), (3, 3)] {
            let lire = |bornes| lire_gif(&chemin, cadre, 1.0, &bornes, &jeton());
            let Ok(Gif::Anime(Animation {
                images, delais_ms, ..
            })) = lire(Bornes::default())
            else {
                panic!("en mémoire");
            };
            assert_eq!(delais_ms, [80, 20, 100, 50, 80, 70]);
            let Ok(Gif::AuFil(fil)) = lire(au_fil(2)) else {
                panic!("au fil de l'eau");
            };
            assert_eq!(fil.taille_reelle, (4, 4));
            assert_eq!(fil.premiere.pixels, images[0].pixels);
            assert_eq!(fil.delai_ms, delais_ms[0]);
            let deroulement = fil.source.derouler(ImageRgba::clone).unwrap();
            for tour in 0..3 {
                for (rang, attendue) in images.iter().enumerate() {
                    if (tour, rang) == (0, 0) {
                        continue;
                    }
                    let (image, delai) = suivante(&deroulement).expect("une image");
                    let ou = format!("{fin:?}, {cadre:?}, tour {tour}, image {rang}");
                    assert_eq!(
                        (image.largeur, image.hauteur),
                        (attendue.largeur, attendue.hauteur)
                    );
                    assert_eq!(image.pixels, attendue.pixels, "{ou}");
                    assert_eq!(delai, delais_ms[rang], "{ou}");
                }
            }
        }
    }
}

/// Une image prête, qui se compte tant qu'elle vit.
struct Comptee(Arc<AtomicUsize>);

impl Drop for Comptee {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

#[test]
fn la_file_ne_depasse_jamais_sa_borne() {
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("unies.gif");
    unies(&chemin, 5);
    let une = 8 * 8 * 4 + PAR_IMAGE;
    // Le nombre la borne, puis les octets, un de moins que quatre images.
    for (file, octets_de_la_file, places) in [(8, 1 << 20, 8), (8, 4 * une - 1, 3), (1, 4 * une, 1)]
    {
        let bornes = Bornes {
            octets_de_la_file,
            ..au_fil(file)
        };
        let fil = lire_au_fil(&chemin, &bornes);
        assert_eq!((fil.premiere.largeur, fil.premiere.hauteur), (8, 8));
        let en_file = Arc::new(AtomicUsize::new(0));
        let plus_haut = Arc::new(AtomicUsize::new(0));
        let deroulement = {
            let (en_file, plus_haut) = (Arc::clone(&en_file), Arc::clone(&plus_haut));
            fil.source.derouler(move |_| {
                let n = en_file.fetch_add(1, Ordering::SeqCst) + 1;
                plus_haut.fetch_max(n, Ordering::SeqCst);
            })
        }
        .unwrap();
        for _ in 0..20 {
            jusqu_a("la file pleine", || {
                en_file.load(Ordering::SeqCst) == places
            });
            // Décomptée avant de la prendre : l'ouvrier ne compose la suivante qu'après.
            en_file.fetch_sub(1, Ordering::SeqCst);
            assert!(suivante(&deroulement).is_some());
        }
        assert_eq!(plus_haut.load(Ordering::SeqCst), places);
    }
}

#[test]
fn une_image_plus_grande_que_la_file_se_reduit() {
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("grande.gif");
    let images = (1..4).map(|i| unie((0, 0, 40, 20), i, Keep, 8));
    ecrire_gif(&chemin, (40, 20), &PALETTE, images);
    // Deux images de 20 × 10 y tiennent, pas une de 40 × 20.
    let bornes = Bornes {
        octets_de_la_file: 2 * (20 * 10 * 4 + PAR_IMAGE),
        ..au_fil(8)
    };
    let fil = lire_au_fil(&chemin, &bornes);
    assert_eq!((fil.premiere.largeur, fil.premiere.hauteur), (20, 10));
    assert_eq!(fil.source.places, 2);
    assert_eq!(fil.taille_reelle, (40, 20));
}

#[test]
fn ferme_l_ouvrier_s_arrete() {
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("unies.gif");
    unies(&chemin, 5);
    let fil = lire_au_fil(&chemin, &au_fil(2));
    let vivantes = Arc::new(AtomicUsize::new(0));
    let lancer = || {
        let comptees = Arc::clone(&vivantes);
        let deroulement = fil.source.derouler(move |_| {
            comptees.fetch_add(1, Ordering::SeqCst);
            Comptee(Arc::clone(&comptees))
        });
        // Pleine : l'ouvrier dort, le fichier ouvert.
        jusqu_a("la file pleine", || vivantes.load(Ordering::SeqCst) == 2);
        assert!(!lache(&chemin), "il lit le fichier");
        deroulement.unwrap()
    };
    // Arrêté, il rend ses images et le fichier.
    let deroulement = lancer();
    deroulement.arreter();
    jusqu_a("sa fin", || deroulement.est_fini());
    assert!(lache(&chemin));
    assert_eq!(vivantes.load(Ordering::SeqCst), 0);
    assert!(deroulement.prendre().is_none() && !deroulement.a_sec());
    // Lâché, de même, sans qu'on l'attende.
    drop(lancer());
    jusqu_a("le fichier lâché", || lache(&chemin));
    jusqu_a("ses images rendues", || {
        Arc::strong_count(&vivantes) == 1 && vivantes.load(Ordering::SeqCst) == 0
    });
}

#[test]
fn le_fichier_supprime_pendant_la_lecture() {
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("unies.gif");
    unies(&chemin, 5);
    let deroulement = lire_au_fil(&chemin, &au_fil(2))
        .source
        .derouler(|_| ())
        .unwrap();
    // Une image prête : il lit, et la file de deux l'empêche d'avoir fini son tour.
    jusqu_a("une image", || !deroulement.a_sec());
    fs::remove_file(&chemin).unwrap();
    // Le tour se finit, le suivant n'a plus de fichier.
    for rang in 1..5 {
        assert!(suivante(&deroulement).is_some(), "image {rang}");
    }
    assert!(suivante(&deroulement).is_none());
    assert!(deroulement.est_fini());
}

#[test]
fn un_gif_tronque_boucle_sur_ce_qui_se_lit() {
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("tronque.gif");
    let melee = |graine: u8| Calque {
        indices: (0..=255)
            .map(|i: u8| i.wrapping_mul(7).wrapping_add(graine) % 4)
            .collect(),
        ..unie((0, 0, 16, 16), 0, Keep, 8)
    };
    ecrire_gif(&chemin, (16, 16), &PALETTE, [melee(0), melee(1), melee(2)]);
    let octets = fs::read(&chemin).unwrap();
    fs::write(&chemin, &octets[..octets.len() - 40]).unwrap();
    let fil = lire_au_fil(&chemin, &au_fil(2));
    let deroulement = fil.source.derouler(ImageRgba::clone).unwrap();
    let images: Vec<_> = (0..5)
        .map(|_| suivante(&deroulement).expect("une image").0.pixels)
        .collect();
    // La deuxième, puis la première et la deuxième, sans fin.
    assert_ne!(images[0], images[1]);
    assert_eq!(images[1], fil.premiere.pixels);
    assert_eq!(images[2], images[0]);
    assert_eq!((&images[3], &images[4]), (&images[1], &images[2]));
}

#[test]
fn un_gif_qui_ne_bouge_plus_ne_se_relit_pas_sans_fin() {
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("unies.gif");
    unies(&chemin, 5);
    let source = lire_au_fil(&chemin, &au_fil(2)).source;
    // Récrit entre-temps, il n'a plus qu'une image ; ou il est reparti dans le nuage, que rouvrir
    // téléchargerait.
    unies(&chemin, 1);
    let deroulement = source.derouler(|_| ()).unwrap();
    assert!(suivante(&deroulement).is_none());
    assert!(deroulement.est_fini());

    unies(&chemin, 5);
    // SAFETY: le chemin vit pendant l'appel.
    unsafe { SetFileAttributesW(&HSTRING::from(chemin.as_path()), FILE_ATTRIBUTE_OFFLINE) }
        .unwrap();
    let deroulement = source.derouler(|_| ()).unwrap();
    assert!(suivante(&deroulement).is_none());
    assert!(deroulement.est_fini());
}
