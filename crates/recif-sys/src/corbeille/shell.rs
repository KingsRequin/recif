//! Le repli : ce que le shell dit d'un élément dont Récif ne connaît pas la version de fiche.

use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    FOLDERID_RecycleBinFolder, IShellItem, IShellItem2, KNOWN_FOLDER_FLAG, PID_DISPLACED_DATE,
    PID_DISPLACED_FROM, PSGUID_DISPLACED, SHCreateItemFromRelativeName, SHGetKnownFolderItem,
};
use windows::core::{GUID, PCWSTR, PWSTR};

use recif_core::chemin::meme_chemin;
use recif_core::corbeille::Fiche;
use recif_core::entree::millisecondes_unix;

use crate::com::ComSta;
use crate::liste::vers_wide;

/// Le dossier d'origine, sans le nom de l'élément.
const ORIGINE: PROPERTYKEY = PROPERTYKEY {
    fmtid: PSGUID_DISPLACED,
    pid: PID_DISPLACED_FROM,
};
const SUPPRIME_LE: PROPERTYKEY = PROPERTYKEY {
    fmtid: PSGUID_DISPLACED,
    pid: PID_DISPLACED_DATE,
};
/// `System.ItemNameDisplay` : le nom d'origine, sauf une extension que Windows cache toujours.
const NOM: PROPERTYKEY = PROPERTYKEY {
    fmtid: FMTID_STORAGE,
    pid: 10,
};
/// `System.Size`.
const TAILLE: PROPERTYKEY = PROPERTYKEY {
    fmtid: FMTID_STORAGE,
    pid: 12,
};
const FMTID_STORAGE: GUID = GUID::from_u128(0xb725f130_47ef_101a_a5f1_02608c9eebac);

/// Ce que la fiche du contenu `$R…` dirait, demandé au shell ; `None` s'il ne le connaît pas.
pub(super) fn demander(contenu: &Path) -> Option<Fiche> {
    #[cfg(any(test, feature = "garde-essais"))]
    super::garde_de_la_corbeille("demander un élément au shell de la vraie corbeille");
    lire(contenu)
}

/// Le shell ne donne les propriétés de la corbeille qu'à l'élément analysé depuis elle : le même chemin
/// pris au Bureau est un fichier comme un autre.
pub(super) fn lire(contenu: &Path) -> Option<Fiche> {
    let _com = ComSta::initialiser();
    let chemin = vers_wide(contenu.as_os_str());
    // SAFETY: COM est initialisé sur ce fil ; `chemin` est terminé par 0 et vit pendant l'appel ; les clés
    // sont des constantes.
    unsafe {
        let corbeille: IShellItem =
            SHGetKnownFolderItem(&FOLDERID_RecycleBinFolder, KNOWN_FOLDER_FLAG(0), None).ok()?;
        let element: IShellItem2 =
            SHCreateItemFromRelativeName(&corbeille, PCWSTR(chemin.as_ptr()), None).ok()?;
        let date = element.GetFileTime(&SUPPRIME_LE).ok()?;
        let dossier = PathBuf::from(prendre(element.GetString(&ORIGINE).ok()?));
        Some(Fiche {
            origine: dossier.join(nom_complet(prendre(element.GetString(&NOM).ok()?), contenu)),
            supprime_ms: millisecondes_unix(
                u64::from(date.dwHighDateTime) << 32 | u64::from(date.dwLowDateTime),
            ),
            // Sans taille, l'élément se montre et se restaure quand même.
            taille: element.GetUInt64(&TAILLE).unwrap_or(0),
        })
    }
}

/// Le nom que montre Windows, avec l'extension du `$R…` s'il la cache (`.lnk`, `.url`).
fn nom_complet(mut montre: OsString, contenu: &Path) -> OsString {
    let Some(extension) = contenu.extension() else {
        return montre;
    };
    let mut fin = OsString::from(".");
    fin.push(extension);
    let unites: Vec<u16> = montre.encode_wide().collect();
    let debut = unites.len().saturating_sub(fin.encode_wide().count());
    if !meme_chemin(OsString::from_wide(&unites[debut..]), &fin) {
        montre.push(fin);
    }
    montre
}

/// Copie une chaîne rendue par COM, puis la libère.
///
/// # Safety
/// `texte` est une chaîne terminée par 0, allouée par COM, que personne d'autre ne libère.
unsafe fn prendre(texte: PWSTR) -> OsString {
    // SAFETY: promis par l'appelant ; la copie est faite avant la libération.
    unsafe {
        let copie = OsString::from_wide(texte.as_wide());
        CoTaskMemFree(Some(texte.0.cast_const().cast()));
        copie
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l_extension_que_windows_cache_revient() {
        for (montre, contenu, attendu) in [
            ("Jeu", "$RABCDEF.lnk", "Jeu.lnk"),
            ("Jeu v1.2", "$RABCDEF.lnk", "Jeu v1.2.lnk"),
            // Elle est déjà là, ou il n'y en a pas.
            ("plage.JPG", "$RABCDEF.jpg", "plage.JPG"),
            ("Vacances", "$RABCDEF", "Vacances"),
            // Tout le nom est une extension pour Windows.
            (".config", "$RABCDEF.config", ".config"),
        ] {
            let contenu = Path::new(r"C:\$Recycle.Bin\S-1").join(contenu);
            assert_eq!(nom_complet(montre.into(), &contenu), attendu);
        }
    }
}
