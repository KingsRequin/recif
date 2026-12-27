//! Les noms de type que Windows donne aux extensions (« Fichier GODOT »…), pour celles que la
//! table des familles de `recif-core` ne connaît pas.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::OsStringExt;
use std::sync::{Mutex, OnceLock, PoisonError};

use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
use windows::Win32::System::Registry::{HKEY_CLASSES_ROOT, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::UI::Shell::{
    ASSOCF_NONE, ASSOCSTR_PROGID, AssocQueryStringW, SHFILEINFOW, SHGFI_TYPENAME,
    SHGFI_USEFILEATTRIBUTES, SHGetFileInfoW,
};
use windows::core::{PCWSTR, PWSTR};

use crate::com::ComSta;
use crate::liste::vers_wide;

/// Les noms déjà lus, par extension en minuscules.
static CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();

/// Le nom du type que Windows donne à `extension` (sans le point, casse indifférente), ou
/// `None` s'il n'en donne pas. Un nom lu est gardé en cache ; un échec ne l'est pas, et sera
/// retenté au prochain appel. Utilisable depuis n'importe quel fil, mais la première lecture
/// d'une extension touche le registre : à faire sur un ouvrier.
pub fn nom_de_type_windows(extension: &str) -> Option<String> {
    let cle = extension.to_lowercase();
    let cache = CACHE.get_or_init(Mutex::default);
    // Le verrou n'est pas tenu pendant la lecture : deux fils peuvent lire la même extension
    // en même temps, pour le même résultat.
    if let Some(nom) = cache
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&cle)
    {
        return Some(nom.clone());
    }
    let nom = lire_nom_de_type(&cle)?;
    cache
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(cle, nom.clone());
    Some(nom)
}

/// `SHGetFileInfoW` sur un fichier fictif `x.<extension>`, sans toucher au disque. Quand la
/// classe de l'extension manque au registre (`.gitattributes` → `txtfile`, sa clé absente),
/// Windows rend le nom technique de la classe : il ne se montre jamais, la liste écrit alors
/// « Fichier GITATTRIBUTES ».
fn lire_nom_de_type(extension: &str) -> Option<String> {
    // Gardé pour les deux lectures : `AssocQueryStringW` appelé juste après `CoUninitialize`, pendant
    // que d'autres fils rendent COM à leur tour, plante parfois dans shell32 (10 fois sur 498).
    let _com = ComSta::initialiser();
    nom_lisible(lire_nom_de_windows(extension)?, &classes_de(extension))
}

/// `nom`, sauf s'il n'est que le nom technique d'une des `classes` de l'extension.
fn nom_lisible(nom: String, classes: &[String]) -> Option<String> {
    let technique = classes
        .iter()
        .any(|c| nom.trim().eq_ignore_ascii_case(c.trim()));
    (!nom.trim().is_empty() && !technique).then_some(nom)
}

/// Les classes (ProgID) que le registre donne à `extension` : celle qu'il déclare
/// (`HKEY_CLASSES_ROOT\.ext`, sa valeur par défaut) et celle que l'utilisateur a choisie.
fn classes_de(extension: &str) -> Vec<String> {
    let point = vers_wide(OsStr::new(&format!(".{extension}")));
    let mut classes = Vec::new();
    let mut tampon = [0u16; 256];
    let mut octets = size_of_val(&tampon) as u32;
    // SAFETY: `point` est terminé par 0 ; le tampon et sa taille en octets vont ensemble et
    // vivent pendant l'appel. Lecture seule.
    let declaree = unsafe {
        RegGetValueW(
            HKEY_CLASSES_ROOT,
            PCWSTR(point.as_ptr()),
            PCWSTR::null(),
            RRF_RT_REG_SZ,
            None,
            Some(tampon.as_mut_ptr().cast()),
            Some(&mut octets),
        )
    };
    if declaree.is_ok() {
        classes.extend(texte(&tampon));
    }
    let mut long = tampon.len() as u32;
    // SAFETY: comme ci-dessus ; la longueur est en caractères.
    let choisie = unsafe {
        AssocQueryStringW(
            ASSOCF_NONE,
            ASSOCSTR_PROGID,
            PCWSTR(point.as_ptr()),
            PCWSTR::null(),
            Some(PWSTR(tampon.as_mut_ptr())),
            &mut long,
        )
    };
    if choisie.is_ok() {
        classes.extend(texte(&tampon));
    }
    classes
}

/// Le texte d'un tampon terminé par 0, s'il n'est pas vide.
fn texte(tampon: &[u16]) -> Option<String> {
    let fin = tampon.iter().position(|&c| c == 0).unwrap_or(tampon.len());
    let texte = OsString::from_wide(&tampon[..fin])
        .to_string_lossy()
        .into_owned();
    (!texte.is_empty()).then_some(texte)
}

fn lire_nom_de_windows(extension: &str) -> Option<String> {
    let chemin = vers_wide(OsStr::new(&format!("x.{extension}")));
    let mut infos = SHFILEINFOW::default();
    // SAFETY: `chemin` est terminé par 0 et `infos` est un SHFILEINFOW de la taille annoncée,
    // tous deux valides pendant l'appel. Avec SHGFI_USEFILEATTRIBUTES, le fichier n'est pas lu.
    let lu = unsafe {
        SHGetFileInfoW(
            PCWSTR(chemin.as_ptr()),
            FILE_ATTRIBUTE_NORMAL,
            Some(&mut infos),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_USEFILEATTRIBUTES | SHGFI_TYPENAME,
        )
    };
    if lu == 0 {
        return None;
    }
    texte(&infos.szTypeName)
}

#[cfg(test)]
mod tests;
