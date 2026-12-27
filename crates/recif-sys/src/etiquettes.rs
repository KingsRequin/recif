//! Les numéros des fichiers d'un dossier, d'une seule passe, pour y retrouver les étiquettes (R1720). Tout lit le
//! disque : jamais sur le fil de l'interface.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use recif_core::chemin::CleDeChemin;
use recif_core::etiquettes::{Cible, Identite, Sort, Vu};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_FILES, HANDLE};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_ID_EXTD_DIR_INFO, FILE_LIST_DIRECTORY,
    FileIdExtdDirectoryInfo, GetFileInformationByHandleEx,
};

use crate::erreurs::erreur_io;
use crate::liste::{chemin_etendu, nom_sur_le_disque};
use crate::surveillance::{existe_encore, identite, numeros_surs, ouvrir};

/// Ce que Windows remplit à chaque appel : quelques centaines de noms.
const TAMPON: usize = 64 * 1024;
/// La taille de l'en-tête d'une entrée, dont le nom peut finir avant lui.
const ENTETE: usize = size_of::<FILE_ID_EXTD_DIR_INFO>();

#[cfg(test)]
thread_local! {
    /// Combien de dossiers se sont lus en entier (essais).
    static LISTES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Le volume de `dossier`, si les numéros de ses fichiers sont sûrs (NTFS, ReFS) ; sinon `None`.
pub fn volume_du_dossier(dossier: &Path) -> io::Result<Option<u64>> {
    Ok(volume_sur(&ouvrir_le_dossier(dossier)?))
}

/// Tout ce que contient `dossier`, éléments cachés compris. En erreur si ce disque ne sait pas le dire d'une passe : ses
/// éléments se lisent alors un à un ([`cible_de`]).
pub fn numeros_du_dossier(dossier: &Path) -> io::Result<Vec<Vu>> {
    #[cfg(test)]
    LISTES.set(LISTES.get() + 1);
    let ouvert = ouvrir_le_dossier(dossier)?;
    let surs = volume_sur(&ouvert).is_some();
    // Des mots de 8 octets : chaque entrée commence sur l'un d'eux. L'en-tête de la dernière peut dépasser la fin de
    // son nom, jamais celle du tampon.
    let mut tampon = vec![0_u64; (TAMPON + ENTETE).div_ceil(8)];
    let mut vus = Vec::new();
    loop {
        // SAFETY: poignée vivante ; Windows n'écrit pas au-delà de la taille annoncée, plus petite que le tampon.
        let lu = unsafe {
            GetFileInformationByHandleEx(
                HANDLE(ouvert.as_raw_handle()),
                FileIdExtdDirectoryInfo,
                tampon.as_mut_ptr().cast(),
                TAMPON as u32,
            )
        };
        if let Err(e) = lu.map_err(erreur_io) {
            let dit = |code: u32| e.raw_os_error() == Some(code as i32);
            // La racine d'un disque vide n'a même pas « . ».
            let fini = dit(ERROR_NO_MORE_FILES.0) || vus.is_empty() && dit(ERROR_FILE_NOT_FOUND.0);
            return if fini { Ok(vus) } else { Err(e) };
        }
        lire_le_tampon(&tampon, surs, &mut vus);
    }
}

/// Ajoute à `vus` chaque entrée que Windows vient d'écrire dans `tampon`.
fn lire_le_tampon(tampon: &[u64], surs: bool, vus: &mut Vec<Vu>) {
    let taille = size_of_val(tampon);
    let mut place = 0;
    while place + ENTETE <= taille {
        // SAFETY: l'en-tête tient dans le tampon, et `place` y est un début d'entrée donné par Windows.
        let entree = unsafe {
            let entree = tampon.as_ptr().byte_add(place);
            entree.cast::<FILE_ID_EXTD_DIR_INFO>().read_unaligned()
        };
        let debut = place + std::mem::offset_of!(FILE_ID_EXTD_DIR_INFO, FileName);
        let longueur = entree.FileNameLength as usize;
        if debut + longueur > taille {
            return;
        }
        // SAFETY: le nom tient dans le tampon, vérifié à l'instant ; `debut` est pair.
        let nom = unsafe {
            let nom = tampon.as_ptr().byte_add(debut).cast::<u16>();
            std::slice::from_raw_parts(nom, longueur / 2)
        };
        let point = u16::from(b'.');
        if nom != [point] && nom != [point, point] {
            let numero = u128::from_le_bytes(entree.FileId.Identifier);
            vus.push(Vu {
                nom: OsString::from_wide(nom),
                numero: Some(numero).filter(|&numero| surs && numero != 0),
                creation: entree.CreationTime.cast_unsigned(),
            });
        }
        match entree.NextEntryOffset as usize {
            0 => return,
            suite => place += suite,
        }
    }
}

/// Le nom de l'élément `chemin`, tel que le disque l'écrit.
pub fn nom_reel(chemin: &Path) -> io::Result<OsString> {
    nom_sur_le_disque(chemin)
}

/// L'élément `chemin` (d'un lien, le lien), tel que ses étiquettes le reconnaissent.
pub fn cible_de(chemin: &Path) -> io::Result<Cible> {
    let Some(element) = ouvrir(chemin) else {
        return cible_dans_son_dossier(chemin);
    };
    Ok(Cible {
        chemin: chemin.to_path_buf(),
        identite: identite_sure(&element),
        creation: element.metadata()?.creation_time(),
    })
}

/// Voir [`cible_de`], pour un élément qui ne se laisse pas ouvrir. Sans numéro, il passerait pour celui d'un disque qui
/// n'en a pas de sûrs : en erreur si son dossier ne dit pas le sien.
fn cible_dans_son_dossier(chemin: &Path) -> io::Result<Cible> {
    // Absent, il ne fait pas lire tout le dossier.
    let vu = fs::symlink_metadata(chemin_etendu(chemin))?;
    let dossier = chemin.parent().unwrap_or(chemin);
    let Some(volume) = volume_du_dossier(dossier)? else {
        return Ok(Cible {
            chemin: chemin.to_path_buf(),
            identite: None,
            creation: vu.creation_time(),
        });
    };
    let nom = CleDeChemin::de(chemin.file_name().unwrap_or_default());
    let vus = numeros_du_dossier(dossier)?;
    let vu = vus.into_iter().find(|vu| CleDeChemin::de(&vu.nom) == nom);
    let lu = vu.and_then(|vu| Some((vu.numero?, vu.creation)));
    let (numero, creation) = lu.ok_or(io::ErrorKind::NotFound)?;
    Ok(Cible {
        chemin: chemin.to_path_buf(),
        identite: Some((volume, numero)),
        creation,
    })
}

/// Ce qu'est devenu l'élément de ce numéro, sur le disque de `dossier` ; `None` si Windows ne le dit pas, ou pas encore.
pub fn sort_du_numero(dossier: &Path, (volume, numero): Identite) -> Option<Sort> {
    let dossier = ouvrir_le_dossier(dossier).ok()?;
    if volume_sur(&dossier) != Some(volume) {
        return None;
    }
    Some(match existe_encore(&dossier, numero.to_le_bytes())? {
        true => Sort::Vivant,
        false => Sort::Mort,
    })
}

/// Ouvert pour la liste ; d'une jonction, le dossier où elle mène, que l'on montre.
fn ouvrir_le_dossier(dossier: &Path) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(FILE_LIST_DIRECTORY.0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(chemin_etendu(dossier))
}

fn volume_sur(ouvert: &File) -> Option<u64> {
    identite_sure(ouvert).map(|(volume, _)| volume)
}

/// `None` si le numéro de cet élément peut passer à un autre.
fn identite_sure(ouvert: &File) -> Option<Identite> {
    if !numeros_surs(ouvert) {
        return None;
    }
    let (volume, numero) = identite(HANDLE(ouvert.as_raw_handle()))?;
    Some((volume, u128::from_le_bytes(numero)))
}

#[cfg(test)]
mod tests;
