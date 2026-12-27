//! La racine d'essai du vrai registre, pour les seuls essais lancés à la main.

use std::process;
use std::sync::{Mutex, MutexGuard, PoisonError};

use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RegDeleteKeyExW, RegDeleteTreeW};
use windows::core::HSTRING;

use crate::registre::{ESSAIS, RegistreDeWindows};

/// Un essai à la fois : ceux d'un processus partagent sa racine.
static SEUL: Mutex<()> = Mutex::new(());

/// Celle de ce processus, retirée avec ce qu'elle porte quand l'essai finit, même en échec.
pub struct RacineDEssai(
    pub RegistreDeWindows,
    #[expect(dead_code, reason = "tenue jusqu'à la fin de l'essai")] MutexGuard<'static, ()>,
);

impl RacineDEssai {
    pub fn nouvelle() -> Self {
        let seul = SEUL.lock().unwrap_or_else(PoisonError::into_inner);
        Self(RegistreDeWindows::d_essai(process::id()), seul)
    }
}

impl Drop for RacineDEssai {
    fn drop(&mut self) {
        let ici = HSTRING::from(format!(r"{ESSAIS}\{}", process::id()));
        // SAFETY: chaînes terminées par 0. La seule racine de ce processus, puis celle des essais, que Windows
        // garde si une autre y est.
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &ici);
            let _ = RegDeleteKeyExW(HKEY_CURRENT_USER, &HSTRING::from(ESSAIS), 0, None);
        }
    }
}
