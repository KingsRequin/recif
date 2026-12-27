//! La mise à l'échelle d'une image par WIC, en bicubique de qualité : Slint le ferait au plus
//! proche.

use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPRGBA, IWICImagingFactory,
    WICBitmapInterpolationModeHighQualityCubic,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};

use super::ImageRgba;

/// `image` mise à `largeur` × `hauteur` pixels. Appelé sur un fil entré dans COM.
pub(super) fn mettre_a(
    image: &ImageRgba,
    (largeur, hauteur): (u32, u32),
) -> windows::core::Result<ImageRgba> {
    let mut pixels = vec![0; largeur as usize * hauteur as usize * 4];
    // SAFETY: CLSID et contexte constants, interfaces comptées par COM ; `image.pixels` a
    // `hauteur` lignes de `largeur × 4` octets, que WIC copie, et `pixels` celles du résultat ;
    // sans rectangle, toute l'image est copiée.
    unsafe {
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let source = wic.CreateBitmapFromMemory(
            image.largeur,
            image.hauteur,
            &GUID_WICPixelFormat32bppPRGBA,
            image.largeur * 4,
            &image.pixels,
        )?;
        let echelle = wic.CreateBitmapScaler()?;
        echelle.Initialize(
            &source,
            largeur,
            hauteur,
            WICBitmapInterpolationModeHighQualityCubic,
        )?;
        echelle.CopyPixels(std::ptr::null(), largeur * 4, &mut pixels)?;
    }
    // Le bicubique dépasse un peu au bord d'un contraste : une composante ne passe pas l'alpha.
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let alpha = pixel[3];
        for composante in &mut pixel[..3] {
            *composante = (*composante).min(alpha);
        }
    }
    Ok(ImageRgba {
        largeur,
        hauteur,
        pixels,
    })
}
