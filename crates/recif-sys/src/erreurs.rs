//! Les erreurs de Windows rendues en erreurs d'E/S, ou en texte.

use std::io;

use windows::Win32::Foundation::{
    ERROR_BAD_NETPATH, ERROR_CONNECTION_ABORTED, ERROR_FILE_NOT_FOUND, ERROR_HOST_UNREACHABLE,
    ERROR_NETNAME_DELETED, ERROR_NETWORK_UNREACHABLE, ERROR_NO_MEDIA_IN_DRIVE, ERROR_NOT_READY,
    ERROR_PATH_NOT_FOUND, ERROR_SEM_TIMEOUT, ERROR_TIMEOUT, ERROR_UNEXP_NET_ERR, WIN32_ERROR,
};
use windows::core::HRESULT;

/// Erreur d'E/S qui porte le code Win32 d'origine, et donc le bon `ErrorKind` : la
/// conversion de `windows` garde le HRESULT, qui donne `ErrorKind::Uncategorized`.
pub(crate) fn erreur_io(erreur: windows::core::Error) -> io::Error {
    match WIN32_ERROR::from_error(&erreur) {
        Some(code) => io::Error::from_raw_os_error(code.0 as i32),
        None => erreur.into(),
    }
}

/// Vrai si Windows dit l'élément introuvable (`ERROR_FILE_NOT_FOUND`,
/// `ERROR_PATH_NOT_FOUND`). std range aussi sous `ErrorKind::NotFound` `ERROR_BAD_NETPATH`,
/// `ERROR_BAD_NET_NAME` et `ERROR_INVALID_DRIVE` (un partage qui hoquette), qui ne prouvent pas
/// l'absence. Un disque débranché dit pourtant `ERROR_PATH_NOT_FOUND` : une opération qui conclut à
/// une disparition passe par `operations::trace::disparu`.
pub fn dit_introuvable(erreur: &io::Error) -> bool {
    dit_un_de(erreur, [ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND])
}

/// Vrai si Windows dit un lecteur sans rien dedans. Un disque qui se réveille peut le dire aussi : à ne croire
/// que d'un lecteur amovible.
pub(crate) fn dit_sans_support(erreur: &io::Error) -> bool {
    dit_un_de(erreur, [ERROR_NOT_READY, ERROR_NO_MEDIA_IN_DRIVE])
}

fn dit_un_de(erreur: &io::Error, codes: [WIN32_ERROR; 2]) -> bool {
    (codes.iter()).any(|code| erreur.raw_os_error() == Some(code.0 as i32))
}

/// Vrai si l'erreur vient d'un partage qui ne répond pas : Récif s'est lassé ([`Muet`](crate::patience::Muet)), ou Windows
/// dit la machine injoignable ou la connexion perdue. Un nom de partage que la machine ne connaît pas
/// (`ERROR_BAD_NET_NAME`) n'en est pas : elle a répondu.
pub fn dit_muet(erreur: &io::Error) -> bool {
    match erreur.raw_os_error() {
        Some(code) => est_un_code_muet(code as u32),
        None => (erreur.get_ref()).is_some_and(|e| e.is::<crate::patience::Muet>()),
    }
}

/// [`dit_muet`], d'un code de Windows.
pub(crate) fn est_un_code_muet(code: u32) -> bool {
    [
        ERROR_BAD_NETPATH,
        ERROR_UNEXP_NET_ERR,
        ERROR_NETNAME_DELETED,
        ERROR_SEM_TIMEOUT,
        ERROR_NETWORK_UNREACHABLE,
        ERROR_HOST_UNREACHABLE,
        ERROR_CONNECTION_ABORTED,
        // Celui par lequel `liste::lire_trouve` dit la patience passée.
        ERROR_TIMEOUT,
    ]
    .contains(&WIN32_ERROR(code))
}

/// Le message de Windows pour `hr` (`FormatMessageW`), ou son code s'il n'en a pas. Les
/// erreurs du moteur de copie (`COPYENGINE_E_*`), que Windows ne sait pas dire, sont dites
/// par Récif.
pub(crate) fn message_de_windows(hr: HRESULT) -> String {
    if let Some(message) = message_du_moteur_de_copie(hr) {
        return message.to_string();
    }
    let message = hr.message();
    if message.is_empty() {
        format!("erreur 0x{:08X}", hr.0 as u32)
    } else {
        message
    }
}

