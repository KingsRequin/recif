//! Les objets du shell, sur un fil à part, qui n'a que ça à faire.

use std::ffi::{OsStr, OsString, c_void};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Com::{
    CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    CoAllowSetForegroundWindow, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
    IDispatch, IServiceProvider,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RegCloseKey, RegOpenKeyExW,
};
use windows::Win32::System::SystemServices::SFGAO_FOLDER;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    CSIDL_DESKTOP, ILCombine, IShellBrowser, IShellDispatch2, IShellFolderViewDual, IShellWindows,
    SEE_MASK_CLASSKEY, SEE_MASK_FLAG_NO_UI, SEE_MASK_IDLIST, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW,
    SHGetNameFromIDList, SHParseDisplayName, SIGDN, SIGDN_DESKTOPABSOLUTEPARSING,
    SIGDN_FILESYSPATH, SVGIO_BACKGROUND, SWC_DESKTOP, SWFO_NEEDDISPATCH, ShellExecuteExW,
    ShellWindows,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{BSTR, GUID, HSTRING, Interface, w};

use super::Resolu;

pub struct Com;

impl Com {
    pub fn pour_ce_fil() -> io::Result<Self> {
        // SAFETY: fil neuf, à nous ; rendu par `Drop`.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }
            .ok()
            .map_err(io::Error::from)?;
        Ok(Self)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: en paire avec `pour_ce_fil`.
        unsafe { CoUninitialize() };
    }
}

/// La liste d'identifiants d'un objet, rendue à Windows à la fin.
pub struct Objet(*mut ITEMIDLIST);

impl Objet {
    pub fn nomme(nom: &OsStr) -> io::Result<Self> {
        Self::avec_son_genre(nom).map(|(objet, _)| objet)
    }

    /// Et s'il contient des éléments.
    fn avec_son_genre(nom: &OsStr) -> io::Result<(Self, bool)> {
        let mut liste = std::ptr::null_mut();
        let mut attributs = 0;
        let voulus = SFGAO_FOLDER.0;
        // SAFETY: nom terminé par 0 ; `liste` reçoit une liste que `Drop` libère, `attributs` un nombre.
        unsafe {
            let nom = HSTRING::from(nom);
            SHParseDisplayName(&nom, None, &mut liste, voulus, Some(&mut attributs))
        }?;
        Ok((Self(liste), attributs & voulus != 0))
    }

    pub fn liste(&self) -> *const ITEMIDLIST {
        self.0
    }

    /// L'élément de ce dossier que désignent les octets d'une liste, donnés par une autre appli.
    pub fn element(&self, octets: &[u8]) -> Option<Self> {
        if !bien_formee(octets) {
            return None;
        }
        // SAFETY: deux listes vivantes, la seconde vérifiée ; celle que rend Windows est libérée par `Drop`.
        let entiere = unsafe { ILCombine(Some(self.0), Some(octets.as_ptr().cast())) };
        (!entiere.is_null()).then_some(Self(entiere))
    }

    /// Le nom d'un fichier ou d'un dossier d'un disque, sans son dossier.
    pub fn nom_seul(&self) -> Option<OsString> {
        let chemin = PathBuf::from(self.nom(SIGDN_FILESYSPATH)?);
        chemin.file_name().map(OsStr::to_owned)
    }

    fn nom(&self, sorte: SIGDN) -> Option<OsString> {
        // SAFETY: liste vivante ; le texte rendu est recopié, puis libéré comme la documentation le demande.
        unsafe {
            let texte = SHGetNameFromIDList(self.0, sorte).ok()?;
            let copie = OsString::from_wide(texte.as_wide());
            CoTaskMemFree(Some(texte.0 as *const c_void));
            Some(copie)
        }
    }
}

/// Des identifiants qui se suivent, chacun long d'au moins sa propre taille, puis un zéro, et rien après.
fn bien_formee(mut octets: &[u8]) -> bool {
    while let Some((taille, _)) = octets.split_first_chunk::<2>() {
        match u16::from_le_bytes(*taille) as usize {
            0 => return octets.len() == 2,
            taille if taille < 2 || taille > octets.len() => return false,
            taille => octets = &octets[taille..],
        }
    }
    false
}

impl Drop for Objet {
    fn drop(&mut self) {
        // SAFETY: allouée par Windows, libérée une fois.
        unsafe { CoTaskMemFree(Some(self.0 as *const c_void)) };
    }
}

pub(super) fn resoudre(nom: &OsStr) -> Option<Resolu> {
    let _com = Com::pour_ce_fil().ok()?;
    let (objet, dossier) = Objet::avec_son_genre(nom).ok()?;
    Some(Resolu {
        nom: objet.nom(SIGDN_DESKTOPABSOLUTEPARSING)?,
        chemin: objet.nom(SIGDN_FILESYSPATH).map(Into::into),
        dossier,
    })
}

