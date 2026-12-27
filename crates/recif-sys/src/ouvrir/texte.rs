//! Ouvrir un fichier sans type avec l'éditeur de texte de l'utilisateur.

use std::io;
use std::path::{Path, PathBuf};

use windows::Win32::UI::Shell::{SEE_MASK_CLASSNAME, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::PCWSTR;

use super::{chemin_pour_le_shell, executer, exiger_present, ouvrir_avec_repli};
use crate::com::ComSta;
use crate::copie_ouverte::classe_du_texte;
use crate::liste::vers_wide;

/// Ouvre `chemin`, qui n'a pas de type (« Makefile », « hosts »), comme Windows ouvrirait un `.txt` ; pour le reste, comme
/// [`super::ouvrir`].
pub fn ouvrir_comme_un_texte(chemin: &Path) -> io::Result<()> {
    exiger_present(chemin)?;
    let _com = ComSta::initialiser();
    let chemin = PathBuf::from(chemin_pour_le_shell(chemin));
    let fichier = vers_wide(chemin.as_os_str());
    let dossier = chemin.parent().map(|p| vers_wide(p.as_os_str()));
    let classe = vers_wide(classe_du_texte().as_ref());
    #[cfg(any(test, feature = "garde-essais"))]
    super::garde_des_lancements(chemin.display());
    ouvrir_avec_repli(|verbe, masque| {
        if verbe.is_some() {
            return executer(&fichier, None, dossier.as_deref(), verbe, masque);
        }
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: masque | SEE_MASK_CLASSNAME,
            lpFile: PCWSTR(fichier.as_ptr()),
            lpDirectory: dossier
                .as_ref()
                .map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
            lpClass: PCWSTR(classe.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        // SAFETY: `info` est complet et ses chaînes, terminées par 0, vivent pendant l'appel.
        let issue = unsafe { ShellExecuteExW(&mut info) };
        (issue, info.hInstApp.0 as usize)
    })
}
