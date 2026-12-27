//! L'Explorateur de Windows, à la place de Récif, sans repasser par les clés que Récif a pu poser chez l'utilisateur :
//! elles nous renverraient la demande.

use std::ffi::{OsString, c_void};
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::process::Command;

use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RegCloseKey, RegOpenKeyExW,
};
use windows::Win32::System::SystemInformation::GetWindowsDirectoryW;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    SEE_MASK_CLASSKEY, SEE_MASK_FLAG_NO_UI, SEE_MASK_IDLIST, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW,
    SHParseDisplayName, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::w;

use crate::com::ComSta;
use crate::erreurs::erreur_io;

/// Ouvre une fenêtre de l'Explorateur sur « Ce PC » : par la clé de la machine, sinon par `explorer.exe` (R1602). Peut
/// durer : jamais sur le fil de l'interface.
pub fn ouvrir() -> io::Result<()> {
    #[cfg(any(test, feature = "garde-essais"))]
    crate::ouvrir::garde_des_lancements("l'Explorateur");
    par_la_cle_de_la_machine().or_else(|_| {
        // Son chemin entier : jamais un « explorer.exe » du dossier courant.
        let explorateur = dossier_de_windows()?.join("explorer.exe");
        Command::new(explorateur).spawn().map(drop)
    })
}

/// La liste d'identifiants d'un objet du shell.
struct Objet(*mut ITEMIDLIST);

impl Drop for Objet {
    fn drop(&mut self) {
        // SAFETY: allouée par Windows, libérée une fois.
        unsafe { CoTaskMemFree(Some(self.0 as *const c_void)) };
    }
}

struct Cle(HKEY);

impl Drop for Cle {
    fn drop(&mut self) {
        // SAFETY: ouverte ci-dessous, fermée une fois.
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

/// Le verbe « ouvrir » de la clé `Folder` de la machine : la nôtre, chez l'utilisateur, n'y est pas.
fn par_la_cle_de_la_machine() -> io::Result<()> {
    let _com = ComSta::initialiser();
    let mut liste = std::ptr::null_mut();
    // SAFETY: chaîne statique ; `liste` reçoit une liste que `Objet` libère.
    unsafe { SHParseDisplayName(w!("shell:MyComputerFolder"), None, &mut liste, 0, None) }
        .map_err(erreur_io)?;
    let objet = Objet(liste);
    let mut cle = HKEY::default();
    // SAFETY: chaîne statique ; `cle` reçoit une clé que `Cle` ferme.
    unsafe {
        let chemin = w!(r"Software\Classes\Folder");
        RegOpenKeyExW(HKEY_LOCAL_MACHINE, chemin, None, KEY_READ, &mut cle).ok()
    }
    .map_err(erreur_io)?;
    let cle = Cle(cle);
    let mut ordre = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_CLASSKEY | SEE_MASK_IDLIST | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("open"),
        nShow: SW_SHOWNORMAL.0,
        lpIDList: objet.0 as *mut c_void,
        hkeyClass: cle.0,
        ..Default::default()
    };
    // SAFETY: structure complète ; la liste, la clé et le verbe vivent pendant l'appel.
    unsafe { ShellExecuteExW(&mut ordre) }.map_err(erreur_io)
}

fn dossier_de_windows() -> io::Result<PathBuf> {
    let mut chemin = [0; 260];
    // SAFETY: tampon local, passé avec sa longueur.
    match unsafe { GetWindowsDirectoryW(Some(&mut chemin)) } as usize {
        n if n > 0 && n < chemin.len() => Ok(OsString::from_wide(&chemin[..n]).into()),
        _ => Err(io::Error::last_os_error()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[should_panic(expected = "garde-fou des lancements")]
    fn un_essai_n_ouvre_pas_l_explorateur() {
        let _ = ouvrir();
    }

    #[test]
    fn l_explorateur_a_un_chemin_entier() {
        assert!(
            dossier_de_windows()
                .unwrap()
                .join("explorer.exe")
                .is_absolute()
        );
    }
}
