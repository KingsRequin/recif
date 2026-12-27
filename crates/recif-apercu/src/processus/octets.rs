//! Lire et écrire sur les tubes d'un processus de l'aperçu : des nombres petit-boutistes. Aucune
//! place ne se réserve sur une longueur reçue ; tout écart est une erreur, jamais une panique.

use std::ffi::OsString;
use std::io::{self, Read};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

/// Un chemin, en unités UTF-16 : la borne de Windows.
const CHEMIN_AU_PLUS: u32 = 32_768;

pub(crate) fn ajouter_chemin(sortie: &mut Vec<u8>, chemin: &Path) {
    let unites: Vec<u16> = chemin.as_os_str().encode_wide().collect();
    sortie.extend((unites.len() as u32).to_le_bytes());
    sortie.extend(unites.iter().flat_map(|u| u.to_le_bytes()));
}

pub(crate) fn chemin(flux: &mut dyn Read) -> io::Result<PathBuf> {
    let unites = suite(flux, CHEMIN_AU_PLUS, u16::from_le_bytes)?;
    Ok(PathBuf::from(OsString::from_wide(&unites)))
}

pub(crate) fn ajouter_texte(sortie: &mut Vec<u8>, texte: &str) {
    sortie.extend((texte.len() as u32).to_le_bytes());
    sortie.extend(texte.as_bytes());
}

/// Un texte de `au_plus` octets au plus.
pub(crate) fn texte(flux: &mut dyn Read, au_plus: u32) -> io::Result<String> {
    let octets = suite(flux, au_plus, |[o]: [u8; 1]| o)?;
    String::from_utf8(octets).map_err(|_| malformee())
}

/// Une longueur, `au_plus` au plus, puis autant d'éléments de `N` octets ; la place grandit avec ce
/// qui arrive.
pub(crate) fn suite<T, const N: usize>(
    flux: &mut dyn Read,
    au_plus: u32,
    element: impl Fn([u8; N]) -> T,
) -> io::Result<Vec<T>> {
    let long = entier(flux)?;
    if long > au_plus {
        return Err(malformee());
    }
    (0..long).map(|_| octets(flux).map(&element)).collect()
}

pub(crate) fn entier(flux: &mut dyn Read) -> io::Result<u32> {
    octets(flux).map(u32::from_le_bytes)
}

pub(crate) fn octets<const N: usize>(flux: &mut dyn Read) -> io::Result<[u8; N]> {
    let mut lus = [0; N];
    flux.read_exact(&mut lus)?;
    Ok(lus)
}

pub(crate) fn malformee() -> io::Error {
    io::ErrorKind::InvalidData.into()
}
