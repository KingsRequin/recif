//! Une seule écoute de Win+E par session de Windows : deux crochets ouvriraient deux fenêtres. Un mutex nommé le dit,
//! et part avec le processus qui le tient.

use std::io;
use std::os::windows::io::{FromRawHandle, OwnedHandle};

use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, GetLastError,
};
use windows::Win32::System::Threading::{CreateMutexW, OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
use windows::core::HSTRING;

use crate::erreurs::erreur_io;

pub(super) const NOM: &str = r"Local\Recif-ecoute-win-e";

pub(super) struct Seule(#[expect(dead_code, reason = "tenue ouverte")] OwnedHandle);

impl Seule {
    /// `None` si une autre écoute la tient.
    pub(super) fn prendre(nom: &str) -> io::Result<Option<Self>> {
        // SAFETY: nom valide pendant l'appel ; `GetLastError` est lu juste après, avant tout autre appel. La poignée
        // rendue n'est fermée que par `OwnedHandle`.
        let (mutex, erreur) = unsafe {
            let mutex = CreateMutexW(None, false, &HSTRING::from(nom));
            let erreur = GetLastError();
            (mutex.map(|m| OwnedHandle::from_raw_handle(m.0)), erreur)
        };
        match mutex {
            Ok(_) if erreur == ERROR_ALREADY_EXISTS => Ok(None),
            Ok(mutex) => Ok(Some(Self(mutex))),
            // Tenue par un Récif lancé en administrateur.
            Err(_) if erreur == ERROR_ACCESS_DENIED => Ok(None),
            Err(e) => Err(erreur_io(e)),
        }
    }
}

/// Vrai si une écoute tient `nom`, même hors d'atteinte.
pub(super) fn tenue(nom: &str) -> bool {
    // SAFETY: nom valide pendant l'appel ; la poignée rendue est fermée aussitôt.
    match unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &HSTRING::from(nom)) } {
        // SAFETY: la poignée ouverte à l'instant, à nous.
        Ok(mutex) => {
            drop(unsafe { OwnedHandle::from_raw_handle(mutex.0) });
            true
        }
        Err(e) => e.code() != ERROR_FILE_NOT_FOUND.to_hresult(),
    }
}
