//! Un essai sur un bureau de Windows à lui. Le shell y ouvre ses fenêtres sans que rien ne paraisse, ni ne prenne
//! le premier plan : ce que `FOF_NO_UI` évite aux opérations de Récif, un dépôt fait par le shell ne l'offre pas.
//! Le bureau vaut pour un processus entier (R945) : l'essai se relance donc lui-même, seul.

use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use windows::Win32::Foundation::{CloseHandle, GENERIC_ALL, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, CreateDesktopW, DESKTOP_CONTROL_FLAGS, GetThreadDesktop,
    GetUserObjectInformationW, UOI_NAME,
};
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CreateProcessW, GetCurrentThreadId, GetExitCodeProcess, PROCESS_INFORMATION,
    STARTUPINFOW, TerminateProcess, WaitForSingleObject,
};
use windows::core::{PCWSTR, PWSTR};

use crate::incidents::message_de_panique;

/// Ce que l'essai relancé écrit quand il a eu lieu, jusqu'au bout.
const PASSE: &str = "passé";
const PREFIXE: &str = "recif-essai-bureau-";
/// Contre un blocage seulement, celui d'une question de Windows que personne ne voit. L'essai arrêté ne range
/// rien derrière lui : il ne jette jamais dans la vraie corbeille.
const GARDE_FOU: u32 = 300_000;

/// Le bureau de ce fil.
fn nom_du_bureau() -> String {
    let mut nom = [0u16; 128];
    // SAFETY: le bureau d'un fil ne se ferme pas ; le tampon est donné avec sa taille en octets.
    unsafe {
        let bureau = GetThreadDesktop(GetCurrentThreadId()).unwrap();
        let taille = size_of_val(&nom) as u32;
        GetUserObjectInformationW(
            HANDLE(bureau.0),
            UOI_NAME,
            Some(nom.as_mut_ptr().cast()),
            taille,
            None,
        )
        .unwrap();
    }
    let fin = nom.iter().position(|&u| u == 0).unwrap();
    String::from_utf16_lossy(&nom[..fin])
}

/// Mène `essai`, dont `nom` est le nom entier pour `cargo test`, sur un bureau à part.
pub(super) fn sur_un_bureau_a_part(nom: &str, essai: impl FnOnce()) {
    let ici = nom_du_bureau();
    let rapport = |bureau: &str| std::env::temp_dir().join(format!("{bureau}.txt"));
    if ici.starts_with(PREFIXE) {
        // Relancé : l'autre processus lit que l'essai a eu lieu, ou pourquoi il a échoué.
        let issue = catch_unwind(AssertUnwindSafe(essai));
        let dit = match &issue {
            Ok(()) => PASSE.to_owned(),
            Err(panique) => message_de_panique(&**panique).to_owned(),
        };
        std::fs::write(rapport(&ici), dit).unwrap();
        if let Err(panique) = issue {
            resume_unwind(panique);
        }
        return;
    }
    let bureau = format!("{PREFIXE}{}-{}", std::process::id(), nom.len());
    let large = |texte: &str| -> Vec<u16> { texte.encode_utf16().chain([0]).collect() };
    let mut nom_large = large(&bureau);
    let exe = std::env::current_exe().unwrap();
    let mut ligne = large(&format!("\"{}\" {nom} --exact", exe.display()));
    let depart = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        lpDesktop: PWSTR(nom_large.as_mut_ptr()),
        ..Default::default()
    };
    let mut lance = PROCESS_INFORMATION::default();
    let mut code = u32::MAX;
    // SAFETY: chaînes terminées par 0, vivantes pendant les appels ; chaque poignée se ferme une fois, le bureau
    // après la fin du processus qui s'en sert.
    unsafe {
        let tenu = CreateDesktopW(
            PCWSTR(nom_large.as_ptr()),
            None,
            None,
            DESKTOP_CONTROL_FLAGS(0),
            GENERIC_ALL.0,
            None,
        )
        .unwrap();
        CreateProcessW(
            None,
            Some(PWSTR(ligne.as_mut_ptr())),
            None,
            None,
            false,
            CREATE_NO_WINDOW,
            None,
            None,
            &depart,
            &mut lance,
        )
        .unwrap();
        if WaitForSingleObject(lance.hProcess, GARDE_FOU) == WAIT_OBJECT_0 {
            GetExitCodeProcess(lance.hProcess, &mut code).unwrap();
        } else {
            TerminateProcess(lance.hProcess, 1).unwrap();
        }
        CloseHandle(lance.hThread).unwrap();
        CloseHandle(lance.hProcess).unwrap();
        CloseDesktop(tenu).unwrap();
    }
    let rapport = rapport(&bureau);
    let dit = std::fs::read_to_string(&rapport).unwrap_or_default();
    let _ = std::fs::remove_file(&rapport);
    // Sans aucun essai de ce nom, `cargo test` sort en vert.
    assert!(code == 0 && dit == PASSE, "{nom}, code {code} : {dit}");
}
