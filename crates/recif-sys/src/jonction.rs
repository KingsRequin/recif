//! Les jonctions : un dossier qui mène à un autre, comme `mklink /J`. Récif n'en crée pas pour
//! l'utilisateur ; les essais et le rendu hors écran en posent pour montrer un dossier par un
//! autre chemin que son chemin réel (R239).

use std::fs;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_WRITE,
    FILE_SHARE_MODE, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::SystemServices::IO_REPARSE_TAG_MOUNT_POINT;
use windows::core::PCWSTR;

use crate::erreurs::erreur_io;
use crate::liste::vers_wide;

/// `FSCTL_SET_REPARSE_POINT` (winioctl.h) : pose un point d'analyse sur un fichier ou un dossier.
const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00A4;

/// Crée la jonction `lien` (un dossier qui n'existe pas encore) vers le dossier `cible`, chemin
/// absolu, dans le processus : un point d'analyse de montage posé par `FSCTL_SET_REPARSE_POINT`,
/// sans droits d'administrateur (seuls les liens symboliques en demandent) ni programme lancé.
/// `fs::remove_dir(lien)` la retire sans toucher au contenu de sa cible. Si le point d'analyse
/// n'a pas pu être posé, le dossier `lien` créé en route est retiré.
pub fn creer(lien: &Path, cible: &Path) -> io::Result<()> {
    if !cible.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("cible relative : {}", cible.display()),
        ));
    }
    let tampon = point_de_montage(cible)?;
    fs::create_dir(lien)?;
    let pose = poser(lien, &tampon);
    if pose.is_err() {
        let _ = fs::remove_dir(lien);
    }
    pose
}

/// Le `REPARSE_DATA_BUFFER` d'un point de montage vers `cible` : l'en-tête (marque, longueur des
/// données, réserve), puis la place et la longueur de chaque nom dans les chemins, puis les deux
/// noms, chacun suivi de son zéro : celui que suit le système (`\??\C:\…`) et celui qui se
/// montre (`C:\…`).
fn point_de_montage(cible: &Path) -> io::Result<Vec<u8>> {
    let unites: Vec<u16> = cible.as_os_str().encode_wide().collect();
    let etendu: Vec<u16> = r"\\?\".encode_utf16().collect();
    let montre = unites.strip_prefix(etendu.as_slice()).unwrap_or(&unites);
    let suivi: Vec<u16> = r"\??\"
        .encode_utf16()
        .chain(montre.iter().copied())
        .collect();
    let trop_longue = || io::Error::new(io::ErrorKind::InvalidInput, "cible trop longue");
    let octets = |unites: usize| u16::try_from(unites * 2).map_err(|_| trop_longue());
    let chemins = [suivi.as_slice(), &[0], montre, &[0]].concat();
    let mut tampon = Vec::new();
    tampon.extend(IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes());
    tampon.extend(
        octets(chemins.len())?
            .checked_add(8)
            .ok_or_else(trop_longue)?
            .to_le_bytes(),
    );
    tampon.extend(0u16.to_le_bytes());
    tampon.extend(0u16.to_le_bytes());
    tampon.extend(octets(suivi.len())?.to_le_bytes());
    tampon.extend(octets(suivi.len() + 1)?.to_le_bytes());
    tampon.extend(octets(montre.len())?.to_le_bytes());
    tampon.extend(chemins.iter().flat_map(|u| u.to_le_bytes()));
    Ok(tampon)
}

