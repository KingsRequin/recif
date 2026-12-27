//! La vraie DLL, copiée dans un dossier temporaire à côté d'une fausse porte (`examples/fausse-porte.rs`), et chargée
//! par ce seul processus, comme Windows la chargerait. Rien ne s'inscrit.

// Chaque programme d'essai n'en prend qu'une partie.
#![allow(dead_code)]

use std::ffi::{OsString, c_void};
use std::mem::transmute;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use recif_core::assistants::Assistant;
use recif_menu::classe_de;
use tempfile::TempDir;
use windows::Win32::Foundation::{FreeLibrary, HMODULE, S_OK};
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, IClassFactory,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::Shell::{
    IExplorerCommand, IShellItem, IShellItemArray, SHCreateItemFromParsingName,
    SHCreateShellItemArrayFromShellItem,
};
use windows::core::{GUID, HRESULT, HSTRING, Interface, PWSTR, s};

pub mod fenetre;

type PrendreLaClasse =
    unsafe extern "system" fn(*const GUID, *const GUID, *mut *mut c_void) -> HRESULT;
type PeutPartir = unsafe extern "system" fn() -> HRESULT;

/// La DLL que Cargo a construite pour ces essais : la dernière de ce profil. Une plus ancienne encore à jour vient du
/// même code, puisque rien n'a été refait depuis.
fn construite(profil: &Path) -> PathBuf {
    let toutes = fs::read_dir(profil.join("build").join("recif-menu")).unwrap();
    let toutes = toutes.map(|unite| unite.unwrap().path().join("out").join("recif_menu.dll"));
    let datees = toutes.filter_map(|dll| Some((fs::metadata(&dll).ok()?.modified().ok()?, dll)));
    datees.max().expect("la DLL manque").1
}

pub struct Dll {
    module: HMODULE,
    pub dossier: TempDir,
}

impl Dll {
    /// Posée avec sa porte dans un dossier au nom difficile.
    pub fn posee() -> Self {
        // SAFETY: sans pointeur ; jamais rendu, le fil de l'essai finit avec lui.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.unwrap();
        let essai = env::current_exe().unwrap();
        let mut dossiers = essai.ancestors();
        let profil = dossiers.find(|d| d.join("examples").is_dir()).unwrap();
        let fausse = profil.join("examples").join("fausse-porte.exe");
        let dossier = tempfile::Builder::new().prefix("à moi ; 100% ").tempdir();
        let dossier = dossier.unwrap();
        let dll = dossier.path().join("recif-menu-essai.dll");
        fs::copy(construite(profil), &dll).unwrap();
        fs::copy(fausse, dossier.path().join("recif-porte.exe"))
            .expect("la fausse porte manque : cargo test -p recif-menu la construit");
        // SAFETY: notre propre DLL.
        let module = unsafe { LoadLibraryW(&HSTRING::from(dll.as_path())) }.unwrap();
        Self { module, dossier }
    }

    pub fn porte(&self) -> PathBuf {
        self.dossier.path().join("recif-porte.exe")
    }

    pub fn entree(&self, assistant: Assistant) -> IExplorerCommand {
        // SAFETY: la fonction exportée a cette forme ; les pointeurs sont locaux.
        unsafe {
            let prendre = GetProcAddress(self.module, s!("DllGetClassObject")).unwrap();
            let prendre: PrendreLaClasse = transmute(prendre);
            let mut rendu = std::ptr::null_mut();
            prendre(&classe_de(assistant), &IClassFactory::IID, &mut rendu).unwrap();
            let fabrique = IClassFactory::from_raw(rendu);
            fabrique.CreateInstance(None).unwrap()
        }
    }

    pub fn peut_partir(&self) -> HRESULT {
        // SAFETY: la fonction exportée a cette forme.
        unsafe {
            let peut = GetProcAddress(self.module, s!("DllCanUnloadNow")).unwrap();
            let peut: PeutPartir = transmute(peut);
            peut()
        }
    }

    /// La ligne qu'a reçue la fausse porte, dès qu'elle l'a écrite. Le délai n'est qu'un garde-fou.
    pub fn ligne(&self) -> OsString {
        let ecrite = self.dossier.path().join("ligne");
        let limite = Instant::now() + Duration::from_secs(60);
        while !ecrite.exists() {
            assert!(Instant::now() < limite, "la porte n'a rien reçu");
            thread::sleep(Duration::from_millis(5));
        }
        let octets = fs::read(&ecrite).unwrap();
        fs::remove_file(&ecrite).unwrap();
        let (paires, _) = octets.as_chunks();
        let unites: Vec<u16> = paires.iter().map(|p| u16::from_le_bytes(*p)).collect();
        OsString::from_wide(&unites)
    }

    /// Rend la DLL, puis le dossier : rien ne les tient plus.
    pub fn enlever(self) {
        assert_eq!(self.peut_partir(), S_OK);
        // SAFETY: plus aucun objet d'elle ne vit.
        unsafe { FreeLibrary(self.module) }.unwrap();
        fs::remove_file(self.dossier.path().join("recif-menu-essai.dll")).unwrap();
        // La dernière fausse porte peut encore finir.
        let limite = Instant::now() + Duration::from_secs(60);
        while fs::remove_file(self.porte()).is_err() {
            assert!(Instant::now() < limite, "la fausse porte ne finit pas");
            thread::sleep(Duration::from_millis(5));
        }
        self.dossier.close().unwrap();
    }
}

pub fn choix(dossier: &Path) -> IShellItemArray {
    // SAFETY: chaîne terminée par 0, puis un objet valide.
    unsafe {
        let element: IShellItem =
            SHCreateItemFromParsingName(&HSTRING::from(dossier), None).unwrap();
        SHCreateShellItemArrayFromShellItem(&element).unwrap()
    }
}

/// Le texte rendu, puis libéré comme le fait Windows.
pub fn texte(rendu: PWSTR) -> OsString {
    // SAFETY: chaîne de `CoTaskMemAlloc`, à nous.
    unsafe {
        let texte = OsString::from_wide(rendu.as_wide());
        CoTaskMemFree(Some(rendu.as_ptr().cast()));
        texte
    }
}
