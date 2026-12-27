//! Ce que l'en-tête d'une image dit de son décodage, avant WIC (R342). WIC lit un JPEG ou un
//! PNG ordinaire par bandes à travers le réducteur : sa mémoire est celle de la sortie. Mais
//! un JPEG progressif garde tous ses coefficients jusqu'à sa dernière passe, et un PNG
//! entrelacé (Adam7) ses premières passes : leur mémoire suit la taille de l'image (mesuré à
//! 20 000 × 20 000 : 1 151 Mo et 770 Mo au plus haut, contre 6 et 7 Mo). De même, un GIF dont la
//! première image est entrelacée garde ses indices (388 Mo, contre 6 Mo, R351). Au-delà de
//! [`MEMOIRE_AU_PLUS`], l'aperçu les refuse sans les décoder.

use std::io::{self, Read, Seek, SeekFrom};

/// Ce qu'un décodage peut prendre au plus : l'appli tient sous 200 Mo avec une fenêtre ouverte
/// (conception), et le décodage passe par-dessus le reste.
pub(crate) const MEMOIRE_AU_PLUS: u64 = 128 << 20;

/// La signature d'un PNG.
const PNG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

/// Vrai si WIC lit l'image de `lecteur` par bandes, sa mémoire étant alors celle de la sortie, ou celle que juge
/// [`memoire_du_decodage`]. Un HEIC, un TIFF, un WebP ou un RAW peut se décoder d'un bloc.
pub(super) fn se_lit_par_bandes(lecteur: &mut (impl Read + Seek)) -> io::Result<bool> {
    let mut debut = [0u8; 4];
    lecteur.seek(SeekFrom::Start(0))?;
    if lire_tout(lecteur, &mut debut)?.is_none() {
        return Ok(false);
    }
    let connus: [&[u8]; 4] = [&PNG[..4], &[0xFF, 0xD8], b"GIF8", b"BM"];
    Ok(connus.iter().any(|signature| debut.starts_with(signature)))
}

/// La mémoire que prendrait le décodage de l'image lue par `lecteur`, quand elle suit la taille
/// de l'image et non celle de la sortie ; `None` pour une image lue par bandes, ou un en-tête
/// que ces règles ne reconnaissent pas (WIC en jugera). Le lecteur est laissé n'importe où.
pub(super) fn memoire_du_decodage(lecteur: &mut (impl Read + Seek)) -> io::Result<Option<u64>> {
    let mut debut = [0u8; 8];
    lecteur.seek(SeekFrom::Start(0))?;
    if lecteur.read(&mut debut)? < 2 {
        return Ok(None);
    }
    if debut == PNG {
        png_entrelace(lecteur)
    } else if debut[..2] == [0xFF, 0xD8] {
        lecteur.seek(SeekFrom::Start(2))?;
        jpeg_progressif(lecteur)
    } else if debut[..6] == *b"GIF87a" || debut[..6] == *b"GIF89a" {
        lecteur.seek(SeekFrom::Start(6))?;
        gif_entrelace(lecteur)
    } else {
        Ok(None)
    }
}

/// Un PNG entrelacé : ses lignes brutes, `largeur × hauteur × bits par pixel` (une borne haute :
/// WIC en a gardé la moitié, 770 Mo pour 1 600 Mo bruts en RGBA 8 bits). L'en-tête IHDR suit
/// la signature.
fn png_entrelace(lecteur: &mut impl Read) -> io::Result<Option<u64>> {
    let mut ihdr = [0u8; 25];
    if lire_tout(lecteur, &mut ihdr)?.is_none() || &ihdr[4..8] != b"IHDR" {
        return Ok(None);
    }
    let largeur = u64::from(u32::from_be_bytes(
        ihdr[8..12].try_into().unwrap_or_default(),
    ));
    let hauteur = u64::from(u32::from_be_bytes(
        ihdr[12..16].try_into().unwrap_or_default(),
    ));
    let (profondeur, couleur, entrelace) = (u64::from(ihdr[16]), ihdr[17], ihdr[20]);
    if entrelace != 1 {
        return Ok(None);
    }
    let canaux = match couleur {
        0 | 3 => 1,
        4 => 2,
        2 => 3,
        6 => 4,
        _ => return Ok(None),
    };
    Ok(Some((largeur * canaux * profondeur).div_ceil(8) * hauteur))
}

