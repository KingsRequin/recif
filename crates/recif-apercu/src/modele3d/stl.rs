//! Les STL. Le binaire se reconnaît à sa taille, que son en-tête annonce, ou aux zéros de cet en-tête :
//! beaucoup de logiciels y écrivent aussi « solid », le premier mot d'un STL en texte.

use std::io::Read;

use super::lignes::{Lignes, est_binaire, mots, point};
use super::maillage::{Chantier, Haut, Maillage};
use super::{TRIANGLES_MAX, lignes};
use crate::Echec;
use crate::source::Source;

/// L'en-tête d'un STL binaire, puis chaque triangle : sa normale, ses sommets, deux octets.
const ENTETE: usize = 84;
const FICHE: usize = 50;

pub(super) fn lire(mut source: Source) -> Result<Maillage, Echec> {
    let longueur = source.longueur();
    let debut = lignes::debut(&mut source, ENTETE)?;
    if let Some(nombre) = debut.last_chunk().filter(|_| debut.len() == ENTETE) {
        let nombre = u32::from_le_bytes(*nombre);
        let voulue = ENTETE as u64 + FICHE as u64 * u64::from(nombre);
        // Des octets peuvent suivre ; un nombre de triangles permis finit toujours par un zéro.
        if voulue == longueur || est_binaire(&debut) {
            if nombre as usize > TRIANGLES_MAX {
                return Err(Echec::TropGros);
            }
            if voulue > longueur {
                return Err(Echec::Illisible);
            }
            return binaire(source, nombre as usize);
        }
    }
    if est_binaire(&debut) || !est_un_texte(&debut) {
        return Err(Echec::Illisible);
    }
    en_texte(source)
}

/// Vrai si `debut` commence par « solid », avec ou sans marque UTF-8, en capitales ou non.
fn est_un_texte(debut: &[u8]) -> bool {
    let debut = debut.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(debut);
    let mot = debut.trim_ascii_start().first_chunk::<5>();
    mot.is_some_and(|mot| mot.eq_ignore_ascii_case(b"solid"))
}

/// `source`, à son premier triangle ; sa longueur dit qu'elle en a `nombre`.
fn binaire(mut source: Source, nombre: usize) -> Result<Maillage, Echec> {
    let mut chantier = Chantier::de(nombre);
    let mut fiche = [0; FICHE];
    for _ in 0..nombre {
        source
            .read_exact(&mut fiche)
            .map_err(|_| Echec::Illisible)?;
        let mut triangle = [0; 3];
        for (indice, sommet) in triangle.iter_mut().zip(fiche[12..48].as_chunks::<12>().0) {
            let cote = |axe: usize| {
                let octets = [0, 1, 2, 3].map(|i| sommet[4 * axe + i]);
                f64::from(f32::from_le_bytes(octets))
            };
            *indice = chantier.sommet_unique([cote(0), cote(1), cote(2)])?;
        }
        chantier.triangle(triangle)?;
    }
    drop(source);
    chantier.finir("STL binaire", Haut::Z, None)
}

fn en_texte(source: Source) -> Result<Maillage, Echec> {
    let mut lignes = Lignes::de(source, false)?;
    let mut chantier = Chantier::default();
    // Les sommets de la facette en cours.
    let mut facette = Vec::new();
    while let Some(ligne) = lignes.suivante()? {
        let mut mots = mots(ligne);
        let Some(premier) = mots.next() else {
            continue;
        };
        if premier.eq_ignore_ascii_case(b"vertex") {
            facette.push(chantier.sommet_unique(point(mots))?);
        } else if premier.eq_ignore_ascii_case(b"endloop") {
            chantier.polygone(&facette)?;
            facette.clear();
        }
    }
    drop(lignes);
    chantier.finir("STL texte", Haut::Z, None)
}