struct Cle(HKEY);

impl Drop for Cle {
    fn drop(&mut self) {
        // SAFETY: ouverte ci-dessous, fermée une fois.
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

/// Le verbe « ouvrir » de la clé `Folder` de la machine : la nôtre, chez l'utilisateur, n'y est pas. L'objet se donne
/// par sa liste d'identifiants : `lpFile` ne nomme un objet du shell qu'avec `SEE_MASK_INVOKEIDLIST`, qui reprendrait
/// les verbes de l'utilisateur.
pub(super) fn par_la_cle_de_la_machine(nom: &OsStr) -> io::Result<()> {
    let _com = Com::pour_ce_fil()?;
    let objet = Objet::nomme(nom)?;
    let mut cle = HKEY::default();
    // SAFETY: chaîne terminée par 0 ; `cle` reçoit une clé que `Cle` ferme.
    unsafe {
        let chemin = w!(r"Software\Classes\Folder");
        RegOpenKeyExW(HKEY_LOCAL_MACHINE, chemin, None, KEY_READ, &mut cle).ok()?;
    }
    let cle = Cle(cle);
    let mut ordre = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_CLASSKEY | SEE_MASK_IDLIST | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("open"),
        nShow: SW_SHOWNORMAL.0,
        lpIDList: objet.0 as *mut c_void,
        hkeyClass: cle.0,
        hProcess: HANDLE::default(),
        ..Default::default()
    };
    // SAFETY: structure complète ; la liste, la clé et le verbe vivent pendant l'appel.
    unsafe { ShellExecuteExW(&mut ordre) }.map_err(io::Error::from)
}

/// Fait lancer ce programme par l'Explorateur, qui tient le Bureau : il naît comme par un double-clic, avec les droits et
/// l'environnement de la session, quelle que soit l'appli qui ouvre le dossier.
/// <https://devblogs.microsoft.com/oldnewthing/20131118-00/?p=2643>
pub(super) fn lancer_par_le_bureau(programme: &Path, argument: &str) -> io::Result<()> {
    let _com = Com::pour_ce_fil()?;
    let bureau = bureau()?;
    let dossier = programme.parent().unwrap_or(programme);
    let texte = |texte: &OsStr| BSTR::from_wide(&texte.encode_wide().collect::<Vec<_>>());
    // SAFETY: les textes vivent pendant l'appel, qui les recopie vers l'Explorateur.
    unsafe {
        // Un refus laisse la fenêtre de Récif derrière les autres.
        let _ = CoAllowSetForegroundWindow(&bureau, None);
        bureau.ShellExecute(
            &texte(programme.as_os_str()),
            &VARIANT::from(argument),
            &VARIANT::from(texte(dossier.as_os_str())),
            &VARIANT::from("open"),
            &VARIANT::from(SW_SHOWNORMAL.0),
        )?;
    }
    Ok(())
}

/// Ce que l'Explorateur sait faire depuis le Bureau, dans son processus à lui.
fn bureau() -> io::Result<IShellDispatch2> {
    /// `SID_STopLevelBrowser` (shlguid.h).
    const NAVIGATEUR: GUID = GUID::from_u128(0x4c96be40_915c_11cf_99d3_00aa004ae837);
    let mut fenetre = 0;
    // SAFETY: des lectures ; chaque valeur vit pendant l'appel, chaque objet rendu est à nous.
    unsafe {
        let fenetres: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        let bureau = fenetres.FindWindowSW(
            &VARIANT::from(CSIDL_DESKTOP as i32),
            &VARIANT::default(),
            SWC_DESKTOP,
            &mut fenetre,
            SWFO_NEEDDISPATCH,
        )?;
        let services: IServiceProvider = bureau.cast()?;
        let navigateur: IShellBrowser = services.QueryService(&NAVIGATEUR)?;
        let vue = navigateur.QueryActiveShellView()?;
        let fond: IDispatch = vue.GetItemObject(SVGIO_BACKGROUND)?;
        let dossier: IShellFolderViewDual = fond.cast()?;
        Ok(dossier.Application()?.cast()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "parle à l'Explorateur, sans rien lui faire faire"]
    fn le_bureau_repond() {
        let _com = Com::pour_ce_fil().unwrap();
        bureau().unwrap();
    }

    #[test]
    fn une_liste_mal_formee_se_refuse() {
        assert!(bien_formee(&[3, 0, 9, 0, 0]));
        assert!(bien_formee(&[0, 0]));
        for fausse in [
            &[][..],
            &[0],
            &[3, 0, 9],
            &[1, 0, 0, 0],
            &[9, 0, 9, 0, 0],
            &[0, 0, 0],
        ] {
            assert!(!bien_formee(fausse), "{fausse:?}");
        }
    }
}
