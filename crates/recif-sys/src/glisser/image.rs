//! L'image qui suit la souris pendant un glisser. Sans elle, `SHDoDragDrop` la demande à la fenêtre par
//! `DI_GETDRAGIMAGE`, que Slint ne connaît pas, et prend alors son image générique : un carré blanc vide.

use std::ffi::c_void;
use std::io;
use std::ptr;

use recif_core::image::ImageRgba;
use windows::Win32::Foundation::{COLORREF, POINT, SIZE};
use windows::Win32::Graphics::Gdi::{
    BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS, DeleteObject, HBITMAP,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IDataObject};
use windows::Win32::UI::Shell::{
    CLSID_DragDropHelper, DSH_ALLOWDROPDESCRIPTIONTEXT, IDragSourceHelper2, SHDRAGIMAGE,
};
use windows::core::{PCWSTR, w};

use crate::donnees::{lire_format, poser_format};
use crate::erreurs::erreur_io;

/// Où l'aide au glisser de Windows garde l'image, dans les données, pour la fenêtre survolée : la taille, la
/// prise, un numéro et la couleur transparente, quatre octets par valeur, puis les pixels.
const PIXELS: PCWSTR = w!("DragImageBits");
const EN_TETE: usize = 24;

/// Ce que deux multiplications, la nôtre défaite et celle de Windows, peuvent changer à une composante.
const ARRONDIS: i32 = 3;

/// L'image d'un glisser, à l'échelle de l'écran d'où il part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageDuGlisser {
    pub image: ImageRgba,
    /// Où le pointeur la tient, depuis son coin en haut à gauche.
    pub prise: (i32, i32),
}

/// Pose `image` sur les données d'un glisser, avant son départ.
pub(super) fn poser(donnees: &IDataObject, image: &ImageDuGlisser) -> io::Result<()> {
    let ImageRgba {
        largeur, hauteur, ..
    } = image.image;
    let pixels = bgra_droit(&image.image.pixels);
    if pixels.is_empty() || pixels.len() != largeur as usize * hauteur as usize * 4 {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    let bitmap = Bitmap::de(&pixels, largeur as i32, hauteur as i32)?;
    let description = SHDRAGIMAGE {
        sizeDragImage: SIZE {
            cx: largeur as i32,
            cy: hauteur as i32,
        },
        ptOffset: POINT {
            x: image.prise.0,
            y: image.prise.1,
        },
        hbmpDragImage: bitmap.0,
        // Aucune couleur n'est transparente : l'alpha le dit.
        crColorKey: COLORREF(u32::MAX),
    };
    // SAFETY: COM est initialisé sur ce fil (OLE) ; objet valide, description vivante pendant l'appel.
    unsafe {
        let aide: IDragSourceHelper2 =
            CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER)
                .map_err(erreur_io)?;
        // Avant l'image : sans quoi « Déplacer vers… » ne s'écrirait pas à côté d'elle.
        aide.SetFlags(DSH_ALLOWDROPDESCRIPTIONTEXT.0 as u32)
            .map_err(erreur_io)?;
        aide.InitializeFromBitmap(&description, donnees)
            .map_err(erreur_io)?;
    }
    bitmap.ceder();
    rendre_opaque(donnees, &image.image)
}

/// Windows garde l'image aux trois quarts de son opacité : ses chiffres n'auraient plus assez de contraste sur un
/// fond sombre. Ses pixels se reposent entiers ; sous une autre forme que celle attendue, ils restent les siens.
fn rendre_opaque(donnees: &IDataObject, image: &ImageRgba) -> io::Result<()> {
    let mut octets = lire_format(donnees, PIXELS).unwrap_or_default();
    match remettre_entiers(&mut octets, image) {
        true => poser_format(donnees, PIXELS, &octets),
        false => Ok(()),
    }
}

