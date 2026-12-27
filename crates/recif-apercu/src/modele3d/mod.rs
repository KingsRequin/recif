//! Les modèles 3D (R287) : STL, OBJ, GLB, glTF d'un seul tenant et 3MF, lus en un [`Maillage`] que
//! [`dessiner`] dessine sur le processeur, sous l'angle voulu, sans plus toucher au fichier.
//!
//! Rien de ce qu'un fichier annonce n'est cru : ni nombre, ni longueur, ni décalage, ni indice ne
//! sert avant d'être comparé à ce qui est vraiment là. Aucun autre fichier n'est jamais ouvert.

mod glb;
mod lignes;
mod maillage;
mod matrice;
mod obj;
mod rendu;
mod stl;
mod troismf;
mod xml;

use std::path::Path;

use recif_core::apercu::Jeton;

use crate::Echec;
use crate::source::Source;

pub use self::maillage::{Haut, Maillage, dimensions};
pub use self::rendu::{Finesse, Pose, Teintes, dessiner};

pub const TRIANGLES_MAX: usize = 2_000_000;
/// Trois par triangle : aucun modèle n'a besoin de plus.
const SOMMETS_MAX: usize = 3 * TRIANGLES_MAX;
/// Ce qu'un STL ou un OBJ en texte peut peser : [`TRIANGLES_MAX`] facettes de STL en font la moitié.
const TEXTE_MAX: u64 = 1 << 30;

/// Lit le modèle `chemin`, puis lâche le fichier. L'extension choisit le lecteur ; un fichier que ce
/// lecteur ne reconnaît pas (un `.obj` de compilateur, un glTF en plusieurs fichiers) est
/// `SansLecteur`.
pub fn lire_modele(chemin: &Path, jeton: &Jeton) -> Result<Maillage, Echec> {
    let extension = chemin.extension().unwrap_or_default().to_string_lossy();
    let source = Source::ouvrir(chemin, jeton).map_err(|_| Echec::Illisible)?;
    if source.longueur() == 0 {
        return Err(Echec::Vide);
    }
    let lu = match extension.to_lowercase().as_str() {
        "stl" => stl::lire(source),
        "obj" => obj::lire(source),
        "glb" => glb::lire(source),
        "gltf" => glb::lire_un_gltf(source),
        "3mf" => troismf::lire(source, jeton),
        _ => Err(Echec::SansLecteur),
    };
    // Une lecture coupée par le jeton ressemble à un fichier abîmé.
    if jeton.perime() {
        return Err(Echec::Annule);
    }
    lu
}

#[cfg(test)]
mod tests;
