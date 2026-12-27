//! Les images d'essai, faites par les tests dans un dossier temporaire, ligne après ligne
//! (jamais entières en mémoire, même à 20 000 × 20 000) : PNG simple ou entrelacé, JPEG
//! progressif ; et les médias d'essai des rendus.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

pub(crate) fn media(nom: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../outils/rendus/medias")
        .join(nom)
}

/// Écrit un PNG RGBA de `largeur` × `hauteur`, chaque pixel donné par `couleur`.
pub(crate) fn png(
    chemin: &Path,
    largeur: u32,
    hauteur: u32,
    couleur: impl Fn(u32, u32) -> [u8; 4],
) {
    let fichier = BufWriter::new(File::create(chemin).unwrap());
    let mut encodeur = ::png::Encoder::new(fichier, largeur, hauteur);
    encodeur.set_color(::png::ColorType::Rgba);
    encodeur.set_depth(::png::BitDepth::Eight);
    let mut ecrivain = encodeur.write_header().unwrap();
    let mut flux = ecrivain.stream_writer().unwrap();
    let mut ligne = vec![0u8; largeur as usize * 4];
    for y in 0..hauteur {
        for x in 0..largeur {
            let i = x as usize * 4;
            ligne[i..i + 4].copy_from_slice(&couleur(x, y));
        }
        flux.write_all(&ligne).unwrap();
    }
    flux.finish().unwrap();
}

/// Un damier de cases de 100 px, rouge sombre et bleu clair.
pub(super) fn damier(x: u32, y: u32) -> [u8; 4] {
    if (x / 100 + y / 100).is_multiple_of(2) {
        [200, 30, 30, 255]
    } else {
        [30, 120, 230, 255]
    }
}

/// La couleur du pixel `(x, y)` des images en dégradé de `cote` × `cote` : un dégradé.
pub(super) fn degrade(x: u32, y: u32, cote: u32) -> [u8; 4] {
    [(x * 255 / cote) as u8, (y * 255 / cote) as u8, 120, 255]
}

/// Un JPEG progressif de `cote` × `cote`, ses lignes faites à la demande de l'encodeur.
struct Progressif(u16);

impl jpeg_encoder::ImageBuffer for Progressif {
    fn get_jpeg_color_type(&self) -> jpeg_encoder::JpegColorType {
        jpeg_encoder::JpegColorType::Ycbcr
    }

    fn width(&self) -> u16 {
        self.0
    }

    fn height(&self) -> u16 {
        self.0
    }

    fn fill_buffers(&self, y: u16, buffers: &mut [Vec<u8>; 4]) {
        for x in 0..self.0 {
            let [r, v, b, _] = degrade(u32::from(x), u32::from(y), u32::from(self.0));
            let (luma, cb, cr) = jpeg_encoder::rgb_to_ycbcr(r, v, b);
            buffers[0].push(luma);
            buffers[1].push(cb);
            buffers[2].push(cr);
        }
    }
}

/// Écrit un JPEG progressif de `cote` × `cote` (l'encodeur garde ses coefficients, pas
/// l'image).
pub(super) fn jpeg_progressif(chemin: &Path, cote: u16) {
    let mut encodeur = jpeg_encoder::Encoder::new_file(chemin, 85).unwrap();
    encodeur.set_progressive(true);
    encodeur.encode_image(Progressif(cote)).unwrap();
}

/// Les données compressées d'un PNG, versées dans des IDAT d'un Mo.
struct Idat<'a, W: Write> {
    png: &'a mut ::png::Writer<W>,
    tampon: Vec<u8>,
}

impl<W: Write> Idat<'_, W> {
    fn vider(&mut self) -> std::io::Result<()> {
        if !self.tampon.is_empty() {
            self.png
                .write_chunk(::png::chunk::IDAT, &self.tampon)
                .map_err(std::io::Error::other)?;
            self.tampon.clear();
        }
        Ok(())
    }
}

impl<W: Write> Write for Idat<'_, W> {
    fn write(&mut self, octets: &[u8]) -> std::io::Result<usize> {
        self.tampon.extend_from_slice(octets);
        if self.tampon.len() >= 1 << 20 {
            self.vider()?;
        }
        Ok(octets.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.vider()
    }
}

