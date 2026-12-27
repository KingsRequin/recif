//! Les OBJ : leurs sommets et leurs faces. Les matériaux ne servent pas, leur fichier ne s'ouvre pas.

use super::Maillage;
use super::lignes::{Lignes, debut, est_binaire, mots, point};
use super::maillage::{Chantier, Haut};
use crate::Echec;
use crate::source::Source;

pub(super) fn lire(mut source: Source) -> Result<Maillage, Echec> {
    // Un compilateur écrit aussi des `.obj`, qui n'ont rien d'un modèle.
    if est_binaire(&debut(&mut source, 512)?) {
        return Err(Echec::SansLecteur);
    }
    let mut lignes = Lignes::de(source, true)?;
    let mut chantier = Chantier::default();
    let mut face = Vec::new();
    while let Some(ligne) = lignes.suivante()? {
        // Le reste est un commentaire.
        let ligne = ligne.split(|&o| o == b'#').next().unwrap_or_default();
        let mut mots = mots(ligne);
        match mots.next() {
            Some(b"v") => chantier.sommet(point(mots))?,
            Some(b"f") => {
                face.clear();
                let sommets = chantier.sommets();
                // Une face dont un indice est faux ne se dessine pas du tout.
                if mots.all(|mot| indice(mot, sommets).map(|i| face.push(i)).is_some()) {
                    chantier.polygone(&face)?;
                }
            }
            _ => {}
        }
    }
    drop(lignes);
    chantier.finir("OBJ", Haut::Y, None)
}

/// Le sommet que désigne `mot` (« 7 », « 7/1/3 », « -1 » : le dernier lu), depuis 0. Un indice plus
/// loin que les sommets lus est peut-être bon : ils peuvent suivre leurs faces.
fn indice(mot: &[u8], sommets: u32) -> Option<u32> {
    let premier = mot.split(|&o| o == b'/').next()?;
    let ecrit: i64 = std::str::from_utf8(premier).ok()?.parse().ok()?;
    let depuis_zero = match ecrit {
        0 => return None,
        1.. => ecrit - 1,
        _ => i64::from(sommets).checked_add(ecrit)?,
    };
    u32::try_from(depuis_zero).ok()
}
