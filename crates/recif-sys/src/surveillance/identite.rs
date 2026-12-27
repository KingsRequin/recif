//! L'identité d'un fichier ou d'un dossier, celle qui dit que deux chemins mènent au même, ou qu'un
//! chemin mène encore au même.

use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::path::Path;

use windows::Win32::Foundation::{ERROR_INVALID_PARAMETER, HANDLE};
use windows::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, ExtendedFileIdType, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_FLAGS_AND_ATTRIBUTES, FILE_ID_128, FILE_ID_DESCRIPTOR,
    FILE_ID_DESCRIPTOR_0, FILE_ID_INFO, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, FILE_STANDARD_INFO, FileIdInfo, FileStandardInfo, GetFileInformationByHandle,
    GetFileInformationByHandleEx, GetVolumeInformationByHandleW, OpenFileById,
};
use windows::Win32::System::SystemServices::FILE_SUPPORTS_OPEN_BY_FILE_ID;

use crate::liste::chemin_etendu;

/// Ce qui identifie un élément quel que soit le chemin qui y mène (une lettre ou le partage du même
/// disque, une jonction) : son volume et son numéro sur ce volume.
pub type Identite = (u64, [u8; 16]);

/// L'identité de l'élément `chemin` (d'un lien, la sienne et non celle de sa cible) ; `None` s'il
/// n'est pas là ou ne se lit pas. Lit le disque : jamais sur le fil de l'interface.
pub fn identite_de(chemin: &Path) -> Option<Identite> {
    identite(HANDLE(ouvrir(chemin)?.as_raw_handle()))
}

/// L'élément `chemin`, ouvert pour ses seuls attributs ; d'un lien, le lien.
pub(crate) fn ouvrir(chemin: &Path) -> Option<File> {
    OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).0)
        .open(chemin_etendu(chemin))
        .ok()
}

/// L'identité du fichier ou du dossier ouvert sur `poignee`.
pub(crate) fn identite(poignee: HANDLE) -> Option<Identite> {
    let mut id = FILE_ID_INFO::default();
    // SAFETY: le tampon a la taille annoncée et vit pendant l'appel.
    let lu = unsafe {
        GetFileInformationByHandleEx(
            poignee,
            FileIdInfo,
            (&raw mut id).cast::<c_void>(),
            size_of::<FILE_ID_INFO>() as u32,
        )
    };
    if lu.is_ok()
        && let Some(numero) = numero_de_128_bits(&id)
    {
        return Some(numero);
    }
    // Un système de fichiers sans numéro de 128 bits (FAT) : celui de 64 bits, unique hors
    // de ReFS. Les deux poignées comparées sont sur le même système : elles prennent le même
    // chemin.
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: structure de sortie valide pendant l'appel.
    unsafe { GetFileInformationByHandle(poignee, &mut info) }.ok()?;
    numero_de_64_bits(&info)
}

/// Le volume et le numéro de 128 bits de `id`, s'il en a un : un système de fichiers qui ne
/// tient pas de numéro de 128 bits peut rendre un `FileId` nul (MS-FSCC 2.4.26), qui ne
/// distinguerait aucun fichier.
fn numero_de_128_bits(id: &FILE_ID_INFO) -> Option<Identite> {
    (id.FileId.Identifier != [0; 16]).then_some((id.VolumeSerialNumber, id.FileId.Identifier))
}

/// Le volume et le numéro de 64 bits de `info` ; nul, il ne distinguerait aucun fichier non plus.
fn numero_de_64_bits(info: &BY_HANDLE_FILE_INFORMATION) -> Option<Identite> {
    let numero = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    (numero != 0).then(|| {
        (
            u64::from(info.dwVolumeSerialNumber),
            u128::from(numero).to_le_bytes(),
        )
    })
}

/// L'élément de ce `numero`, ouvert pour ses seuls attributs, sans gêner personne ; `du_disque` est n'importe quel élément
/// ouvert du même volume. La poignée est à fermer.
pub(super) fn ouvrir_par_numero(
    du_disque: HANDLE,
    numero: [u8; 16],
    drapeaux: FILE_FLAGS_AND_ATTRIBUTES,
) -> windows::core::Result<HANDLE> {
    let descripteur = FILE_ID_DESCRIPTOR {
        dwSize: size_of::<FILE_ID_DESCRIPTOR>() as u32,
        Type: ExtendedFileIdType,
        Anonymous: FILE_ID_DESCRIPTOR_0 {
            ExtendedFileId: FILE_ID_128 { Identifier: numero },
        },
    };
    // SAFETY: `du_disque` est ouverte et désigne le volume ; le descripteur vit pendant l'appel.
    unsafe {
        OpenFileById(
            du_disque,
            &descripteur,
            FILE_READ_ATTRIBUTES.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            drapeaux,
        )
    }
}

