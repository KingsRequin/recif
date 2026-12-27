//! D'où vient l'icône d'un raccourci, pour ne pas la demander à un fichier resté dans le nuage :
//! sa cible, ou le fichier d'icône qu'il nomme.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Component, Path, PathBuf, Prefix};

use windows::Win32::Storage::FileSystem::GetDriveTypeW;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READ,
};
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{HSTRING, Interface};

use recif_core::entree::attr;

use crate::liste::attributs_du_chemin;

/// La place laissée à un chemin, en unités UTF-16.
const CHEMIN_MAX: usize = 32_768;
/// `DRIVE_REMOTE` (winbase.h).
const DISQUE_RESEAU: u32 = 4;

/// Vrai si `chemin` est un raccourci dont l'icône vient d'un fichier du nuage : la dessiner le
/// téléchargerait (R396). Appelé sur un fil entré dans COM ; ne résout rien.
pub(super) fn icone_dans_le_nuage(chemin: &Path) -> bool {
    let raccourci = chemin
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("lnk"));
    raccourci
        && source_de_l_icone(chemin)
            .ok()
            .filter(|source| est_sur_un_disque_local(source))
            .and_then(|source| attributs_du_chemin(source.as_os_str()))
            .is_some_and(attr::dans_le_nuage)
}

fn source_de_l_icone(chemin: &Path) -> windows::core::Result<PathBuf> {
    // SAFETY: CLSID et contexte constants, interfaces comptées par COM ; chaque chaîne et chaque
    // tampon vit pendant son appel.
    unsafe {
        let lien: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        lien.cast::<IPersistFile>()?
            .Load(&HSTRING::from(chemin.as_os_str()), STGM_READ)?;
        let mut tampon = vec![0u16; CHEMIN_MAX];
        let mut rang = 0;
        lien.GetIconLocation(&mut tampon, &mut rang)?;
        if tampon[0] == 0 {
            lien.GetPath(&mut tampon, std::ptr::null_mut(), 0)?;
        } else {
            // Un fichier d'icône s'écrit souvent « %SystemRoot%\… ».
            let ecrit = HSTRING::from_wide(jusqu_au_zero(&tampon));
            ExpandEnvironmentStringsW(&ecrit, Some(&mut tampon));
        }
        Ok(OsString::from_wide(jusqu_au_zero(&tampon)).into())
    }
}

fn jusqu_au_zero(tampon: &[u16]) -> &[u16] {
    let fin = tampon.iter().position(|&u| u == 0).unwrap_or(tampon.len());
    &tampon[..fin]
}

/// Un nuage garde ses fichiers sur un disque d'ici : ailleurs, lire les attributs ne dirait rien
/// et attendrait un réseau absent.
fn est_sur_un_disque_local(chemin: &Path) -> bool {
    let Some(Component::Prefix(prefixe)) = chemin.components().next() else {
        return false;
    };
    let Prefix::Disk(lettre) = prefixe.kind() else {
        return false;
    };
    let racine = HSTRING::from(format!("{}:\\", char::from(lettre)));
    // SAFETY: racine en UTF-16 terminée, vivante pendant l'appel.
    unsafe { GetDriveTypeW(&racine) != DISQUE_RESEAU }
}
