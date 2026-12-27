//! La porte posée à côté de la DLL, et son lancement.

use std::ffi::{OsStr, OsString};
use std::iter::once;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;

use recif_core::assistants::Assistant;
use recif_lien::assistants;
use recif_lien::cles::PORTE;
use windows::Win32::Foundation::{CloseHandle, E_FAIL, HMODULE};
use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    GetModuleFileNameW, GetModuleHandleExW,
};
use windows::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT,
    InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
    PROC_THREAD_ATTRIBUTE_DESKTOP_APP_POLICY, PROCESS_INFORMATION, STARTUPINFOEXW, STARTUPINFOW,
    UpdateProcThreadAttribute,
};
use windows::Win32::System::WindowsProgramming::PROCESS_CREATION_DESKTOP_APP_BREAKAWAY_ENABLE_PROCESS_TREE;
use windows::core::{Error, HSTRING, PCWSTR, PWSTR, Result};

/// Le chemin de la porte, dans le dossier de cette DLL. Windows le garde en mémoire : rien ne se lit au disque.
pub fn chemin() -> Result<PathBuf> {
    let ici = PCWSTR(chemin as *const () as *const u16);
    let mut module = HMODULE::default();
    // SAFETY: avec ce drapeau, l'adresse est celle d'une fonction de la DLL, pas une chaîne ; `module` est une sortie
    // locale, dont le compte ne bouge pas.
    unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            ici,
            &mut module,
        )
    }?;
    let mut nom = vec![0; 260];
    loop {
        // SAFETY: tampon local, passé avec sa longueur.
        match unsafe { GetModuleFileNameW(Some(module), &mut nom) } as usize {
            0 => return Err(Error::from_thread()),
            // Coupé : le plus long chemin de Windows tient dans 32 768 unités.
            n if n == nom.len() && n < 32_768 => nom.resize(n * 2, 0),
            n => {
                let dll = PathBuf::from(OsString::from_wide(&nom[..n]));
                return Ok(dll.with_file_name(PORTE));
            }
        }
    }
}

/// Lance la porte pour cet assistant, sur ce dossier, sans l'attendre ni rien lui léguer. Elle seule dit ses échecs.
pub fn lancer(assistant: Assistant, dossier: &OsStr) -> Result<()> {
    let porte = chemin()?;
    let commande = assistants::commande(assistant, &porte, dossier);
    let mut ligne: Vec<u16> = commande.encode_wide().chain(once(0)).collect();
    // Un zéro au milieu couperait la ligne, donc le dossier.
    if ligne[..ligne.len() - 1].contains(&0) {
        return Err(E_FAIL.into());
    }
    // Ce que la porte lance sort du paquet, s'il nous abrite : le retirer ne doit pas fermer une session ouverte par ici.
    let hors_du_paquet = PROCESS_CREATION_DESKTOP_APP_BREAKAWAY_ENABLE_PROCESS_TREE;
    let mut taille = 0;
    // SAFETY: sans liste, l'appel ne fait que rendre la taille, avec une erreur prévue.
    let _ = unsafe { InitializeProcThreadAttributeList(None, 1, None, &mut taille) };
    let mut place = vec![0_usize; taille.div_ceil(size_of::<usize>())];
    let attributs = LPPROC_THREAD_ATTRIBUTE_LIST(place.as_mut_ptr().cast());
    let demarrage = STARTUPINFOEXW {
        StartupInfo: STARTUPINFOW {
            cb: size_of::<STARTUPINFOEXW>() as u32,
            ..Default::default()
        },
        lpAttributeList: attributs,
    };
    let mut processus = PROCESS_INFORMATION::default();
    // SAFETY: chaînes terminées par 0, vivantes pendant l'appel, la ligne modifiable ; la liste a la taille demandée, et
    // vit comme sa valeur jusqu'à `Delete` ; `processus` reçoit deux poignées à nous, fermées une seule fois.
    unsafe {
        InitializeProcThreadAttributeList(Some(attributs), 1, None, &mut taille)?;
        let lance = UpdateProcThreadAttribute(
            attributs,
            0,
            PROC_THREAD_ATTRIBUTE_DESKTOP_APP_POLICY as usize,
            Some((&raw const hors_du_paquet).cast()),
            size_of_val(&hors_du_paquet),
            None,
            None,
        )
        .and_then(|()| {
            CreateProcessW(
                &HSTRING::from(porte.as_os_str()),
                Some(PWSTR(ligne.as_mut_ptr())),
                None,
                None,
                false,
                EXTENDED_STARTUPINFO_PRESENT,
                None,
                None,
                &demarrage.StartupInfo,
                &mut processus,
            )
        });
        DeleteProcThreadAttributeList(attributs);
        lance?;
        let _ = CloseHandle(processus.hThread);
        let _ = CloseHandle(processus.hProcess);
    }
    Ok(())
}