/// Vrai si l'élément ouvert est supprimé, et n'attend que la fermeture de ses poignées ; `None` s'il ne le dit pas.
pub(super) fn en_suppression(poignee: HANDLE) -> Option<bool> {
    let mut info = FILE_STANDARD_INFO::default();
    // SAFETY: structure de sortie de la taille annoncée, valide pendant l'appel.
    let lu = unsafe {
        GetFileInformationByHandleEx(
            poignee,
            FileStandardInfo,
            (&raw mut info).cast::<c_void>(),
            size_of::<FILE_STANDARD_INFO>() as u32,
        )
    };
    lu.is_ok().then_some(info.DeletePending)
}

/// Vrai si l'élément de ce `numero` existe encore sur le volume de `du_disque`, faux s'il n'existe plus ; `None` si
/// Windows ne le dit pas : accès refusé, ou supprimé mais tenu par un programme, il s'ouvre encore.
pub(crate) fn existe_encore(du_disque: &File, numero: [u8; 16]) -> Option<bool> {
    let drapeaux = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT;
    match ouvrir_par_numero(HANDLE(du_disque.as_raw_handle()), numero, drapeaux) {
        Ok(poignee) => {
            // SAFETY: la poignée vient de s'ouvrir, et n'est à personne d'autre.
            let element = unsafe { File::from_raw_handle(poignee.0) };
            let en_suppression = en_suppression(HANDLE(element.as_raw_handle()))?;
            (!en_suppression).then_some(true)
        }
        Err(e) if e.code() == ERROR_INVALID_PARAMETER.to_hresult() => Some(false),
        Err(_) => None,
    }
}

/// Vrai si le disque de `element` ne redonne jamais le numéro d'un élément parti : NTFS et ReFS. Un partage
/// peut se dire NTFS sans l'être ; il ne sait alors pas ouvrir par numéro.
pub(crate) fn numeros_surs(element: &File) -> bool {
    let mut nom = [0u16; 32];
    let mut drapeaux = 0;
    // SAFETY: poignée vivante ; sorties locales, le tampon passé avec sa taille.
    let lu = unsafe {
        GetVolumeInformationByHandleW(
            HANDLE(element.as_raw_handle()),
            None,
            None,
            None,
            Some(&mut drapeaux),
            Some(&mut nom),
        )
    };
    let fin = nom.iter().position(|&c| c == 0).unwrap_or(nom.len());
    let nom = String::from_utf16_lossy(&nom[..fin]);
    lu.is_ok()
        && drapeaux & FILE_SUPPORTS_OPEN_BY_FILE_ID != 0
        && matches!(nom.as_str(), "NTFS" | "ReFS")
}

#[cfg(test)]
mod tests {
    use windows::Win32::Storage::FileSystem::FILE_ID_128;

    use super::*;

    #[test]
    fn l_identite_suit_le_renommage_et_distingue_un_remplacant() {
        let dossier = tempfile::tempdir().unwrap();
        let (x, y) = (dossier.path().join("x"), dossier.path().join("y"));
        std::fs::write(&x, "x").unwrap();
        let avant = identite_de(&x);
        assert!(avant.is_some() && avant == identite_de(&x));
        std::fs::rename(&x, &y).unwrap();
        assert_eq!(identite_de(&x), None);
        assert_eq!(identite_de(&y), avant);
        std::fs::write(&x, "x").unwrap();
        assert_ne!(identite_de(&x), avant);
        let sous = dossier.path().join("sous");
        std::fs::create_dir(&sous).unwrap();
        assert!(identite_de(&sous).is_some());
    }

    #[test]
    fn un_numero_de_fichier_nul_ne_compte_pas() {
        let id = |octet: u8| FILE_ID_INFO {
            VolumeSerialNumber: 7,
            FileId: FILE_ID_128 {
                Identifier: [octet; 16],
            },
        };
        assert_eq!(numero_de_128_bits(&id(0)), None);
        assert_eq!(numero_de_128_bits(&id(1)), Some((7, [1; 16])));

        let info = |haut, bas| BY_HANDLE_FILE_INFORMATION {
            dwVolumeSerialNumber: 7,
            nFileIndexHigh: haut,
            nFileIndexLow: bas,
            ..Default::default()
        };
        assert_eq!(numero_de_64_bits(&info(0, 0)), None);
        assert_eq!(
            numero_de_64_bits(&info(1, 2)),
            Some((7, ((1_u128 << 32) | 2).to_le_bytes()))
        );
    }
}
