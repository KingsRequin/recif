//! Une valeur du registre à l'octet près, par les appels du noyau : ceux d'`advapi32` retouchent un texte mal formé
//! (zéro final, octet impair), à la lecture comme à l'écriture, et il ne reviendrait pas tel quel.

use std::io;

use windows::Win32::Foundation::{
    ERROR_MORE_DATA, NTSTATUS, RtlNtStatusToDosError, UNICODE_STRING, WIN32_ERROR,
};
use windows::Win32::System::Registry::HKEY;
use windows::core::PWSTR;

use super::{faite, presente};
use crate::cles::Brut;

/// `KeyValuePartialInformation` : le rang, le genre et la taille, en trois nombres, puis les octets.
const PARTIELLE: i32 = 2;
const ENTETE: usize = 3;

/// La valeur `nom` de cette clé ouverte ; `None` si elle n'existe pas.
pub(super) fn lire(cle: HKEY, nom: &str) -> io::Result<Option<Brut>> {
    windows::core::link!("ntdll.dll" "system" fn NtQueryValueKey(cle: HKEY, nom: *const UNICODE_STRING, classe: i32, rendue: *mut u32, taille: u32, voulue: *mut u32) -> NTSTATUS);
    let mut lettres: Vec<u16> = nom.encode_utf16().collect();
    let nom = texte_du_noyau(&mut lettres);
    let mut rendue = vec![0u32; 256];
    loop {
        let taille = size_of_val(&*rendue) as u32;
        let mut voulue = 0;
        // SAFETY: clé ouverte ; le nom, le tampon et sa taille vivent pendant l'appel.
        let rendu = erreur(unsafe {
            let tampon = rendue.as_mut_ptr();
            NtQueryValueKey(cle, &nom, PARTIELLE, tampon, taille, &mut voulue)
        });
        if rendu == ERROR_MORE_DATA {
            rendue.resize((voulue as usize).div_ceil(4), 0);
        } else if presente(rendu)? {
            let mut octets: Vec<u8> = rendue[ENTETE..]
                .iter()
                .flat_map(|nombre| nombre.to_ne_bytes())
                .collect();
            octets.truncate(rendue[2] as usize);
            let genre = rendue[1];
            return Ok(Some(Brut { genre, octets }));
        } else {
            return Ok(None);
        }
    }
}

pub(super) fn ecrire(cle: HKEY, nom: &str, brut: &Brut) -> io::Result<()> {
    windows::core::link!("ntdll.dll" "system" fn NtSetValueKey(cle: HKEY, nom: *const UNICODE_STRING, rang: u32, genre: u32, octets: *const u8, taille: u32) -> NTSTATUS);
    let mut lettres: Vec<u16> = nom.encode_utf16().collect();
    let nom = texte_du_noyau(&mut lettres);
    let taille = brut.octets.len() as u32;
    // SAFETY: clé ouverte ; le nom et les octets, avec leurs tailles, vivent pendant l'appel.
    faite(erreur(unsafe {
        NtSetValueKey(cle, &nom, 0, brut.genre, brut.octets.as_ptr(), taille)
    }))
}

/// Ne sert que tant que `lettres` vit.
fn texte_du_noyau(lettres: &mut [u16]) -> UNICODE_STRING {
    let taille = size_of_val(lettres) as u16;
    UNICODE_STRING {
        Length: taille,
        MaximumLength: taille,
        Buffer: PWSTR(lettres.as_mut_ptr()),
    }
}

fn erreur(rendu: NTSTATUS) -> WIN32_ERROR {
    // SAFETY: sans pointeur.
    WIN32_ERROR(unsafe { RtlNtStatusToDosError(rendu) })
}