/// Pose `tampon` sur le dossier vide `lien`.
fn poser(lien: &Path, tampon: &[u8]) -> io::Result<()> {
    let large = vers_wide(lien.as_os_str());
    // SAFETY: `large` est terminé par 0 et vit pendant l'appel ; le point d'analyse lui-même
    // est ouvert, sans partage, le temps de le poser.
    let poignee = unsafe {
        CreateFileW(
            PCWSTR(large.as_ptr()),
            FILE_GENERIC_WRITE.0,
            FILE_SHARE_MODE(0),
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            None,
        )
    }
    .map_err(erreur_io)?;
    let mut rendu = 0u32;
    // SAFETY: tampon d'entrée valide de la longueur donnée ; aucune sortie ; poignée ouverte,
    // fermée juste après.
    let pose = unsafe {
        DeviceIoControl(
            poignee,
            FSCTL_SET_REPARSE_POINT,
            Some(tampon.as_ptr().cast()),
            tampon.len() as u32,
            None,
            0,
            Some(&mut rendu),
            None,
        )
    };
    // SAFETY: poignée ouverte ci-dessus, fermée une seule fois.
    unsafe {
        let _ = CloseHandle(poignee);
    }
    pose.map_err(erreur_io)
}

#[cfg(test)]
mod tests {
    use std::os::windows::fs::FileTypeExt;
    use std::path::PathBuf;

    use super::*;
    use crate::essais::nom_long;

    #[test]
    fn une_jonction_mene_a_sa_cible_et_se_retire_seule() {
        let tmp = tempfile::tempdir().unwrap();
        let (cible, lien) = (tmp.path().join("cible"), tmp.path().join("lien"));
        fs::create_dir(&cible).unwrap();
        fs::write(cible.join("f.txt"), b"x").unwrap();
        creer(&lien, &cible).unwrap();
        assert!(
            fs::symlink_metadata(&lien)
                .unwrap()
                .file_type()
                .is_symlink_dir()
        );
        assert!(lien.join("f.txt").is_file());
        assert_eq!(nom_long(&lien), nom_long(&cible));
        fs::remove_dir(&lien).unwrap();
        assert!(cible.join("f.txt").is_file(), "la cible reste entière");
        // Une cible écrite avec `\\?\` mène au même dossier.
        let etendue = PathBuf::from(format!(r"\\?\{}", nom_long(&cible).display()));
        creer(&lien, &etendue).unwrap();
        assert!(lien.join("f.txt").is_file());
        fs::remove_dir(&lien).unwrap();
    }

    #[test]
    fn une_jonction_qui_ne_se_cree_pas_ne_laisse_rien() {
        let tmp = tempfile::tempdir().unwrap();
        let cible = tmp.path().join("cible");
        fs::create_dir(&cible).unwrap();
        let relative = creer(&tmp.path().join("lien"), Path::new("cible")).unwrap_err();
        assert_eq!(relative.kind(), io::ErrorKind::InvalidInput);
        // Un lien qui existe déjà : refusé, et laissé tel quel.
        let deja = tmp.path().join("deja");
        fs::create_dir(&deja).unwrap();
        fs::write(deja.join("f.txt"), b"x").unwrap();
        assert_eq!(
            creer(&deja, &cible).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert!(deja.join("f.txt").is_file());
        // Refusé par Windows une fois le dossier créé : le point d'analyse dépasse les 16 Kio
        // qu'il permet (`MAXIMUM_REPARSE_DATA_BUFFER_SIZE`), avec une cible de 6 000 unités,
        // écrite deux fois. Le dossier créé en route est retiré.
        let lien = tmp.path().join("lien");
        let longue = PathBuf::from(format!(
            r"C:\{}",
            format!(r"{}\", "a".repeat(199)).repeat(30)
        ));
        assert!(point_de_montage(&longue).unwrap().len() > 16 * 1024);
        let refus = creer(&lien, &longue).unwrap_err();
        // `ERROR_INVALID_REPARSE_DATA`, rendu par `DeviceIoControl`.
        assert_eq!(refus.raw_os_error(), Some(4392), "{refus}");
        assert!(!lien.exists(), "le dossier créé en route reste");
        assert_eq!(
            fs::read_dir(tmp.path()).unwrap().count(),
            2,
            "seuls « cible » et « deja » restent"
        );
    }
}
