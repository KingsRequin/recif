//! Les nombres d'un glTF, lus un à un où ses accesseurs les disent, une fois vérifié que tous y sont.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::io::{Read, Seek, SeekFrom};

use super::fiche::{Accesseur, Fiche, Forme};
use crate::Echec;
use crate::source::Source;

/// Les `componentType` d'OpenGL.
const I8: u32 = 5120;
const U8: u32 = 5121;
const I16: u32 = 5122;
const U16: u32 = 5123;
const U32: u32 = 5125;
const F32: u32 = 5126;

/// Un nombre par axe, au plus.
const ELEMENT_MAX: usize = 12;
/// Le plus grand écart entre deux éléments que permet le glTF.
const PAS_MAX: u64 = 252;

/// Où sont les octets d'un glTF.
pub struct Donnees {
    /// Le morceau « BIN » d'un `.glb`, qui est son premier tampon : le fichier, son début, sa longueur.
    binaire: Option<(Source, u64, u64)>,
    /// Les tampons écrits dans le JSON, une fois décodés.
    ecrits: HashMap<usize, Vec<u8>>,
}

impl Donnees {
    pub fn du_fichier(binaire: Option<(Source, u64, u64)>) -> Self {
        Self {
            binaire,
            ecrits: HashMap::new(),
        }
    }

    /// Donne chaque point de `accesseur` à `suivre`.
    pub fn points(
        &mut self,
        fiche: &Fiche,
        accesseur: &Accesseur,
        mut suivre: impl FnMut([f64; 3]) -> Result<(), Echec>,
    ) -> Result<(), Echec> {
        if accesseur.forme != Forme::Point {
            return Err(Echec::Illisible);
        }
        let genre = accesseur.component_type;
        let (taille, plafond) = match genre {
            I8 => (1, 127.0),
            U8 => (1, 255.0),
            I16 => (2, 32_767.0),
            U16 => (2, 65_535.0),
            F32 => (4, 1.0),
            _ => return Err(Echec::Illisible),
        };
        let echelle = if accesseur.normalized { plafond } else { 1.0 };
        self.elements(fiche, accesseur, 3 * taille, |octets| {
            let cote = |axe: usize| {
                let o = &octets[axe * taille..];
                let nombre = match genre {
                    I8 => f64::from(o[0] as i8),
                    U8 => f64::from(o[0]),
                    I16 => f64::from(i16::from_le_bytes([o[0], o[1]])),
                    U16 => f64::from(u16::from_le_bytes([o[0], o[1]])),
                    _ => f64::from(f32::from_le_bytes([o[0], o[1], o[2], o[3]])),
                };
                nombre / echelle
            };
            suivre([cote(0), cote(1), cote(2)])
        })
    }

    /// Donne chaque indice de `accesseur` à `suivre`.
    pub fn indices(
        &mut self,
        fiche: &Fiche,
        accesseur: &Accesseur,
        mut suivre: impl FnMut(u32) -> Result<(), Echec>,
    ) -> Result<(), Echec> {
        let taille = match (accesseur.forme, accesseur.component_type) {
            (Forme::Nombre, U8) => 1,
            (Forme::Nombre, U16) => 2,
            (Forme::Nombre, U32) => 4,
            _ => return Err(Echec::Illisible),
        };
        self.elements(fiche, accesseur, taille, |octets| {
            let mut entier = [0; 4];
            entier[..taille].copy_from_slice(octets);
            suivre(u32::from_le_bytes(entier))
        })
    }

