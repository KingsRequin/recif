//! La petite image qu'un appareil glisse dans l'en-tête de ses photos : elle suffit à une miniature, sans lire la photo
//! entière. Tout y vient d'un hôte : aucune longueur n'est crue, et ce qui ne tient pas debout ne rend rien.

use std::ops::Range;

use crate::image::ImageRgba;

const TIFF_COMPRESSION: u16 = 0x0103;
const TIFF_ORIENTATION: u16 = 0x0112;
const JPEG_DEBUT: u16 = 0x0201;
const JPEG_LONGUEUR: u16 = 0x0202;
/// Une vignette en JPEG, la seule qu'écrivent les appareils d'aujourd'hui.
const EN_JPEG: u32 = 6;

/// La vignette d'une photo : où elle est dans ce qui a été lu, et comment la tourner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VignetteExif {
    pub octets: Range<usize>,
    pub orientation: u16,
}

/// Celle du JPEG dont `octets` est le début ; `None` s'il n'en a pas, ou si elle n'y est pas entière.
pub fn vignette_exif(octets: &[u8]) -> Option<VignetteExif> {
    let debut = tiff_dans(octets)?;
    let tiff = Tiff::nouveau(&octets[debut.clone()])?;
    let premier = tiff.repertoire(tiff.u32(4)?)?;
    let orientation = premier.valeur(TIFF_ORIENTATION).unwrap_or(1);
    let vignette = tiff.repertoire(premier.suivant?)?;
    if vignette
        .valeur(TIFF_COMPRESSION)
        .is_some_and(|c| c != EN_JPEG)
    {
        return None;
    }
    let ou = usize::try_from(vignette.valeur(JPEG_DEBUT)?).ok()?;
    let longueur = usize::try_from(vignette.valeur(JPEG_LONGUEUR)?).ok()?;
    let fin = ou.checked_add(longueur)?;
    let image = tiff.octets.get(ou..fin)?;
    image.starts_with(&[0xff, 0xd8]).then(|| VignetteExif {
        octets: debut.start + ou..debut.start + fin,
        orientation: u16::try_from(orientation).unwrap_or(1),
    })
}

/// Le bloc TIFF du segment `Exif` d'un JPEG.
fn tiff_dans(octets: &[u8]) -> Option<Range<usize>> {
    if !octets.starts_with(&[0xff, 0xd8]) {
        return None;
    }
    let mut ici = 2;
    loop {
        let entete = octets.get(ici..ici + 4)?;
        let (marque, longueur) = (entete[1], u16::from_be_bytes([entete[2], entete[3]]));
        // Le début de l'image elle-même : plus aucun en-tête après.
        if entete[0] != 0xff || marque == 0xda || longueur < 2 {
            return None;
        }
        let corps = ici + 4..ici + 2 + usize::from(longueur);
        if marque == 0xe1 && octets.get(corps.start..)?.starts_with(b"Exif\0\0") {
            let fin = corps.end.min(octets.len());
            return (corps.start + 6 < fin).then_some(corps.start + 6..fin);
        }
        ici = corps.end;
    }
}

struct Tiff<'a> {
    octets: &'a [u8],
    petit_boutiste: bool,
}

struct Repertoire<'a> {
    tiff: &'a Tiff<'a>,
    entrees: Range<usize>,
    /// Où est le suivant, s'il y en a un.
    suivant: Option<u32>,
}

impl<'a> Tiff<'a> {
    fn nouveau(octets: &'a [u8]) -> Option<Self> {
        let petit_boutiste = match octets.get(..4)? {
            b"II*\0" => true,
            b"MM\0*" => false,
            _ => return None,
        };
        Some(Self {
            octets,
            petit_boutiste,
        })
    }

    fn u16(&self, ou: usize) -> Option<u16> {
        let lu = self.octets.get(ou..ou.checked_add(2)?)?.try_into().ok()?;
        Some(match self.petit_boutiste {
            true => u16::from_le_bytes(lu),
            false => u16::from_be_bytes(lu),
        })
    }

