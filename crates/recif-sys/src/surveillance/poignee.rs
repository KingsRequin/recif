//! Une poignée de Windows et un événement, fermés à leur destruction.

use std::io;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Threading::CreateEventW;
use windows::core::PCWSTR;

use crate::erreurs::erreur_io;

/// Poignée Windows fermée à la destruction.
pub(super) struct Poignee(pub(super) HANDLE);

// SAFETY: une poignée de noyau n'est pas liée au fil qui l'a ouverte, et les seuls usages
// partagés (signaler et attendre l'événement d'arrêt) sont sûrs entre fils pour Windows.
unsafe impl Send for Poignee {}
// SAFETY: voir ci-dessus.
unsafe impl Sync for Poignee {}

impl Drop for Poignee {
    fn drop(&mut self) {
        // SAFETY: la poignée est valide et n'est fermée qu'ici.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// Événement non signalé au départ, à réinitialisation manuelle ou automatique.
pub(super) fn nouvel_evenement(manuel: bool) -> io::Result<Poignee> {
    // SAFETY: ni attributs de sécurité ni nom ; la poignée rendue est gardée par `Poignee`.
    let evenement = unsafe { CreateEventW(None, manuel, false, PCWSTR::null()) };
    Ok(Poignee(evenement.map_err(erreur_io)?))
}