/// Le texte d'une erreur du moteur de copie de Windows (`IFileOperation`), pour lesquelles
/// `FormatMessageW` ne rend rien. `USER_CANCELLED` et `CANCELLED` sont des arrêts, jamais
/// montrés ; les codes rares gardent leur numéro.
fn message_du_moteur_de_copie(hr: HRESULT) -> Option<&'static str> {
    use windows::Win32::UI::Shell::*;
    Some(match hr {
        COPYENGINE_E_SHARING_VIOLATION_SRC => "L'élément est ouvert dans un autre programme.",
        COPYENGINE_E_SHARING_VIOLATION_DEST => {
            "L'élément de destination est ouvert dans un autre programme."
        }
        COPYENGINE_E_ACCESS_DENIED_SRC => "Accès refusé à l'élément.",
        COPYENGINE_E_ACCESS_DENIED_DEST => "Accès refusé à la destination.",
        COPYENGINE_E_ACCESSDENIED_READONLY => "L'élément est en lecture seule.",
        COPYENGINE_E_REQUIRES_ELEVATION => "Il faut les droits d'administrateur.",
        COPYENGINE_E_PATH_NOT_FOUND_SRC => "L'élément est introuvable.",
        COPYENGINE_E_PATH_NOT_FOUND_DEST => "La destination est introuvable.",
        // Même valeur que `COPYENGINE_E_RECYCLE_UNKNOWN_ERROR` : le texte vaut pour les deux.
        COPYENGINE_E_CANT_REACH_SOURCE => {
            "Windows n'a pas pu atteindre l'élément, ou le mettre à la corbeille."
        }
        COPYENGINE_E_NET_DISCONNECT_SRC => "La connexion réseau à l'élément est perdue.",
        COPYENGINE_E_NET_DISCONNECT_DEST => "La connexion réseau à la destination est perdue.",
        COPYENGINE_E_DISK_FULL | COPYENGINE_E_DISK_FULL_CLEAN => {
            "Il n'y a plus assez de place sur le disque de destination."
        }
        COPYENGINE_E_REMOVABLE_FULL => "Le disque amovible de destination est plein.",
        COPYENGINE_E_FAT_MAX_IN_ROOT => "La racine du disque de destination est pleine.",
        COPYENGINE_E_FILE_TOO_LARGE => {
            "Le fichier est trop volumineux pour le disque de destination."
        }
        COPYENGINE_E_PATH_TOO_DEEP_SRC => "Le chemin de l'élément est trop long.",
        COPYENGINE_E_PATH_TOO_DEEP_DEST => "Le chemin de destination est trop long.",
        COPYENGINE_E_NEWFILE_NAME_TOO_LONG | COPYENGINE_E_NEWFOLDER_NAME_TOO_LONG => {
            "Le nom est trop long."
        }
        COPYENGINE_E_INVALID_FILES_SRC => "Le nom de l'élément n'est pas valide.",
        COPYENGINE_E_INVALID_FILES_DEST => "Le nom n'est pas valide à la destination.",
        COPYENGINE_E_SAME_FILE => "La source et la destination sont le même élément.",
        COPYENGINE_E_DEST_SUBTREE => "La destination est dans le dossier source.",
        COPYENGINE_E_DEST_SAME_TREE => "La destination est le dossier source lui-même.",
        COPYENGINE_E_FLD_IS_FILE_DEST => "Un fichier du même nom existe déjà à la destination.",
        COPYENGINE_E_FILE_IS_FLD_DEST => "Un dossier du même nom existe déjà à la destination.",
        COPYENGINE_E_ALREADY_EXISTS_NORMAL
        | COPYENGINE_E_ALREADY_EXISTS_READONLY
        | COPYENGINE_E_ALREADY_EXISTS_SYSTEM
        | COPYENGINE_E_ALREADY_EXISTS_FOLDER => "Un élément du même nom existe déjà.",
        COPYENGINE_E_DIR_NOT_EMPTY => "Le dossier n'est pas vide.",
        COPYENGINE_E_ROOT_DIR_SRC | COPYENGINE_E_ROOT_DIR_DEST => {
            "L'opération est impossible sur la racine d'un disque."
        }
        COPYENGINE_E_CANNOT_MOVE_FROM_RECYCLE_BIN => {
            "Windows refuse de sortir cet élément de la corbeille."
        }
        COPYENGINE_E_CANNOT_MOVE_SHARED_FOLDER => "Un dossier partagé ne peut pas être déplacé.",
        COPYENGINE_E_RECYCLE_BIN_NOT_FOUND => "Ce disque n'a pas de corbeille.",
        COPYENGINE_E_RECYCLE_PATH_TOO_LONG => "Le chemin est trop long pour la corbeille.",
        COPYENGINE_E_RECYCLE_SIZE_TOO_BIG => "L'élément est trop volumineux pour la corbeille.",
        COPYENGINE_E_RECYCLE_FORCE_NUKE => "L'élément ne peut pas aller à la corbeille.",
        COPYENGINE_E_DEST_IS_RO_CD
        | COPYENGINE_E_DEST_IS_RW_CD
        | COPYENGINE_E_DEST_IS_R_CD
        | COPYENGINE_E_DEST_IS_RO_DVD
        | COPYENGINE_E_DEST_IS_RW_DVD
        | COPYENGINE_E_DEST_IS_R_DVD => "La destination est un disque optique.",
        COPYENGINE_E_STREAM_LOSS
        | COPYENGINE_E_EA_LOSS
        | COPYENGINE_E_EA_NOT_SUPPORTED
        | COPYENGINE_E_PROPERTY_LOSS
        | COPYENGINE_E_PROPERTIES_LOSS
        | COPYENGINE_E_ENCRYPTION_LOSS => {
            "La destination ne peut pas garder toutes les données de l'élément."
        }
        COPYENGINE_E_INTERNET_ITEM_UNAVAILABLE => "L'élément en ligne est indisponible.",
        COPYENGINE_E_INTERNET_ITEM_STORAGE_PROVIDER_ERROR => {
            "Le service de stockage en ligne ne répond pas."
        }
        COPYENGINE_E_INTERNET_ITEM_STORAGE_PROVIDER_PAUSED => {
            "La synchronisation du stockage en ligne est en pause."
        }
        COPYENGINE_E_BLOCKED_BY_DLP_POLICY
        | COPYENGINE_E_SILENT_FAIL_BY_DLP_POLICY
        | COPYENGINE_E_BLOCKED_BY_EDP_POLICY
        | COPYENGINE_E_BLOCKED_BY_EDP_FOR_REMOVABLE_DRIVE
        | COPYENGINE_E_RMS_BLOCKED_BY_EDP_FOR_REMOVABLE_DRIVE => {
            "Une règle de protection des données l'interdit."
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    use windows::Win32::Foundation::{E_FAIL, ERROR_FILE_NOT_FOUND};
    use windows::core::HRESULT;

    #[test]
    fn code_win32_garde_son_genre() {
        let e = erreur_io(HRESULT::from_win32(ERROR_FILE_NOT_FOUND.0).into());
        assert_eq!(e.kind(), io::ErrorKind::NotFound);
        assert_eq!(e.raw_os_error(), Some(ERROR_FILE_NOT_FOUND.0 as i32));
    }

    /// Un partage ou un lecteur qui ne répond pas ne dit pas que l'élément n'est plus là, même si std range tout ensemble.
    #[test]
    fn un_partage_muet_n_est_pas_une_absence() {
        for (code, absent) in [(2, true), (3, true), (53, false), (67, false), (15, false)] {
            let e = io::Error::from_raw_os_error(code);
            assert_eq!(e.kind(), io::ErrorKind::NotFound, "{code}");
            assert_eq!(dit_introuvable(&e), absent, "{code}");
        }
    }

    #[test]
    fn autre_hresult_garde_son_code() {
        let e = erreur_io(E_FAIL.into());
        assert_eq!(e.raw_os_error(), Some(E_FAIL.0));
    }

    #[test]
    fn erreur_du_moteur_de_copie_en_clair() {
        use windows::Win32::UI::Shell::{
            COPYENGINE_E_SHARING_VIOLATION_DEST, COPYENGINE_E_SHARING_VIOLATION_SRC,
        };
        // Windows n'a pas de texte pour ces codes (`FormatMessageW` ne rend rien).
        assert_eq!(
            message_de_windows(COPYENGINE_E_SHARING_VIOLATION_SRC),
            "L'élément est ouvert dans un autre programme."
        );
        assert_eq!(
            message_de_windows(COPYENGINE_E_SHARING_VIOLATION_DEST),
            "L'élément de destination est ouvert dans un autre programme."
        );
        // Un code du moteur sans texte connu garde son code ; un code Win32, le texte de
        // Windows.
        assert_eq!(
            message_de_windows(HRESULT(0x8027_00FF_u32 as i32)),
            "erreur 0x802700FF"
        );
        let introuvable = message_de_windows(HRESULT::from_win32(ERROR_FILE_NOT_FOUND.0));
        assert!(!introuvable.is_empty() && !introuvable.starts_with("erreur 0x"));
    }

    #[test]
    fn textes_justes_pour_un_code_partage_et_pour_la_corbeille() {
        use windows::Win32::UI::Shell::{
            COPYENGINE_E_CANNOT_MOVE_FROM_RECYCLE_BIN, COPYENGINE_E_CANT_REACH_SOURCE,
            COPYENGINE_E_RECYCLE_UNKNOWN_ERROR,
        };
        // Un code, deux sens (copie injoignable, mise à la corbeille en échec) : le texte vaut
        // pour les deux.
        assert_eq!(
            COPYENGINE_E_CANT_REACH_SOURCE,
            COPYENGINE_E_RECYCLE_UNKNOWN_ERROR
        );
        let partage = message_de_windows(COPYENGINE_E_RECYCLE_UNKNOWN_ERROR);
        assert!(
            partage.contains("atteindre") && partage.contains("corbeille"),
            "{partage}"
        );
        // La restauration de Récif (Ctrl+Z d'une mise à la corbeille) est un `MoveItem` depuis
        // la corbeille : le texte ne renvoie pas à « restaurer ».
        let corbeille = message_de_windows(COPYENGINE_E_CANNOT_MOVE_FROM_RECYCLE_BIN);
        assert!(!corbeille.contains("restaur"), "{corbeille}");
    }
}