    fn u32(&self, ou: usize) -> Option<u32> {
        let lu = self.octets.get(ou..ou.checked_add(4)?)?.try_into().ok()?;
        Some(match self.petit_boutiste {
            true => u32::from_le_bytes(lu),
            false => u32::from_be_bytes(lu),
        })
    }

    fn repertoire(&'a self, ou: u32) -> Option<Repertoire<'a>> {
        let ou = usize::try_from(ou).ok()?;
        let entrees = ou.checked_add(2)?;
        let fin = entrees.checked_add(usize::from(self.u16(ou)?) * 12)?;
        (fin <= self.octets.len()).then(|| Repertoire {
            tiff: self,
            entrees: entrees..fin,
            suivant: self.u32(fin).filter(|&suivant| suivant != 0),
        })
    }
}

impl Repertoire<'_> {
    /// La valeur entière de cette étiquette.
    fn valeur(&self, etiquette: u16) -> Option<u32> {
        let mut entrees = self.entrees.clone().step_by(12);
        let ici = entrees.find(|&ici| self.tiff.u16(ici) == Some(etiquette))?;
        match self.tiff.u16(ici + 2)? {
            3 => self.tiff.u16(ici + 8).map(u32::from),
            4 => self.tiff.u32(ici + 8),
            _ => None,
        }
    }
}

