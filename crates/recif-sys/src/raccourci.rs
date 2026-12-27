//! Créer un raccourci (`.lnk`), pour le menu Démarrer.

use std::io;
use std::path::Path;

use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{HSTRING, Interface};

use crate::com::ComSta;

/// Écrit `lien` vers ce `programme`, lancé dans son dossier. Remplace celui qui y est.
pub fn creer(lien: &Path, programme: &Path, description: &str) -> io::Result<()> {
    let _com = ComSta::initialiser();
    let dossier = programme.parent().unwrap_or(programme);
    // SAFETY: CLSID et contexte constants, interfaces comptées par COM ; chaque chaîne vit pendant son appel.
    unsafe {
        let neuf: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        neuf.SetPath(&HSTRING::from(programme))?;
        neuf.SetWorkingDirectory(&HSTRING::from(dossier))?;
        neuf.SetDescription(&HSTRING::from(description))?;
        neuf.cast::<IPersistFile>()?
            .Save(&HSTRING::from(lien), true)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use windows::Win32::System::Com::STGM_READ;

    use super::*;

    #[test]
    fn un_raccourci_se_relit() {
        let racine = tempfile::tempdir().unwrap();
        let (lien, programme) = (racine.path().join("Récif.lnk"), racine.path().join("é.exe"));
        std::fs::write(&programme, "").unwrap();
        creer(&lien, Path::new(r"C:\ancien.exe"), "").unwrap();
        creer(&lien, &programme, "Récif").unwrap();
        let _com = ComSta::initialiser();
        let texte = |tampon: &[u16]| {
            let fin = tampon.iter().position(|&u| u == 0).unwrap();
            String::from_utf16(&tampon[..fin]).unwrap()
        };
        let (mut vise, mut dossier, mut description) = ([0; 1024], [0; 1024], [0; 1024]);
        // SAFETY: comme dans `creer` ; les tampons vivent pendant leur appel.
        unsafe {
            let relu: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            let fichier = relu.cast::<IPersistFile>().unwrap();
            fichier.Load(&HSTRING::from(&*lien), STGM_READ).unwrap();
            relu.GetPath(&mut vise, std::ptr::null_mut(), 0).unwrap();
            relu.GetWorkingDirectory(&mut dossier).unwrap();
            relu.GetDescription(&mut description).unwrap();
        }
        assert!(texte(&vise).ends_with("é.exe"));
        assert_eq!(texte(&dossier), racine.path().to_str().unwrap());
        assert_eq!(texte(&description), "Récif");
    }
}
