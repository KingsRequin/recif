//! Dessine l'icône de Récif, `app/recif.ico` : la tuile Balise « dossier », la
//! tuile pleine « aller » du pack Balise avec le pictogramme
//! Lucide `folder`, aux couleurs du thème sombre de Récif (`app/ui/theme.slint` : `c-neutre`
//! pour la famille dossier, `encre` pour le trait).
//!
//! L'icône porte quatre tailles : 16, 32, 48 et 256 px. Chacune est dessinée à sa taille, et non
//! réduite de la grande : marges et rayons tombent sur des pixels entiers, et le pictogramme
//! grandit et s'épaissit aux petites tailles pour rester lisible.
//!
//! ```text
//! cd outils\icone
//! cargo run --release -j 1 -- [dossier des aperçus PNG]
//! ```

use std::fs;
use std::path::{Path, PathBuf};

use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Options, Tree};

/// La famille dossier, en thème sombre (`c-neutre`).
const TUILE: &str = "#E3E7EC";
/// Le pictogramme posé sur une tuile pleine (`encre`).
const ENCRE: &str = "#0B0C0E";
/// Le tracé de Lucide 0.460 `folder` (`app/icones/lucide/folder.svg`), sur sa grille de 24.
const DOSSIER: &str = "M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z";

/// Une taille de l'icône, en pixels : sa marge transparente, le rayon de la tuile, l'échelle du
/// pictogramme (pixels par unité de la grille de 24, en largeur et en hauteur), la place du
/// centre de la grille (12, 12) et l'épaisseur du trait.
struct Taille {
    cote: u32,
    marge: f32,
    rayon: f32,
    echelle: (f32, f32),
    centre: (f32, f32),
    epaisseur: f32,
}

/// La tuile de Balise sur sa touche de 144 : marge 8, rayon 30, pictogramme de 72 au trait de
/// 2,25 sur la grille de 24 (6,75 px). En 256, ces proportions telles quelles. En 16, 32 et 48,
/// le pictogramme grandit, son trait s'épaissit, et ses traits droits (x = 2 et 22, y = 6 et
/// 20 sur la grille) tombent sur des pixels entiers : un trait pair centré sur un entier, un
/// trait impair sur un demi. Les deux échelles diffèrent alors d'au plus 5 %.
const TAILLES: [Taille; 4] = [
    // x : 3 et 13 ; y : 5 et 12 ; trait de 2.
    Taille {
        cote: 16,
        marge: 1.0,
        rayon: 3.0,
        echelle: (0.5, 0.5),
        centre: (8.0, 8.0),
        epaisseur: 2.0,
    },
    // x : 9 et 24 ; y : 12 et 22 ; trait de 2.
    Taille {
        cote: 32,
        marge: 2.0,
        rayon: 6.5,
        echelle: (0.75, 10.0 / 14.0),
        centre: (16.5, 12.0 + 60.0 / 14.0),
        epaisseur: 2.0,
    },
    // x : 13,5 et 35,5 ; y : 17,5 et 32,5 ; trait de 3.
    Taille {
        cote: 48,
        marge: 3.0,
        rayon: 10.0,
        echelle: (1.1, 15.0 / 14.0),
        centre: (24.5, 17.5 + 90.0 / 14.0),
        epaisseur: 3.0,
    },
    Taille {
        cote: 256,
        marge: 14.0,
        rayon: 53.0,
        echelle: (128.0 / 24.0, 128.0 / 24.0),
        centre: (128.0, 128.0),
        epaisseur: 12.0,
    },
];

/// Le SVG d'une taille, en pixels.
fn svg(t: &Taille) -> String {
    let n = t.cote as f32;
    let cote_tuile = n - 2.0 * t.marge;
    let (ex, ey) = t.echelle;
    let (cx, cy) = t.centre;
    // Le trait est donné en pixels : sur la grille, il est divisé par l'échelle.
    let epaisseur = t.epaisseur / ((ex + ey) / 2.0);
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{n}" height="{n}" viewBox="0 0 {n} {n}">
<rect x="{m}" y="{m}" width="{cote_tuile}" height="{cote_tuile}" rx="{r}" fill="{TUILE}"/>
<g transform="translate({cx} {cy}) scale({ex} {ey}) translate(-12 -12)" fill="none" stroke="{ENCRE}" stroke-width="{epaisseur}" stroke-linecap="round" stroke-linejoin="round">
<path d="{DOSSIER}"/>
</g>
</svg>"##,
        m = t.marge,
        r = t.rayon,
    )
}

/// L'image PNG d'une taille.
fn png(t: &Taille) -> Vec<u8> {
    let arbre = Tree::from_str(&svg(t), &Options::default()).expect("SVG de l'icône");
    let mut image = Pixmap::new(t.cote, t.cote).expect("image de l'icône");
    resvg::render(&arbre, Transform::identity(), &mut image.as_mut());
    image.encode_png().expect("PNG de l'icône")
}

/// Un fichier ICO dont chaque image est un PNG (lu par Windows depuis Vista).
fn ico(images: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut sortie = Vec::new();
    // En-tête : réservé, type 1 (icône), nombre d'images.
    sortie.extend_from_slice(&0u16.to_le_bytes());
    sortie.extend_from_slice(&1u16.to_le_bytes());
    sortie.extend_from_slice(&(images.len() as u16).to_le_bytes());
    let mut decalage = 6 + 16 * images.len() as u32;
    for (cote, donnees) in images {
        // 256 s'écrit 0.
        let octet = if *cote >= 256 { 0 } else { *cote as u8 };
        sortie.extend_from_slice(&[octet, octet, 0, 0]);
        // Plans et bits par pixel.
        sortie.extend_from_slice(&1u16.to_le_bytes());
        sortie.extend_from_slice(&32u16.to_le_bytes());
        sortie.extend_from_slice(&(donnees.len() as u32).to_le_bytes());
        sortie.extend_from_slice(&decalage.to_le_bytes());
        decalage += donnees.len() as u32;
    }
    for (_, donnees) in images {
        sortie.extend_from_slice(donnees);
    }
    sortie
}

fn main() {
    let racine = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let apercus: Option<PathBuf> = std::env::args_os().nth(1).map(PathBuf::from);
    let images: Vec<(u32, Vec<u8>)> = TAILLES.iter().map(|t| (t.cote, png(t))).collect();
    if let Some(dossier) = &apercus {
        fs::create_dir_all(dossier).expect("dossier des aperçus");
        for (cote, donnees) in &images {
            fs::write(dossier.join(format!("recif-{cote}.png")), donnees).expect("aperçu");
        }
    }
    let cible = racine.join("app").join("recif.ico");
    fs::write(&cible, ico(&images)).expect("écriture de recif.ico");
    println!("{} écrit ({} tailles)", cible.display(), images.len());
}
