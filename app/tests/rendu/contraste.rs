//! Le contraste d'un texte (APCA, R2632) : celui des deux palettes de `theme.slint`, couple par couple, et celui des
//! pixels d'un rendu.

use std::collections::{BTreeSet, HashMap};

use super::Image;

mod palette;
mod pixels;

/// Le contraste APCA de `couleur` sur `fond`, en valeur absolue, comme `outils/apca.py`.
pub fn lc(couleur: u32, fond: u32) -> f64 {
    let luminance = |c: u32| {
        let part = |decalage: u32, poids: f64| {
            poids * (f64::from((c >> decalage) & 0xFF) / 255.0).powf(2.4)
        };
        let y = part(16, 0.2126729) + part(8, 0.7151522) + part(0, 0.0721750);
        y + (0.022 - y).max(0.0).powf(1.414)
    };
    let (y, f) = (luminance(couleur), luminance(fond));
    let ecart = if f > y {
        f.powf(0.56) - y.powf(0.57)
    } else {
        y.powf(0.62) - f.powf(0.65)
    };
    (ecart * 114.0 - 2.7).max(0.0)
}

/// Le contraste de ce qui est écrit dans ce rectangle de l'image (gauche, haut, droite, bas) : le pixel le plus
/// net de l'encre sur la couleur la plus présente, son fond. 0 s'il est vide.
pub fn lc_du_texte(image: &Image, (gauche, haut, droite, bas): (u32, u32, u32, u32)) -> f64 {
    let points = (haut..bas).flat_map(|y| (gauche..droite).map(move |x| (x, y)));
    let mut compte = std::collections::HashMap::new();
    for (x, y) in points {
        *compte.entry(image.pixel(x, y)).or_insert(0u32) += 1;
    }
    let (&fond, _) = compte.iter().max_by_key(|&(_, n)| n).unwrap();
    compte.keys().map(|&c| lc(c, fond)).fold(0.0, f64::max)
}
