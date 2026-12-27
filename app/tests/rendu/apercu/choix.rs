//! Le choix dans le texte de l'aperçu (R294), tel qu'il se dessine : à sa place aux deux échelles, lisible, et
//! suivi quand le texte défile ; un lien s'ouvre d'un clic, jamais d'un glisser.

use super::texte::{Dossier, ESPACE, choisir, lancements, zone};
use super::*;
use crate::contraste::lc_du_texte;

/// `Balise.selection-texte`, en sombre et en clair.
const CHOISI: [(&str, u32); 2] = [("sombre", 0x3B4048), ("clair", 0xCDD3DB)];

/// Le haut du texte dans le panneau à 1920 × 1030, sa première colonne après deux chiffres de numéro, la largeur
/// d'un signe et la hauteur d'une ligne.
const HAUT: f32 = 101.0;
const GAUCHE: f32 = 1391.0 + 26.06;
const SIGNE: f32 = 13.0 * 1200.0 / 2048.0;
const LIGNE: f32 = 20.0;

fn au(ligne: usize, colonne: f32) -> (f32, f32) {
    let haut = HAUT + (ligne as f32 + 0.5) * LIGNE;
    (GAUCHE + colonne * SIGNE, haut)
}

fn geste(genre: &str, (x, y): (f32, f32)) -> String {
    format!("{{ {genre} = [{x:.1}, {y:.1}] }}")
}

/// Un glisser d'un point à l'autre.
fn glisser(de: (f32, f32), a: (f32, f32)) -> [String; 3] {
    [geste("appui", de), geste("survol", a), geste("relache", a)]
}

fn rendre(dossier: &Dossier, nom: &str, gestes: &[String], options: &[&str]) -> (Image, String) {
    let choix = choisir(nom);
    let tous: Vec<&str> = std::iter::once(choix.as_str())
        .chain(gestes.iter().map(String::as_str))
        .collect();
    dossier.rendre_avec(&tous, options)
}

#[test]
fn le_fond_du_choix_est_sous_ses_signes_aux_deux_echelles() {
    // Une tabulation, des idéogrammes, des émojis : du signe 2 au signe 6 de chacune, en colonnes.
    let contenu = "abcdefghij\n\tcdefgh\n日本語 fin\n🦈🦈🦈 fin\n";
    let dossier = Dossier::nouveau(&[("a.txt", contenu)]);
    for (texte, echelle) in [("1", 1.0), ("1.5", 1.5)] {
        for ligne in 0..4 {
            let gestes = glisser(au(ligne, 4.1), au(ligne, 8.1));
            let (image, _) = rendre(&dossier, "a.txt", &gestes, &["--echelle", texte]);
            let pixel = |colonne: f32| {
                // Le haut de la ligne, que l'encre ne touche pas.
                let (x, y) = au(ligne, colonne);
                let physique = |v: f32| (v * echelle).round() as u32;
                image.pixel(physique(x), physique(y - 9.0))
            };
            for (colonne, choisi) in [(3.6, false), (4.4, true), (7.6, true), (8.5, false)] {
                let vu = pixel(colonne) == CHOISI[0].1;
                assert_eq!(vu, choisi, "ligne {ligne}, colonne {colonne}, à {texte}");
            }
        }
    }
}

#[test]
fn le_texte_choisi_se_lit() {
    let dossier = Dossier::nouveau(&[
        ("a.rs", "let mot = \"chaîne\"; // note 12\n"),
        ("a.md", "> Une citation et [un lien](https://exemple.fr)\n"),
    ]);
    for (theme, fond) in CHOISI {
        for (nom, zone) in [
            ("a.rs", (1418, 102, 1640, 120)),
            ("a.md", (1406, 110, 1640, 128)),
        ] {
            let gestes = glisser(au(0, 0.0), (1880.0, 117.0));
            // À deux pixels pour un : l'encre pleine d'un trait fin s'y voit.
            let options = ["--theme", theme, "--echelle", "2"];
            let (image, _) = rendre(&dossier, nom, &gestes, &options);
            let (g, h, d, b) = zone;
            let zone = (g * 2, h * 2, d * 2, b * 2);
            assert_eq!(image.pixel(zone.0, zone.1), fond, "{nom} en {theme}");
            let lu = lc_du_texte(&image, zone);
            assert!(lu >= 75.0, "{nom} en {theme} : Lc {lu:.1}");
        }
    }
}