    /// Donne chaque élément de `accesseur`, de `taille` octets, à `suivre`.
    fn elements(
        &mut self,
        fiche: &Fiche,
        accesseur: &Accesseur,
        taille: usize,
        mut suivre: impl FnMut(&[u8]) -> Result<(), Echec>,
    ) -> Result<(), Echec> {
        let tranche = accesseur.buffer_view.ok_or(Echec::Illisible)?;
        let tranche = fiche.buffer_views.get(tranche).ok_or(Echec::Illisible)?;
        if tranche.extensions.meshopt.is_some() {
            return Err(Echec::Compresse);
        }
        let pas = tranche.byte_stride.unwrap_or(taille as u64);
        if pas < taille as u64 || pas > PAS_MAX {
            return Err(Echec::Illisible);
        }
        let Some(ecarts) = accesseur.count.checked_sub(1) else {
            return Ok(());
        };
        let fin = ecarts
            .checked_mul(pas)
            .and_then(|o| o.checked_add(taille as u64))
            .and_then(|o| o.checked_add(accesseur.byte_offset))
            .filter(|&fin| fin <= tranche.byte_length)
            .ok_or(Echec::Illisible)?;
        let debut = tranche.byte_offset;
        let fin = debut.checked_add(fin).ok_or(Echec::Illisible)?;
        let mut flux = self.ouvrir(fiche, tranche.buffer, debut + accesseur.byte_offset, fin)?;
        // Un élément, et ce qui le sépare du suivant.
        let mut octets = [0; PAS_MAX as usize];
        const { assert!(ELEMENT_MAX <= PAS_MAX as usize) };
        let mut lire = |octets: &mut [u8]| flux.read_exact(octets).map_err(|_| Echec::Illisible);
        for rang in 0..accesseur.count {
            lire(&mut octets[..taille])?;
            suivre(&octets[..taille])?;
            if rang < ecarts {
                lire(&mut octets[taille..pas as usize])?;
            }
        }
        Ok(())
    }

    /// Le tampon `rang`, à partir de `debut` ; il va au moins jusqu'à `fin`.
    fn ouvrir(
        &mut self,
        fiche: &Fiche,
        rang: usize,
        debut: u64,
        fin: u64,
    ) -> Result<Box<dyn Read + '_>, Echec> {
        let tampon = fiche.buffers.get(rang).ok_or(Echec::Illisible)?;
        let Some(uri) = &tampon.uri else {
            let binaire = self.binaire.as_mut().filter(|_| rang == 0);
            let (source, depart, longueur) = binaire.ok_or(Echec::Illisible)?;
            if fin > *longueur {
                return Err(Echec::Illisible);
            }
            let ici = SeekFrom::Start(*depart + debut);
            source.seek(ici).map_err(|_| Echec::Illisible)?;
            return Ok(Box::new(source));
        };
        let octets = match self.ecrits.entry(rang) {
            Entry::Occupied(decode) => decode.into_mut(),
            Entry::Vacant(place) => {
                // Un autre fichier, ou une adresse : rien ne s'ouvre.
                let ecrit = uri.0.strip_prefix("data:").ok_or(Echec::SansLecteur)?;
                let (_, base64) = ecrit.split_once(";base64,").ok_or(Echec::Illisible)?;
                place.insert(de_base64(base64)?)
            }
        };
        let octets = octets.get(debut as usize..fin as usize);
        Ok(Box::new(octets.ok_or(Echec::Illisible)?))
    }
}

/// Les octets de `texte`, écrits six bits par lettre.
fn de_base64(texte: &str) -> Result<Vec<u8>, Echec> {
    let mut octets = Vec::with_capacity(texte.len() / 4 * 3);
    let (mut bits, mut nombre) = (0_u32, 0);
    for lettre in texte.trim_end_matches('=').bytes() {
        let valeur = match lettre {
            b'A'..=b'Z' => lettre - b'A',
            b'a'..=b'z' => lettre - b'a' + 26,
            b'0'..=b'9' => lettre - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return Err(Echec::Illisible),
        };
        bits = bits << 6 | u32::from(valeur);
        nombre += 6;
        if nombre >= 8 {
            nombre -= 8;
            octets.push((bits >> nombre) as u8);
        }
    }
    Ok(octets)
}