/// Écrit un PNG RGBA entrelacé (Adam7) de `cote` × `cote`, passe après passe et ligne après
/// ligne, chacune filtrée « Sub » : jamais l'image entière en mémoire (`png` n'écrit pas
/// l'entrelacé).
pub(super) fn png_entrelace(chemin: &Path, cote: u32) {
    const PASSES: [(u32, u32, u32, u32); 7] = [
        (0, 0, 8, 8),
        (4, 0, 8, 8),
        (0, 4, 4, 8),
        (2, 0, 4, 4),
        (0, 2, 2, 4),
        (1, 0, 2, 2),
        (0, 1, 1, 2),
    ];
    let mut info = ::png::Info::with_size(cote, cote);
    info.color_type = ::png::ColorType::Rgba;
    info.bit_depth = ::png::BitDepth::Eight;
    info.interlaced = true;
    let fichier = BufWriter::new(File::create(chemin).unwrap());
    let mut png = ::png::Encoder::with_info(fichier, info)
        .unwrap()
        .write_header()
        .unwrap();
    let mut compresseur = fdeflate::Compressor::new(Idat {
        png: &mut png,
        tampon: Vec::new(),
    })
    .unwrap();
    let mut ligne = Vec::new();
    for (x0, y0, dx, dy) in PASSES {
        let colonnes = cote.saturating_sub(x0).div_ceil(dx);
        let lignes = cote.saturating_sub(y0).div_ceil(dy);
        if colonnes == 0 {
            continue;
        }
        for j in 0..lignes {
            ligne.clear();
            ligne.push(1);
            let mut avant = [0u8; 4];
            for i in 0..colonnes {
                let pixel = degrade(x0 + i * dx, y0 + j * dy, cote);
                ligne.extend(pixel.iter().zip(avant).map(|(p, a)| p.wrapping_sub(a)));
                avant = pixel;
            }
            compresseur.write_data(&ligne).unwrap();
        }
    }
    compresseur.finish().unwrap().vider().unwrap();
    png.finish().unwrap();
}

/// La signature et l'en-tête IHDR d'un PNG RGBA de 20 000 × 20 000, sans données.
pub(crate) fn entete_png(entrelace: bool) -> Vec<u8> {
    let mut octets = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];
    octets.extend_from_slice(b"IHDR");
    octets.extend_from_slice(&20_000u32.to_be_bytes());
    octets.extend_from_slice(&20_000u32.to_be_bytes());
    octets.extend_from_slice(&[8, 6, 0, 0, u8::from(entrelace), 0, 0, 0, 0]);
    octets
}

/// Le début d'un JPEG de 20 000 × 20 000 en 4:2:0 : un segment APP0, puis l'en-tête de
/// l'image `sof` (0xC0 : ordinaire, 0xC2 : progressif), sans données.
pub(crate) fn entete_jpeg(sof: u8) -> Vec<u8> {
    let mut octets = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 16];
    octets.extend_from_slice(b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
    octets.extend_from_slice(&[0xFF, sof, 0, 17, 8]);
    octets.extend_from_slice(&20_000u16.to_be_bytes());
    octets.extend_from_slice(&20_000u16.to_be_bytes());
    octets.extend_from_slice(&[3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
    octets
}

/// Un TIFF gris de `cote` pixels, noir, compressé : énorme une fois décodé, petit sur le disque.
pub fn tiff(cote: u32) -> Vec<u8> {
    let mut ligne = Vec::new();
    let mut reste = cote as usize;
    while reste > 0 {
        let suite = reste.min(128);
        ligne.extend([(257 - suite) as u8, 0]);
        reste -= suite;
    }
    let donnees = ligne.repeat(cote as usize);
    let mut tiff = b"II*\0\x08\0\0\0\x09\0".to_vec();
    let entrees: [(u16, u16, u32); 9] = [
        (256, 4, cote),
        (257, 4, cote),
        (258, 3, 8),
        (259, 3, 32773),
        (262, 3, 1),
        (273, 4, 122),
        (277, 3, 1),
        (278, 4, cote),
        (279, 4, donnees.len() as u32),
    ];
    for (etiquette, genre, valeur) in entrees {
        tiff.extend(etiquette.to_le_bytes());
        tiff.extend(genre.to_le_bytes());
        tiff.extend(1_u32.to_le_bytes());
        tiff.extend(valeur.to_le_bytes());
    }
    tiff.extend([0; 4]);
    tiff.extend(donnees);
    tiff
}