/// Un GIF dont la première image est entrelacée : ses indices, un octet par pixel de l'image
/// (WIC les garde jusqu'à la dernière passe : 388 Mo au plus haut mesurés pour 400 millions de
/// pixels). La palette globale et les extensions sont sautées jusqu'au descripteur de l'image.
fn gif_entrelace(lecteur: &mut (impl Read + Seek)) -> io::Result<Option<u64>> {
    let mut ecran = [0u8; 7];
    if lire_tout(lecteur, &mut ecran)?.is_none() {
        return Ok(None);
    }
    if ecran[4] & 0x80 != 0 {
        lecteur.seek(SeekFrom::Current(3 << ((ecran[4] & 7) + 1)))?;
    }
    // Une borne contre un fichier qui boucle ; un GIF a quelques extensions avant son image.
    for _ in 0..1024 {
        let mut bloc = [0u8; 1];
        if lire_tout(lecteur, &mut bloc)?.is_none() {
            return Ok(None);
        }
        match bloc[0] {
            // Une extension : son étiquette, puis ses sous-blocs jusqu'au bloc vide.
            0x21 => {
                let mut taille = [0u8; 2];
                if lire_tout(lecteur, &mut taille)?.is_none() {
                    return Ok(None);
                }
                let mut taille = taille[1];
                while taille != 0 {
                    lecteur.seek(SeekFrom::Current(i64::from(taille)))?;
                    let mut suivante = [0u8; 1];
                    if lire_tout(lecteur, &mut suivante)?.is_none() {
                        return Ok(None);
                    }
                    taille = suivante[0];
                }
            }
            0x2C => {
                let mut image = [0u8; 9];
                if lire_tout(lecteur, &mut image)?.is_none() || image[8] & 0x40 == 0 {
                    return Ok(None);
                }
                let cote = |i: usize| u64::from(u16::from_le_bytes([image[i], image[i + 1]]));
                return Ok(Some(cote(4) * cote(6)));
            }
            _ => return Ok(None),
        }
    }
    Ok(None)
}

/// Un JPEG progressif : ses coefficients, deux octets pour chacun des 64 d'un bloc de 8 × 8, pour
/// chaque composante à son échantillonnage (3 octets par pixel en 4:2:0 : 1 200 Mo estimés,
/// 1 151 mesurés à 20 000 × 20 000). Les segments sont sautés jusqu'à l'en-tête de l'image
/// (SOFn) ; aucun avant les données (SOS) : rien à dire.
fn jpeg_progressif(lecteur: &mut (impl Read + Seek)) -> io::Result<Option<u64>> {
    // Une borne contre un fichier qui boucle ; un JPEG a quelques segments avant son image.
    for _ in 0..1024 {
        let Some(marqueur) = marqueur_suivant(lecteur)? else {
            return Ok(None);
        };
        match marqueur {
            // Les marqueurs sans longueur.
            0x01 | 0xD0..=0xD7 => continue,
            // Les données ou la fin, avant toute image.
            0xD9 | 0xDA => return Ok(None),
            0xC0..=0xCF if !matches!(marqueur, 0xC4 | 0xC8 | 0xCC) => {
                return if matches!(marqueur, 0xC2 | 0xC6 | 0xCA | 0xCE) {
                    coefficients(lecteur)
                } else {
                    Ok(None)
                };
            }
            _ => {
                let mut longueur = [0u8; 2];
                if lire_tout(lecteur, &mut longueur)?.is_none() {
                    return Ok(None);
                }
                let longueur = u16::from_be_bytes(longueur);
                if longueur < 2 {
                    return Ok(None);
                }
                lecteur.seek(SeekFrom::Current(i64::from(longueur) - 2))?;
            }
        }
    }
    Ok(None)
}

/// Le marqueur suivant (l'octet après `FF`, les `FF` de remplissage sautés) ; `None` à la fin du
/// fichier ou hors d'un marqueur.
fn marqueur_suivant(lecteur: &mut impl Read) -> io::Result<Option<u8>> {
    let mut octet = [0u8; 1];
    if lire_tout(lecteur, &mut octet)?.is_none() || octet[0] != 0xFF {
        return Ok(None);
    }
    loop {
        if lire_tout(lecteur, &mut octet)?.is_none() {
            return Ok(None);
        }
        if octet[0] != 0xFF {
            return Ok(Some(octet[0]));
        }
    }
}

/// Les octets des coefficients d'un JPEG dont l'en-tête SOFn suit (après son marqueur).
fn coefficients(lecteur: &mut impl Read) -> io::Result<Option<u64>> {
    let mut entete = [0u8; 8];
    if lire_tout(lecteur, &mut entete)?.is_none() {
        return Ok(None);
    }
    let hauteur = u64::from(u16::from_be_bytes([entete[3], entete[4]]));
    let largeur = u64::from(u16::from_be_bytes([entete[5], entete[6]]));
    let nombre = usize::from(entete[7]);
    let mut composantes = vec![0u8; 3 * nombre];
    if nombre == 0 || lire_tout(lecteur, &mut composantes)?.is_none() {
        return Ok(None);
    }
    // Les facteurs d'échantillonnage (horizontal, vertical) de chaque composante.
    let facteurs: Vec<(u64, u64)> = composantes
        .chunks(3)
        .map(|c| (u64::from(c[1] >> 4).max(1), u64::from(c[1] & 0x0F).max(1)))
        .collect();
    let hmax = facteurs.iter().map(|f| f.0).max().unwrap_or(1);
    let vmax = facteurs.iter().map(|f| f.1).max().unwrap_or(1);
    let octets = facteurs
        .iter()
        .map(|&(h, v)| {
            let blocs_l = (largeur * h).div_ceil(hmax).div_ceil(8);
            let blocs_h = (hauteur * v).div_ceil(vmax).div_ceil(8);
            blocs_l * blocs_h * 64 * 2
        })
        .sum();
    Ok(Some(octets))
}

/// Remplit `tampon`, ou `None` si le fichier finit avant.
fn lire_tout(lecteur: &mut impl Read, tampon: &mut [u8]) -> io::Result<Option<()>> {
    match lecteur.read_exact(tampon) {
        Ok(()) => Ok(Some(())),
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests;
