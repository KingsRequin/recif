//! Une image décodée, telle que les lecteurs la rendent et que l'interface la montre.

use std::fmt;

/// Une image en RGBA8 prémultiplié, de haut en bas, prête pour
/// `slint::Image::from_rgba8_premultiplied`.
#[derive(Clone, PartialEq, Eq)]
pub struct ImageRgba {
    pub largeur: u32,
    pub hauteur: u32,
    /// `largeur × hauteur × 4` octets.
    pub pixels: Vec<u8>,
}

impl fmt::Debug for ImageRgba {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "ImageRgba({}×{}, {} octets)",
            self.largeur,
            self.hauteur,
            self.pixels.len()
        )
    }
}
