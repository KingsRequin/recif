//! Les polices de l'aperçu (R282) : leur échantillon, dessiné sur l'ouvrier par `recif_apercu` à
//! la largeur du média, et leurs noms pour infos.

use std::path::Path;

use recif_apercu::Echec;
use recif_apercu::police::dessiner_police;
use recif_core::apercu::{Info, Jeton};
use recif_core::format::nombre;

use super::demandes::Lu;
use super::image::tampon;

/// Dessine l'échantillon de la police `chemin`, large de `largeur` pixels physiques à l'échelle
/// `echelle`.
pub fn lire(
    chemin: &Path,
    largeur: u32,
    echelle: f32,
    jeton: &Jeton,
) -> (Result<Lu, Echec>, Vec<Info>) {
    match dessiner_police(chemin, largeur, echelle, jeton) {
        Ok(lue) => {
            let infos = [
                ("Famille", lue.famille),
                ("Style", lue.style),
                ("Version", lue.version.unwrap_or_default()),
                ("Glyphes", nombre(lue.glyphes.into())),
            ];
            let infos = infos.into_iter().filter(|(_, valeur)| !valeur.is_empty());
            let lu = Lu::Police {
                masque: tampon(&lue.masque),
                echelle,
            };
            let infos = infos.map(|(libelle, valeur)| Info::new(libelle, valeur));
            (Ok(lu), infos.collect())
        }
        Err(echec) => (Err(echec), Vec::new()),
    }
}
