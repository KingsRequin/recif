//! Donne à un programme les ressources de version que `app/recif.rc` donne à Récif.

use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn BeginUpdateResourceW(fichier: *const u16, tout_effacer: i32) -> *mut c_void;
    fn UpdateResourceW(
        poignee: *mut c_void,
        genre: usize,
        nom: usize,
        langue: u16,
        octets: *const c_void,
        taille: u32,
    ) -> i32;
    fn EndUpdateResourceW(poignee: *mut c_void, abandonner: i32) -> i32;
}

const RT_VERSION: usize = 16;

fn mots(texte: &str) -> Vec<u8> {
    let avec_zero = texte.encode_utf16().chain([0]);
    avec_zero.flat_map(u16::to_le_bytes).collect()
}

fn aligner(octets: &mut Vec<u8>) {
    octets.resize(octets.len().next_multiple_of(4), 0);
}

/// Un bloc de VS_VERSIONINFO. `unites` : la taille de la valeur, en caractères pour un texte.
fn bloc(cle: &str, texte: bool, valeur: &[u8], unites: usize, enfants: &[Vec<u8>]) -> Vec<u8> {
    let mut octets = vec![0, 0];
    octets.extend((unites as u16).to_le_bytes());
    octets.extend(u16::from(texte).to_le_bytes());
    octets.extend(mots(cle));
    aligner(&mut octets);
    octets.extend(valeur);
    for enfant in enfants {
        aligner(&mut octets);
        octets.extend(enfant);
    }
    let taille = octets.len() as u16;
    octets[..2].copy_from_slice(&taille.to_le_bytes());
    octets
}

/// Cette version, et cette marque de fabrication.
pub fn habiller(exe: &Path, [majeure, mineure, correctif]: [u16; 3], fabrication: &str) {
    let haut = u32::from(majeure) << 16 | u32::from(mineure);
    let bas = u32::from(correctif) << 16;
    let fixe = [
        0xFEEF_04BD,
        0x0001_0000,
        haut,
        bas,
        haut,
        bas,
        0x3F,
        0,
        0x4_0004,
        1,
        0,
        0,
        0,
    ];
    let fixe: Vec<u8> = fixe.into_iter().flat_map(u32::to_le_bytes).collect();
    let lisible = format!("{majeure}.{mineure}.{correctif}");
    let textes = [
        ("PrivateBuild", fabrication),
        ("FileVersion", &lisible),
        ("ProductVersion", &lisible),
    ];
    let textes = textes.map(|(cle, dit)| bloc(cle, true, &mots(dit), dit.len() + 1, &[]));
    let table = bloc("040c04b0", true, &[], 0, &textes);
    let langue = [0x0c, 0x04, 0xb0, 0x04];
    let enfants = [
        bloc("StringFileInfo", true, &[], 0, &[table]),
        bloc(
            "VarFileInfo",
            true,
            &[],
            0,
            &[bloc("Translation", false, &langue, 4, &[])],
        ),
    ];
    let tout = bloc("VS_VERSION_INFO", false, &fixe, fixe.len(), &enfants);
    let nom: Vec<u16> = exe.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: nom fini par un zéro, octets vivants pendant l'appel, poignée rendue par le premier et fermée par le dernier.
    unsafe {
        let poignee = BeginUpdateResourceW(nom.as_ptr(), 0);
        assert!(!poignee.is_null(), "{:?}", std::io::Error::last_os_error());
        let taille = tout.len() as u32;
        let octets = tout.as_ptr().cast();
        assert_ne!(
            UpdateResourceW(poignee, RT_VERSION, 1, 0x040c, octets, taille),
            0
        );
        assert_ne!(EndUpdateResourceW(poignee, 0), 0);
    }
}