/// Remet dans `octets` les pixels entiers d'`image`, si ce sont bien les siens, aux trois quarts : l'en-tête, puis
/// du BGRA prémultiplié, de bas en haut. Faux sinon, et rien ne change.
fn remettre_entiers(octets: &mut [u8], image: &ImageRgba) -> bool {
    let Some((entete, pixels)) = octets.split_at_mut_checked(EN_TETE) else {
        return false;
    };
    let (entete, _) = entete.as_chunks::<4>();
    let taille = [image.largeur.to_le_bytes(), image.hauteur.to_le_bytes()];
    if !entete.starts_with(&taille) || pixels.len() < image.pixels.len() {
        return false;
    }
    let lignes = image.pixels.chunks_exact(image.largeur as usize * 4).rev();
    let entiers = lignes.flat_map(|ligne| ligne.as_chunks::<4>().0);
    let entiers = entiers.map(|&[r, g, b, a]| [b, g, r, a]);
    let (pixels, _) = pixels.as_chunks_mut::<4>();
    let reduit = |(sien, entier): (&u8, u8)| {
        (i32::from(*sien) - i32::from(entier) * 3 / 4).abs() <= ARRONDIS
    };
    let mut paires = pixels.iter().zip(entiers.clone());
    if !paires.all(|(siens, entiers)| siens.iter().zip(entiers).all(reduit)) {
        return false;
    }
    for (pixel, entier) in pixels.iter_mut().zip(entiers) {
        *pixel = entier;
    }
    true
}

/// Ces pixels RGBA prémultipliés, en BGRA non prémultiplié : `InitializeFromBitmap` multiplie lui-même.
fn bgra_droit(pixels: &[u8]) -> Vec<u8> {
    let (pixels, _) = pixels.as_chunks::<4>();
    let droit = |&[r, g, b, a]: &[u8; 4]| {
        let entier = |c: u8| match a {
            0 => 0,
            _ => (u32::from(c) * 255 / u32::from(a)).min(255) as u8,
        };
        [entier(b), entier(g), entier(r), a]
    };
    pixels.iter().flat_map(droit).collect()
}

/// Un bitmap à nous, détruit s'il n'a pas été cédé.
struct Bitmap(HBITMAP);

