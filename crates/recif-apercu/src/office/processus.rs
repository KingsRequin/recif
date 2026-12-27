//! Les processus de Windows : ceux qui tournent, leur naissance, et de quoi attendre leur fin.

use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    PROCESS_TERMINATE, WaitForSingleObject,
};

/// Un processus ouvert.
pub(super) struct Ouvert(HANDLE);

// SAFETY: une poignée de processus sert depuis tous les fils.
unsafe impl Send for Ouvert {}

impl Drop for Ouvert {
    fn drop(&mut self) {
        // SAFETY: notre poignée, fermée une fois.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

impl Ouvert {
    pub fn poignee(&self) -> HANDLE {
        self.0
    }

    pub fn nouveau(pid: u32) -> Option<Self> {
        let droits = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE;
        // SAFETY: sans pointeur ; la poignée est à nous.
        unsafe { OpenProcess(droits, false, pid) }.ok().map(Self)
    }

    pub fn naissance(&self) -> Option<u64> {
        let mut heures = [FILETIME::default(); 4];
        let [ne, fini, noyau, utilisateur] = &mut heures;
        // SAFETY: quatre sorties locales.
        unsafe { GetProcessTimes(self.0, ne, fini, noyau, utilisateur) }.ok()?;
        Some(en_nombre(heures[0]))
    }

    pub fn attendre(&self, delai: Duration) -> bool {
        // SAFETY: notre poignée, vivante.
        unsafe { WaitForSingleObject(self.0, delai.as_millis() as u32) }.0 == 0
    }
}

fn en_nombre(heure: FILETIME) -> u64 {
    (u64::from(heure.dwHighDateTime) << 32) | u64::from(heure.dwLowDateTime)
}

/// L'heure de Windows, comparable à la naissance d'un processus.
pub(super) fn maintenant() -> u64 {
    // SAFETY: sans pointeur.
    en_nombre(unsafe { GetSystemTimeAsFileTime() })
}

pub(super) struct ProcessusVu {
    pub pid: u32,
    pub parent: u32,
    pub nom: String,
}

/// Les processus de la machine, leurs noms en minuscules.
pub(super) fn processus() -> Vec<ProcessusVu> {
    // SAFETY: sans pointeur ; la poignée est à nous.
    let Ok(cliche) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return Vec::new();
    };
    let cliche = Ouvert(cliche);
    let mut vu = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut tous = Vec::new();
    // SAFETY: structure locale, de la taille annoncée.
    let mut suite = unsafe { Process32FirstW(cliche.0, &mut vu) };
    while suite.is_ok() {
        let fin = vu.szExeFile.iter().position(|&c| c == 0);
        let nom = String::from_utf16_lossy(&vu.szExeFile[..fin.unwrap_or(vu.szExeFile.len())]);
        tous.push(ProcessusVu {
            pid: vu.th32ProcessID,
            parent: vu.th32ParentProcessID,
            nom: nom.to_lowercase(),
        });
        // SAFETY: comme au-dessus.
        suite = unsafe { Process32NextW(cliche.0, &mut vu) };
    }
    tous
}
