//! Ce qu'une recherche de jeux demande à un disque, en lecture seule. Chaque appel peut bloquer : tous se font sur les
//! fils de [`super::voies`].

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use recif_core::chemin::lettre_du_chemin;
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY;

use crate::disques::{GenreDisque, genre_du_lecteur};

/// Un dossier forgé n'en fait pas lire davantage.
const ELEMENTS_MAX: usize = 10_000;

/// Un élément d'un dossier.
pub(super) struct Element {
    pub(super) nom: OsString,
    /// Vrai aussi pour un lien vers un dossier.
    pub(super) est_dossier: bool,
    /// Ce qu'il est vraiment se lit chez sa cible, peut-être sur un autre disque : à demander à part.
    pub(super) est_lien: bool,
    pub(super) taille: u64,
    pub(super) modifie: SystemTime,
}

pub(super) trait Fichiers: Send + Sync {
    /// Le disque ou le partage de ce chemin, sans le lire.
    fn disque(&self, chemin: &Path) -> OsString;
    /// Où mène ce chemin, s'il est un lien ; `None` aussi s'il ne se lit pas : la lecture le dira.
    fn lien(&self, chemin: &Path) -> Option<PathBuf>;
    /// Le contenu d'un fichier, au plus un octet de plus que `max` : son lecteur le refuse alors.
    fn lire(&self, chemin: &Path, max: usize) -> io::Result<Vec<u8>>;
    fn lister(&self, dossier: &Path) -> io::Result<Vec<Element>>;
    /// En erreur si rien n'est à ce chemin.
    fn est_un_dossier(&self, chemin: &Path) -> io::Result<bool>;
    /// Vrai si des jeux peuvent s'installer sur le disque de cette racine : ni réseau, ni lecteur optique.
    fn est_local(&self, racine: &Path) -> bool;
}

/// Les vrais.
pub(super) struct FichiersDeWindows;

impl Fichiers for FichiersDeWindows {
    fn disque(&self, chemin: &Path) -> OsString {
        let premier = chemin.components().next();
        premier.map_or_else(OsString::new, |c| c.as_os_str().to_ascii_lowercase())
    }

    fn lien(&self, chemin: &Path) -> Option<PathBuf> {
        let infos = fs::symlink_metadata(chemin).ok()?;
        infos.is_symlink().then(|| fs::read_link(chemin).ok())?
    }

    fn lire(&self, chemin: &Path, max: usize) -> io::Result<Vec<u8>> {
        let mut octets = Vec::new();
        let fichier = File::open(chemin)?;
        fichier.take(max as u64 + 1).read_to_end(&mut octets)?;
        Ok(octets)
    }

    fn lister(&self, dossier: &Path) -> io::Result<Vec<Element>> {
        let elements = fs::read_dir(dossier)?.take(ELEMENTS_MAX).map(|element| {
            let element = element?;
            // Déjà rendues avec le nom : rien ne se relit.
            let infos = element.metadata()?;
            Ok(Element {
                nom: element.file_name(),
                est_dossier: infos.file_attributes() & FILE_ATTRIBUTE_DIRECTORY.0 != 0,
                est_lien: infos.is_symlink(),
                taille: infos.len(),
                modifie: infos.modified()?,
            })
        });
        elements.collect()
    }

    fn est_un_dossier(&self, chemin: &Path) -> io::Result<bool> {
        fs::metadata(chemin).map(|infos| infos.is_dir())
    }

    fn est_local(&self, racine: &Path) -> bool {
        let genre = lettre_du_chemin(racine).and_then(genre_du_lecteur);
        matches!(genre, Some(GenreDisque::Fixe | GenreDisque::Amovible))
    }
}
