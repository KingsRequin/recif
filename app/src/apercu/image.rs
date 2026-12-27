//! Les images de l'aperçu côté appli (R266) : lues sur l'ouvrier par `recif_apercu`, leurs
//! pixels mis là dans le tampon que Slint montre sans copie, avec les infos de la photo ; à la
//! place d'une image trop lourde, sa vignette de Windows, par `recif_sys` (R342).

use std::path::Path;

use recif_apercu::image::ImageLue;
use recif_apercu::proprietes::{self, Fiche};
use recif_apercu::{Echec, image};
use recif_core::apercu::cadrage::Region;
use recif_core::apercu::{Genre, Info, Jeton};
use recif_core::image::ImageRgba;
use recif_sys::images;
use slint::{Rgba8Pixel, SharedPixelBuffer};

use super::demandes::Lu;

/// Vrai si le contenu de `genre` se lit à la taille du média : il attend de la connaître, et
/// se relit quand elle change.
pub fn depend_du_cadre(genre: Genre) -> bool {
    matches!(
        genre,
        Genre::Image | Genre::Animation | Genre::Vectoriel | Genre::Police
    )
}

/// Lit l'image `chemin` pour un média de `cadre` pixels physiques à l'échelle `echelle`, puis
/// les infos de sa `fiche`, avec la taille et la date que la lecture a trouvées ; celles-ci
/// aussi quand l'image ne se lit pas (la fiche les montre). Le décodage s'arrête entre deux
/// bandes quand le jeton est périmé. Une image trop lourde pour être décodée ici montre sa
/// vignette de Windows (R342) ; `memoire` est la borne de ce qui se décode d'un bloc.
pub fn lire(
    chemin: &Path,
    cadre: (u32, u32),
    echelle: f32,
    fiche: Fiche,
    memoire: u64,
    jeton: &Jeton,
) -> (Result<Lu, Echec>, Vec<Info>) {
    let lue = image::decoder_sous(chemin, cadre, echelle, memoire, jeton);
    lire_avec(chemin, cadre, lue, fiche, jeton, images::vignette_dans)
}

/// [`lire`], l'image étant `lue`, avec `vignette`, qui fait la vignette de Windows d'un chemin pour un cadre (celle
/// du shell, ou celle d'un essai).
pub(super) fn lire_avec(
    chemin: &Path,
    cadre: (u32, u32),
    lue: Result<ImageLue, Echec>,
    fiche: Fiche,
    jeton: &Jeton,
    vignette: impl FnOnce(&Path, (u32, u32)) -> Option<ImageRgba>,
) -> (Result<Lu, Echec>, Vec<Info>) {
    if jeton.perime() {
        return (Err(Echec::Annule), Vec::new());
    }
    let infos = proprietes::infos_d_une_image(chemin, lue.as_ref().ok(), fiche);
    let lu = match lue {
        Ok(lue) => Ok(Lu::Image {
            voulue: (lue.image.largeur, lue.image.hauteur),
            decodee: (lue.image.largeur, lue.image.hauteur),
            image: tampon(&lue.image),
            taille_reelle: lue.taille_reelle,
        }),
        // Son décodage prendrait trop de mémoire : Windows en fait la vignette, de son cache ou
        // hors de l'ouvrier ; sans elle, la fiche dit pourquoi.
        Err(Echec::TropGros) => {
            let vignette = vignette(chemin, cadre);
            if jeton.perime() {
                return (Err(Echec::Annule), Vec::new());
            }
            vignette
                .map(|v| Lu::Vignette {
                    image: tampon(&v),
                    cadre,
                })
                .ok_or(Echec::TropGros)
        }
        Err(echec) => Err(echec),
    };
    (lu, infos)
}

/// Lit `region` de l'image `chemin` à `sortie` pixels physiques ; sans infos (celles du
/// contenu restent).
pub fn lire_region(
    chemin: &Path,
    region: Region,
    sortie: (u32, u32),
    jeton: &Jeton,
) -> (Result<Lu, Echec>, Vec<Info>) {
    let lu = image::decoder_region(chemin, region, sortie, jeton).map(|image| Lu::Region {
        image: tampon(&image),
        region,
    });
    if jeton.perime() {
        return (Err(Echec::Annule), Vec::new());
    }
    (lu, Vec::new())
}

pub(super) fn tampon(image: &ImageRgba) -> SharedPixelBuffer<Rgba8Pixel> {
    SharedPixelBuffer::clone_from_slice(&image.pixels, image.largeur, image.hauteur)
}
