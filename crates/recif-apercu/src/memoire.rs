//! La mémoire privée de Récif, vue par les lecteurs.

use windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::Threading::GetCurrentProcess;

/// La mémoire privée du processus, maintenant et au plus haut, en octets.
pub(crate) fn du_processus() -> windows::core::Result<(u64, u64)> {
    let mut c = PROCESS_MEMORY_COUNTERS_EX {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    // SAFETY: le pseudo-handle du processus courant ; la structure locale est complète et sa
    // taille est donnée.
    unsafe {
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            (&mut c as *mut PROCESS_MEMORY_COUNTERS_EX).cast::<PROCESS_MEMORY_COUNTERS>(),
            c.cb,
        )
    }?;
    Ok((c.PrivateUsage as u64, c.PeakPagefileUsage as u64))
}