#[test]
fn choisir_ne_deplace_aucun_signe() {
    let dossier = Dossier::nouveau(&[("a.txt", "abcdef ghijkl\nmnopqr stuvwx\n")]);
    let encre = |image: &Image| -> Vec<bool> {
        let vue = |(x, y)| {
            let p = image.pixel(x, y);
            // Le canal vert dit assez la clarté : l'encre est bien plus claire que les deux fonds.
            (p >> 8 & 0xFF) > 0xA0
        };
        let points = (102..140).flat_map(|y| (1418..1540).map(move |x| (x, y)));
        points.map(vue).collect()
    };
    let (sans, _) = rendre(&dossier, "a.txt", &[], &[]);
    let gestes = glisser(au(0, 3.0), au(1, 9.0));
    let (avec, _) = rendre(&dossier, "a.txt", &gestes, &[]);
    let (sans, avec) = (encre(&sans), encre(&avec));
    let deplaces = sans.iter().zip(&avec).filter(|(a, b)| a != b).count();
    assert!(sans.iter().filter(|&&e| e).count() > 100);
    // Le bord des lettres se fond autrement sur un autre fond ; une lettre d'un pixel plus loin en changerait
    // des centaines.
    assert!(deplaces < 60, "{deplaces} pixels d'encre ont bougé");
}

#[test]
fn glisser_hors_du_cadre_fait_defiler() {
    let lignes: String = (1..=300).map(|n| format!("ligne {n}\n")).collect();
    let dossier = Dossier::nouveau(&[("a.txt", lignes.as_str())]);
    let dessous = (1500.0, 1020.0);
    let tirer = |attente: u32| {
        let gestes = [
            geste("appui", (1500.0, 111.0)),
            geste("survol", dessous),
            format!("{{ attendre = {attente} }}"),
            geste("relache", dessous),
        ];
        rendre(&dossier, "a.txt", &gestes, &[]).0
    };
    let sans = rendre(&dossier, "a.txt", &[], &[]).0;
    let apres = tirer(2000);
    let numeros = (101, 788, 1391, 1412);
    assert!(zone(&sans, numeros) != zone(&apres, numeros), "il a défilé");
    // Tout ce qui se voit est choisi, sur chaque ligne.
    for y in (110..780).step_by(20) {
        let ligne = (y..y + 20).any(|y| apres.pixel(1430, y) == CHOISI[0].1);
        assert!(ligne, "à {y} px");
    }
}

#[test]
fn un_glisser_parti_d_un_lien_ne_l_ouvre_pas() {
    let dossier = Dossier::nouveau(&[("a.md", "[adresse](https://exemple.fr)\n")]);
    let sur = (1405.0, 118.0);
    for a in [(1425.0, 118.0), (1500.0, 160.0)] {
        // Parti du lien, ou arrivé dessus.
        for (de, a) in [(sur, a), (a, sur)] {
            let (_, journal) = rendre(&dossier, "a.md", &glisser(de, a), &[]);
            assert!(lancements(&journal).is_empty(), "{de:?} à {a:?}\n{journal}");
        }
    }
    let (_, journal) = rendre(&dossier, "a.md", &[geste("clic", sur)], &[]);
    assert_eq!(lancements(&journal).len(), 1, "{journal}");
}

#[test]
fn en_grand_le_choix_se_dessine_et_le_panneau_n_en_garde_rien() {
    let dossier = Dossier::nouveau(&[("a.txt", "abcdef\nghijkl\n")]);
    let glisse = glisser((64.0 + 26.0, 50.0), (64.0 + 26.0 + 4.0 * SIGNE, 50.0));
    let mut gestes = vec![ESPACE.to_owned()];
    gestes.extend(glisse);
    let (image, _) = rendre(&dossier, "a.txt", &gestes, &[]);
    assert_eq!(image.pixel(100, 42), CHOISI[0].1);
    gestes.push(super::texte::ECHAP.to_owned());
    let (image, _) = rendre(&dossier, "a.txt", &gestes, &[]);
    let (sans, _) = rendre(&dossier, "a.txt", &[], &[]);
    let panneau = (101, 788, 1391, 1889);
    assert!(zone(&image, panneau) == zone(&sans, panneau));
}
