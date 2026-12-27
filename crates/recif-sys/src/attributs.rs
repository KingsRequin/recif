//! Les attributs d'un fichier ou d'un dossier. Récif ne les change jamais : ce module sert au rendu hors
//! écran et aux essais, dans leurs dossiers temporaires.

use std::io;
use std::path::Path;

use windows::Win32::Storage::FileSystem::{FILE_FLAGS_AND_ATTRIBUTES, SetFileAttributesW};
use windows::core::HSTRING;

/// Pose ces `attributs` (`recif_core::entree::attr`) à la place de ceux de `chemin`.
pub fn poser(chemin: &Path, attributs: u32) -> io::Result<()> {
    let nom = HSTRING::from(chemin.as_os_str());
    // SAFETY: `nom` est terminé par 0 et vit pendant l'appel.
    unsafe { SetFileAttributesW(&nom, FILE_FLAGS_AND_ATTRIBUTES(attributs)) }.map_err(Into::into)
}
