//! Les dessins vectoriels de l'aperçu (R268) : dessinés sur l'ouvrier par `recif_apercu` à la
//! taille du média, qu'ils remplissent (R349), puis montrés comme une image ; zoomés, la région
//! vue est redessinée par resvg, jamais par WIC (R300).

use std::path::Path;

use recif_apercu::Echec;
use recif_apercu::vectoriel::{dessiner_region, dessiner_svg};
use recif_core::apercu::cadrage::{CadreDeLecture, Region, taille_dessinee};
use recif_core::apercu::{Info, Jeton, dimensions};

use super::demandes::Lu;
use super::image::tampon;

/// Dessine le SVG `chemin` pour un média de `cadre` pixels physiques, avec sa taille nominale
/// pour seule info lue.
pub fn lire(chemin: &Path, cadre: CadreDeLecture, jeton: &Jeton) -> (Result<Lu, Echec>, Vec<Info>) {
    match dessiner_svg(chemin, cadre, jeton) {
        Ok(lu) => {
            let (largeur, hauteur) = lu.taille_reelle;
            let infos = vec![Info::new("Dimensions", dimensions(largeur, hauteur))];
            let lu = Lu::Image {
                voulue: taille_dessinee(lu.taille_reelle, cadre.voulu),
                decodee: (lu.image.largeur, lu.image.hauteur),
                image: tampon(&lu.image),
                taille_reelle: lu.taille_reelle,
            };
            (Ok(lu), infos)
        }
        Err(echec) => (Err(echec), Vec::new()),
    }
}

/// Redessine `region` du SVG `chemin` (en unités du dessin) sur `sortie` pixels physiques ; sans
/// infos (celles du contenu restent).
pub fn lire_region(
    chemin: &Path,
    region: Region,
    sortie: (u32, u32),
    jeton: &Jeton,
) -> (Result<Lu, Echec>, Vec<Info>) {
    let lu = dessiner_region(chemin, region, sortie, jeton).map(|image| Lu::Region {
        image: tampon(&image),
        region,
    });
    (lu, Vec::new())
}
