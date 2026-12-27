//! Les images que Windows calcule pour la liste et pour l'aperçu, mises sur l'ouvrier dans le tampon que
//! Slint montre sans copie : le fil de l'interface n'a plus qu'à les prendre.

use std::fmt;
use std::sync::Arc;

use recif_core::image::ImageRgba;
use recif_sys::images::ReponseImage;
use slint::{Rgb8Pixel, Rgba8Pixel, SharedPixelBuffer};

#[cfg(test)]
use crate::incidents::boucle_d_essai;
use crate::ouvriers::Retour;

/// Les pixels d'une image, comparés par leur tampon (le même, partagé, ou un autre) : une vue ne se
/// repose pas quand rien n'a changé, sans comparer les pixels un à un.
#[derive(Clone)]
pub enum Pixels {
    /// Sans transparence, une image de Windows se garde sans son canal : elle pèse un quart de moins, et
    /// le moteur logiciel la copie au lieu de la mélanger.
    Opaques(SharedPixelBuffer<Rgb8Pixel>),
    Melanges(SharedPixelBuffer<Rgba8Pixel>),
}

impl Pixels {
    pub fn de(image: &ImageRgba) -> Self {
        let (largeur, hauteur) = (image.largeur, image.hauteur);
        let pixels = image.pixels.as_chunks::<4>().0;
        if pixels.iter().any(|pixel| pixel[3] != u8::MAX) {
            let tampon = SharedPixelBuffer::clone_from_slice(&image.pixels, largeur, hauteur);
            return Self::Melanges(tampon);
        }
        let mut tampon = SharedPixelBuffer::<Rgb8Pixel>::new(largeur, hauteur);
        for (copie, &[r, g, b, _]) in tampon.make_mut_slice().iter_mut().zip(pixels) {
            *copie = Rgb8Pixel { r, g, b };
        }
        Self::Opaques(tampon)
    }

    fn octets(&self) -> &[u8] {
        match self {
            Self::Opaques(tampon) => tampon.as_bytes(),
            Self::Melanges(tampon) => tampon.as_bytes(),
        }
    }

    /// Ce qu'ils pèsent en mémoire, en octets.
    pub fn poids(&self) -> usize {
        self.octets().len()
    }

    /// Largeur et hauteur.
    pub fn taille(&self) -> (u32, u32) {
        match self {
            Self::Opaques(tampon) => (tampon.width(), tampon.height()),
            Self::Melanges(tampon) => (tampon.width(), tampon.height()),
        }
    }

    /// L'image de Slint, sur le même tampon.
    pub fn image(&self) -> slint::Image {
        match self {
            Self::Opaques(tampon) => slint::Image::from_rgb8(tampon.clone()),
            Self::Melanges(tampon) => slint::Image::from_rgba8_premultiplied(tampon.clone()),
        }
    }
}

/// En RGBA prémultiplié, comme les lecteurs de l'aperçu les rendent.
impl From<SharedPixelBuffer<Rgba8Pixel>> for Pixels {
    fn from(tampon: SharedPixelBuffer<Rgba8Pixel>) -> Self {
        Self::Melanges(tampon)
    }
}

impl PartialEq for Pixels {
    fn eq(&self, autre: &Self) -> bool {
        self.octets().as_ptr() == autre.octets().as_ptr() && self.taille() == autre.taille()
    }
}

impl fmt::Debug for Pixels {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (largeur, hauteur) = self.taille();
        write!(f, "Pixels({largeur} × {hauteur})")
    }
}

/// Une image calculée par Windows, prête à se montrer.
#[derive(Debug)]
pub struct ImagePrete {
    pub cle: u64,
    /// `None` quand Windows n'en a pas.
    pub pixels: Option<Pixels>,
}

/// Le rappel d'un service d'images : sur son ouvrier, il prépare l'image, puis la remet à `poste`.
pub fn preparer(poste: Retour<ImagePrete>) -> Arc<dyn Fn(ReponseImage) + Send + Sync> {
    // Les fils du service naissent dans `recif-sys`, qui ne connaît pas la boucle d'un essai.
    #[cfg(test)]
    let boucle = boucle_d_essai::du_fil();
    Arc::new(move |reponse| {
        #[cfg(test)]
        boucle_d_essai::adopter(boucle.clone());
        poste(ImagePrete {
            cle: reponse.cle,
            pixels: reponse.image.as_ref().map(Pixels::de),
        });
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use recif_sys::images::{DemandeImage, GenreImage, ServiceImages};

    use super::*;

    fn deux_pixels(alpha: u8) -> ImageRgba {
        ImageRgba {
            largeur: 2,
            hauteur: 1,
            pixels: vec![10, 20, 30, 255, 1, 2, 3, alpha],
        }
    }

    #[test]
    fn une_image_opaque_se_garde_sans_son_canal() {
        let opaque = Pixels::de(&deux_pixels(255));
        assert_eq!((opaque.poids(), opaque.taille()), (6, (2, 1)));
        let rgb = opaque.image().to_rgb8().expect("sans canal alpha");
        assert_eq!(rgb.as_bytes(), [10, 20, 30, 1, 2, 3]);
        let melange = Pixels::de(&deux_pixels(4));
        assert_eq!((melange.poids(), melange.taille()), (8, (2, 1)));
        let image = melange.image();
        assert!(image.to_rgb8().is_none());
        let rgba = image.to_rgba8_premultiplied().unwrap();
        assert_eq!(rgba.as_bytes(), [10, 20, 30, 255, 1, 2, 3, 4]);
    }

    /// La réponse que reçoit l'interface porte déjà son tampon, et c'est l'ouvrier des images qui l'a
    /// remise.
    #[test]
    fn l_ouvrier_prepare_l_image() {
        let (envoi, recues) = mpsc::channel();
        let poste: Retour<ImagePrete> = Arc::new(move |reponse| {
            let fil = thread::current().name().map(str::to_owned);
            envoi.send((reponse, fil)).unwrap();
        });
        let calcul = Arc::new(|_: &DemandeImage| Some(deux_pixels(255)));
        let service = ServiceImages::avec_calcul(1, calcul, preparer(poste));
        service.demander(DemandeImage {
            generation: 1,
            cle: 7,
            chemin: PathBuf::from("a.png"),
            genre: GenreImage::Vignette,
            taille_px: 2,
        });
        let (prete, fil) = recues.recv_timeout(Duration::from_secs(20)).unwrap();
        assert_eq!(prete.cle, 7);
        assert!(matches!(prete.pixels, Some(Pixels::Opaques(_))));
        assert_eq!(fil.as_deref(), Some("recif-images"));
    }
}