impl Bitmap {
    /// `pixels`, de haut en bas : `largeur × hauteur × 4` octets.
    fn de(pixels: &[u8], largeur: i32, hauteur: i32) -> io::Result<Self> {
        let entete = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: largeur,
                biHeight: -hauteur,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = ptr::null_mut();
        // SAFETY: en-tête et pointeur vivants pendant l'appel ; Windows alloue `largeur × hauteur` pixels de
        // quatre octets, la taille de `pixels`, vérifiée par l'appelant.
        unsafe {
            let bitmap = CreateDIBSection(None, &entete, DIB_RGB_COLORS, &mut bits, None, 0)
                .map_err(erreur_io)?;
            ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast(), pixels.len());
            Ok(Self(bitmap))
        }
    }

    /// Windows l'a pris, et le détruira.
    fn ceder(self) {
        std::mem::forget(self);
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: notre bitmap, que rien d'autre ne tient.
        let _ = unsafe { DeleteObject(self.0.into()) };
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::*;
    use crate::com::OleSta;
    use crate::donnees::{donnees_a_glisser, lire_fichiers};
    use crate::essais::{jamais_au_premier_plan, nom_long};

    /// Deux pixels, l'un sur l'autre : rouge à moitié transparent, puis bleu.
    fn image() -> ImageDuGlisser {
        ImageDuGlisser {
            image: ImageRgba {
                largeur: 1,
                hauteur: 2,
                pixels: vec![128, 0, 0, 128, 0, 0, 255, 255],
            },
            prise: (1, 1),
        }
    }

    #[test]
    fn les_pixels_perdent_leur_multiplication() {
        assert_eq!(
            bgra_droit(&image().image.pixels),
            [0, 0, 255, 128, 255, 0, 0, 255]
        );
    }

    /// L'objet du shell entier, et celui d'un élément jeté, prennent l'image sans perdre leurs fichiers.
    #[test]
    fn l_image_se_pose_sur_les_deux_objets() {
        let _ole = OleSta::initialiser().unwrap();
        let dossier = tempfile::tempdir().unwrap();
        let fichier = nom_long(dossier.path()).join("x.txt");
        std::fs::write(&fichier, "x").unwrap();
        let chemins = [fichier];
        for noms in [vec![], vec![OsString::from("été.txt")]] {
            let donnees = donnees_a_glisser(&chemins, &noms).unwrap();
            assert_eq!(lire_format(&donnees, PIXELS), None);
            poser(&donnees, &image()).unwrap();
            let bits = lire_format(&donnees, PIXELS).expect("l'image");
            let debut: Vec<i32> = (bits.as_chunks::<4>().0.iter())
                .take(4)
                .map(|&octets| i32::from_le_bytes(octets))
                .collect();
            assert_eq!(debut, [1, 2, 1, 1], "la taille, puis la prise");
            // De bas en haut, et entiers : Windows les avait mis aux trois quarts.
            let pixels = [255, 0, 0, 255, 0, 0, 128, 128];
            assert_eq!(bits.get(EN_TETE..EN_TETE + 8), Some(&pixels[..]));
            let drapeaux = lire_format(&donnees, w!("DragSourceHelperFlags"));
            assert_eq!(drapeaux.map(|octets| octets[0]), Some(1), "la description");
            assert_eq!(lire_fichiers(&donnees).unwrap().unwrap().chemins, chemins);
        }
        jamais_au_premier_plan("l'image du glisser");
    }

    /// Une forme inconnue de Windows se laisse telle quelle : l'image serait décalée, ou retournée.
    #[test]
    fn seule_la_forme_attendue_se_remet_entiere() {
        let image = image().image;
        let entete = [1, 2, 1, 1, 7, -1].map(i32::to_le_bytes).concat();
        // De bas en haut : le bleu, puis le rouge, aux trois quarts. Windows arrondit la taille du bloc.
        let (bleu, rouge) = ([191, 0, 0, 191], [0, 0, 96, 96]);
        let attendue = [&entete[..], &bleu, &rouge, &[0; 8]].concat();
        let mut octets = attendue.clone();
        assert!(remettre_entiers(&mut octets, &image));
        let entiers = [255, 0, 0, 255, 0, 0, 128, 128];
        assert_eq!(octets, [&entete[..], &entiers, &[0; 8]].concat());

        let autres = [
            (
                "l'en-tête allongé",
                [&entete[..], &[0; 8], &bleu, &rouge].concat(),
            ),
            ("de haut en bas", [&entete[..], &rouge, &bleu].concat()),
            ("déjà entiers", [&entete[..], &entiers].concat()),
            ("trop court", [&entete[..], &bleu].concat()),
            ("sans en-tête", vec![0; 8]),
        ];
        let changees = autres.into_iter().filter(|(_, forme)| {
            let mut octets = forme.clone();
            remettre_entiers(&mut octets, &image) || octets != *forme
        });
        let changees: Vec<_> = changees.map(|(quoi, _)| quoi).collect();
        assert!(changees.is_empty(), "{changees:?}");
    }

    /// Windows arrondit à sa façon : chaque opacité, avec chaque couleur, se reconnaît quand même.
    #[test]
    fn chaque_opacite_se_reconnait() {
        let _ole = OleSta::initialiser().unwrap();
        let racine = tempfile::tempdir().unwrap();
        let fichier = racine.path().join("x.txt");
        std::fs::write(&fichier, "x").unwrap();
        let point = |i: u32| {
            let (a, c) = ((i / 256) as u8, (i % 256) as u8);
            [c.min(a), a - c.min(a), a / 2, a]
        };
        let image = ImageRgba {
            largeur: 256,
            hauteur: 256,
            pixels: (0..256 * 256).flat_map(point).collect(),
        };
        let donnees = donnees_a_glisser(&[fichier], &[]).unwrap();
        let prise = (0, 0);
        let glisse = ImageDuGlisser { image, prise };
        poser(&donnees, &glisse).unwrap();
        let octets = lire_format(&donnees, PIXELS).unwrap();
        // La dernière ligne, la première de Windows : opaque.
        assert_eq!(octets[EN_TETE..][..4], [127, 255, 0, 255]);
    }

    #[test]
    fn une_image_vide_se_refuse() {
        let _ole = OleSta::initialiser().unwrap();
        let donnees = donnees_a_glisser(&["C:\\x".into()], &["x".into()]).unwrap();
        let vide = ImageDuGlisser {
            image: ImageRgba {
                largeur: 0,
                hauteur: 0,
                pixels: vec![],
            },
            prise: (0, 0),
        };
        assert!(poser(&donnees, &vide).is_err());
    }
}