/// `image`, stockée selon cette orientation EXIF (de 1 à 8), telle qu'elle se regarde ; toute autre la laisse.
pub fn redresser(image: ImageRgba, orientation: u16) -> ImageRgba {
    if !(2..=8).contains(&orientation) {
        return image;
    }
    let (l, h) = (image.largeur as usize, image.hauteur as usize);
    let couchee = orientation >= 5;
    let (largeur, hauteur) = if couchee { (h, l) } else { (l, h) };
    let mut pixels = Vec::with_capacity(image.pixels.len());
    for y in 0..hauteur {
        for x in 0..largeur {
            let (sx, sy) = match orientation {
                2 => (l - 1 - x, y),
                3 => (l - 1 - x, h - 1 - y),
                4 => (x, h - 1 - y),
                5 => (y, x),
                6 => (y, h - 1 - x),
                7 => (l - 1 - y, h - 1 - x),
                _ => (l - 1 - y, x),
            };
            let ici = (sy * l + sx) * 4;
            pixels.extend_from_slice(&image.pixels[ici..ici + 4]);
        }
    }
    ImageRgba {
        largeur: largeur as u32,
        hauteur: hauteur as u32,
        pixels,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Une photo dont l'en-tête porte `vignette`, à cette orientation, puis `suite`.
    fn photo(vignette: &[u8], orientation: u16, petit: bool) -> Vec<u8> {
        let deux = |v: u16| {
            if petit {
                v.to_le_bytes()
            } else {
                v.to_be_bytes()
            }
        };
        let quatre = |v: u32| {
            if petit {
                v.to_le_bytes()
            } else {
                v.to_be_bytes()
            }
        };
        let entree = |etiquette, valeur: u32| {
            let mut octets = [deux(etiquette), deux(4)].concat();
            octets.extend(quatre(1));
            octets.extend(quatre(valeur));
            octets
        };
        let mut tiff = if petit { b"II*\0" } else { b"MM\0*" }.to_vec();
        tiff.extend(quatre(8));
        tiff.extend(deux(1));
        tiff.extend([deux(TIFF_ORIENTATION), deux(3)].concat());
        tiff.extend(quatre(1));
        tiff.extend([deux(orientation), deux(0)].concat());
        tiff.extend(quatre(26));
        tiff.extend(deux(3));
        tiff.extend(entree(TIFF_COMPRESSION, EN_JPEG));
        tiff.extend(entree(JPEG_DEBUT, 68));
        tiff.extend(entree(JPEG_LONGUEUR, vignette.len() as u32));
        tiff.extend(quatre(0));
        assert_eq!(tiff.len(), 68);
        tiff.extend(vignette);
        let mut jpeg = vec![0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 2, 0xff, 0xe1];
        jpeg.extend((tiff.len() as u16 + 8).to_be_bytes());
        jpeg.extend(b"Exif\0\0");
        jpeg.extend(tiff);
        jpeg.extend([0xff, 0xda, 0, 2, 9, 9, 9]);
        jpeg
    }

    const VIGNETTE: &[u8] = &[0xff, 0xd8, 1, 2, 3, 0xff, 0xd9];

    #[test]
    fn la_vignette_se_trouve_dans_les_deux_sens_d_octets() {
        for petit in [true, false] {
            let photo = photo(VIGNETTE, 6, petit);
            let trouvee = vignette_exif(&photo).unwrap();
            assert_eq!(&photo[trouvee.octets], VIGNETTE);
            assert_eq!(trouvee.orientation, 6);
        }
    }

    /// Coupée ou retouchée n'importe où, une photo ne rend qu'une vignette entière, ou rien.
    #[test]
    fn un_en_tete_hostile_ne_rend_rien_et_ne_panique_pas() {
        let bonne = photo(VIGNETTE, 1, true);
        let fin = vignette_exif(&bonne).unwrap().octets.end;
        for coupe in 0..bonne.len() {
            assert_eq!(
                vignette_exif(&bonne[..coupe]).is_some(),
                coupe >= fin,
                "{coupe}"
            );
        }
    }

    /// Des longueurs et des décalages menteurs ne font rien lire hors de l'en-tête, même encore dans le fichier.
    #[test]
    fn un_en_tete_menteur_ne_fait_pas_sortir_de_l_en_tete() {
        let bonne = photo(VIGNETTE, 1, true);
        const DEBUT: usize = 18 + 48;
        const LONGUEUR: usize = 18 + 60;
        let mentir = |ou: usize, valeur: u32| {
            let mut fausse = bonne.clone();
            fausse[ou..ou + 4].copy_from_slice(&valeur.to_le_bytes());
            vignette_exif(&fausse)
        };
        assert!(mentir(DEBUT, 68).is_some() && mentir(LONGUEUR, 7).is_some());
        for (ou, valeur) in [
            (LONGUEUR, 8),
            (LONGUEUR, u32::MAX),
            (DEBUT, 67),
            (DEBUT, 75),
            (DEBUT, u32::MAX),
        ] {
            assert_eq!(mentir(ou, valeur).map(|v| v.octets), None, "{ou} {valeur}");
        }
        // Aucun octet abîmé ne fait paniquer.
        for rang in 0..bonne.len() {
            for valeur in [0, 1, 0x7f, 0x80, 0xff] {
                let mut abimee = bonne.clone();
                abimee[rang] = valeur;
                let _ = vignette_exif(&abimee);
            }
        }
    }

    #[test]
    fn redresser_suit_les_huit_orientations() {
        // Deux de large, trois de haut : 1 2 / 3 4 / 5 6.
        let image = || ImageRgba {
            largeur: 2,
            hauteur: 3,
            pixels: (1..=6_u8).flat_map(|n| [n; 4]).collect(),
        };
        for (orientation, largeur, attendu) in [
            (1, 2, [1, 2, 3, 4, 5, 6]),
            (2, 2, [2, 1, 4, 3, 6, 5]),
            (3, 2, [6, 5, 4, 3, 2, 1]),
            (4, 2, [5, 6, 3, 4, 1, 2]),
            (5, 3, [1, 3, 5, 2, 4, 6]),
            (6, 3, [5, 3, 1, 6, 4, 2]),
            (7, 3, [6, 4, 2, 5, 3, 1]),
            (8, 3, [2, 4, 6, 1, 3, 5]),
            (9, 2, [1, 2, 3, 4, 5, 6]),
        ] {
            let droite = redresser(image(), orientation);
            let lus: Vec<_> = droite.pixels.iter().step_by(4).copied().collect();
            assert_eq!(
                (droite.largeur, &lus[..]),
                (largeur, &attendu[..]),
                "{orientation}"
            );
        }
    }
}
