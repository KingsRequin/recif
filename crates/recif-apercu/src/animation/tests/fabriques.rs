//! Des GIF faits par les essais, avec l'encodeur de `gif`.

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use gif::{DisposalMethod, Encoder, Frame, Repeat};

/// Une image d'un GIF d'essai : sa place `(x, y, largeur, hauteur)`, ses indices de palette
/// (dans l'ordre du fichier : celui des passes pour une image entrelacée), sa disposition, son
/// délai en centièmes de seconde et son indice transparent.
pub struct Calque {
    pub rect: (u16, u16, u16, u16),
    pub indices: Vec<u8>,
    pub disposition: DisposalMethod,
    pub delai_cs: u16,
    pub transparent: Option<u8>,
    pub entrelacee: bool,
}

/// Une image d'une seule couleur, `indice`.
pub fn unie(
    rect: (u16, u16, u16, u16),
    indice: u8,
    disposition: DisposalMethod,
    delai_cs: u16,
) -> Calque {
    Calque {
        rect,
        indices: vec![indice; usize::from(rect.2) * usize::from(rect.3)],
        disposition,
        delai_cs,
        transparent: None,
        entrelacee: false,
    }
}

/// Écrit à `chemin` un GIF animé (il boucle) dont l'écran logique fait `ecran` pixels, sous la
/// palette globale `palette` (RGB).
pub fn ecrire_gif(
    chemin: &Path,
    ecran: (u16, u16),
    palette: &[u8],
    images: impl IntoIterator<Item = Calque>,
) {
    let sortie = BufWriter::new(File::create(chemin).unwrap());
    let mut gif = Encoder::new(sortie, ecran.0, ecran.1, palette).unwrap();
    gif.set_repeat(Repeat::Infinite).unwrap();
    for calque in images {
        let (left, top, width, height) = calque.rect;
        gif.write_frame(&Frame {
            delay: calque.delai_cs,
            dispose: calque.disposition,
            transparent: calque.transparent,
            left,
            top,
            width,
            height,
            interlaced: calque.entrelacee,
            buffer: calque.indices.as_slice().into(),
            ..Frame::default()
        })
        .unwrap();
    }
}
