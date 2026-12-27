//! Les étapes du décodage par WIC, d'une source à l'autre : convertir, mettre à l'échelle,
//! couper, orienter, puis copier les pixels par bandes.

use recif_core::apercu::Jeton;
use recif_core::apercu::cadrage::Region;
use recif_core::image::ImageRgba;
use windows::Win32::Graphics::Imaging::{
    GUID_WICPixelFormat32bppPRGBA, IWICBitmapSource, IWICImagingFactory, WICBitmapCacheOnLoad,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeHighQualityCubic,
    WICBitmapPaletteTypeCustom, WICBitmapTransformFlipHorizontal, WICBitmapTransformFlipVertical,
    WICBitmapTransformOptions, WICBitmapTransformRotate90, WICBitmapTransformRotate180,
    WICBitmapTransformRotate270, WICRect,
};
use windows::core::Interface;

use super::echec;
use crate::Echec;

/// `source` en RGBA prémultiplié.
pub(super) fn convertir(
    wic: &IWICImagingFactory,
    source: &IWICBitmapSource,
) -> Result<IWICBitmapSource, Echec> {
    // SAFETY: appels COM sur des objets valides ; le GUID est une constante.
    unsafe {
        let convertisseur = wic.CreateFormatConverter().map_err(echec)?;
        convertisseur
            .Initialize(
                source,
                &GUID_WICPixelFormat32bppPRGBA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .map_err(echec)?;
        convertisseur.cast().map_err(echec)
    }
}

/// Les lignes copiées d'un coup : entre deux bandes, un jeton périmé arrête la lecture. Le
/// décodage se fait pendant la copie (WIC lit à la demande, à travers le réducteur).
const BANDE: u32 = 64;

/// `source` (de `de` pixels) mise à `a` pixels, réduite ou agrandie, en bicubique de qualité ;
/// telle quelle à la même taille.
pub(crate) fn redimensionner(
    wic: &IWICImagingFactory,
    source: &IWICBitmapSource,
    de: (u32, u32),
    a: (u32, u32),
) -> Result<IWICBitmapSource, Echec> {
    if de == a {
        return Ok(source.clone());
    }
    // SAFETY: appels COM sur des objets valides.
    unsafe {
        let reducteur = wic.CreateBitmapScaler().map_err(echec)?;
        reducteur
            .Initialize(source, a.0, a.1, WICBitmapInterpolationModeHighQualityCubic)
            .map_err(echec)?;
        reducteur.cast().map_err(echec)
    }
}

/// Le rectangle `region` de `source`, lu à la demande.
pub(super) fn couper(
    wic: &IWICImagingFactory,
    source: &IWICBitmapSource,
    region: Region,
) -> Result<IWICBitmapSource, Echec> {
    let rect = WICRect {
        X: entier(region.x)?,
        Y: entier(region.y)?,
        Width: entier(region.largeur)?,
        Height: entier(region.hauteur)?,
    };
    // SAFETY: appels COM sur des objets valides ; le rectangle vit pendant l'appel (WIC le
    // copie).
    unsafe {
        let ciseaux = wic.CreateBitmapClipper().map_err(echec)?;
        ciseaux.Initialize(source, &rect).map_err(echec)?;
        ciseaux.cast().map_err(echec)
    }
}

/// `image` (RGBA prémultiplié), source de WIC ; il en garde une copie.
pub(super) fn en_memoire(
    wic: &IWICImagingFactory,
    image: &ImageRgba,
) -> Result<IWICBitmapSource, Echec> {
    // SAFETY: le tampon a `hauteur` lignes de `largeur × 4` octets et vit pendant l'appel ;
    // WIC le copie.
    unsafe {
        wic.CreateBitmapFromMemory(
            image.largeur,
            image.hauteur,
            &GUID_WICPixelFormat32bppPRGBA,
            image.largeur * 4,
            &image.pixels,
        )
    }
    .map_err(echec)?
    .cast()
    .map_err(echec)
}

/// `source`, du repère stocké, redressée selon l'orientation EXIF : un quart de tour puis,
/// pour 5 et 7, un miroir. WIC ne dit pas dans quel ordre il applique un quart de tour et un
/// miroir donnés ensemble : ils passent l'un après l'autre.
pub(super) fn orienter(
    wic: &IWICImagingFactory,
    source: &IWICBitmapSource,
    orientation: u16,
) -> Result<IWICBitmapSource, Echec> {
    let (tour, miroir) = match orientation {
        2 => (None, Some(WICBitmapTransformFlipHorizontal)),
        3 => (Some(WICBitmapTransformRotate180), None),
        4 => (None, Some(WICBitmapTransformFlipVertical)),
        5 => (
            Some(WICBitmapTransformRotate90),
            Some(WICBitmapTransformFlipHorizontal),
        ),
        6 => (Some(WICBitmapTransformRotate90), None),
        7 => (
            Some(WICBitmapTransformRotate270),
            Some(WICBitmapTransformFlipHorizontal),
        ),
        8 => (Some(WICBitmapTransformRotate270), None),
        _ => (None, None),
    };
    let mut image = source.clone();
    for transformation in [tour, miroir].into_iter().flatten() {
        image = transformer(wic, &image, transformation)?;
    }
    Ok(image)
}

fn transformer(
    wic: &IWICImagingFactory,
    source: &IWICBitmapSource,
    transformation: WICBitmapTransformOptions,
) -> Result<IWICBitmapSource, Echec> {
    // SAFETY: appels COM sur des objets valides. Le résultat est gardé en mémoire : la
    // transformation suivante lit ses pixels dans tous les sens.
    unsafe {
        let tourneur = wic.CreateBitmapFlipRotator().map_err(echec)?;
        tourneur.Initialize(source, transformation).map_err(echec)?;
        let memoire = wic
            .CreateBitmapFromSource(&tourneur, WICBitmapCacheOnLoad)
            .map_err(echec)?;
        memoire.cast().map_err(echec)
    }
}

/// Les pixels de `source`, de `taille` pixels, en RGBA prémultiplié (ce que Slint montre),
/// copiés par bandes de [`BANDE`] lignes : avant chacune, un `jeton` périmé rend `Annule`.
pub(crate) fn pixels(
    wic: &IWICImagingFactory,
    source: &IWICBitmapSource,
    taille: (u32, u32),
    jeton: Option<&Jeton>,
) -> Result<ImageRgba, Echec> {
    let rgba = convertir(wic, source)?;
    let ligne = taille.0.checked_mul(4).ok_or(Echec::TropGros)?;
    let octets =
        usize::try_from(u64::from(ligne) * u64::from(taille.1)).map_err(|_| Echec::TropGros)?;
    let mut tampon = vec![0; octets];
    let largeur = entier(taille.0)?;
    par_bandes(&mut tampon, ligne, jeton, |y, hauteur, bande| {
        let rect = WICRect {
            X: 0,
            Y: y,
            Width: largeur,
            Height: hauteur,
        };
        // SAFETY: la bande a exactement `Height` lignes de `ligne` octets ; le rectangle est
        // dans l'image et vit pendant l'appel.
        unsafe { rgba.CopyPixels(&rect, ligne, bande) }.map_err(echec)
    })?;
    Ok(ImageRgba {
        largeur: taille.0,
        hauteur: taille.1,
        pixels: tampon,
    })
}

/// Remplit `tampon`, fait de lignes de `ligne` octets, par bandes de [`BANDE`] lignes :
/// `copier` reçoit la première ligne de la bande, son nombre de lignes et ses octets. Avant
/// chaque bande, un `jeton` périmé rend `Annule` : une lecture dépassée s'arrête là (R347).
fn par_bandes(
    tampon: &mut [u8],
    ligne: u32,
    jeton: Option<&Jeton>,
    mut copier: impl FnMut(i32, i32, &mut [u8]) -> Result<(), Echec>,
) -> Result<(), Echec> {
    if ligne == 0 {
        return Ok(());
    }
    for (rang, bande) in tampon
        .chunks_mut(ligne as usize * BANDE as usize)
        .enumerate()
    {
        if jeton.is_some_and(Jeton::perime) {
            return Err(Echec::Annule);
        }
        copier(
            entier(rang as u32 * BANDE)?,
            entier(bande.len() as u32 / ligne)?,
            bande,
        )?;
    }
    Ok(())
}

/// Un côté ou une position en pixels, comme WIC les veut (`i32`).
fn entier(n: u32) -> Result<i32, Echec> {
    i32::try_from(n).map_err(|_| Echec::TropGros)
}

#[cfg(test)]
mod tests;
