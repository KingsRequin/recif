//! « Montré » : la porte crée un événement, le nomme dans sa demande, et attend que l'instance le lève une fois la
//! fenêtre montrée. Il meurt avec la porte : l'instance qui ne le trouve plus sait que personne n'attend.

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::process;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::{
    CreateEventW, EVENT_MODIFY_STATE, OpenEventW, SetEvent, WaitForSingleObject,
};
use windows::core::HSTRING;

use crate::erreurs::erreur_io;

/// Ce par quoi commencent nos noms : une demande n'en lève aucun autre.
const PREFIXE: &str = r"Local\Recif-montre-";

/// Des millisecondes, les mêmes pour tous les processus.
pub fn horloge() -> u64 {
    // SAFETY: aucun argument.
    unsafe { GetTickCount64() }
}

pub struct Signal {
    evenement: OwnedHandle,
    nom: String,
}

impl Signal {
    pub fn nouveau() -> io::Result<Self> {
        static NES: AtomicU32 = AtomicU32::new(0);
        let rang = NES.fetch_add(1, Ordering::Relaxed);
        let nom = format!("{PREFIXE}{}-{}-{rang}", process::id(), horloge());
        // SAFETY: nom valide pendant l'appel ; la poignée rendue n'est fermée que par `OwnedHandle`.
        let evenement = unsafe {
            let poignee = CreateEventW(None, true, false, &HSTRING::from(&nom));
            OwnedHandle::from_raw_handle(poignee.map_err(erreur_io)?.0)
        };
        Ok(Self { evenement, nom })
    }

    pub fn nom(&self) -> &str {
        &self.nom
    }

    /// Vrai s'il se lève avant `delai`.
    pub fn attendre(&self, delai: Duration) -> bool {
        let ms = u32::try_from(delai.as_millis()).unwrap_or(u32::MAX - 1);
        // SAFETY: notre poignée, ouverte.
        unsafe { WaitForSingleObject(HANDLE(self.evenement.as_raw_handle()), ms) == WAIT_OBJECT_0 }
    }
}

/// Le signal d'une porte, vu de l'instance.
#[derive(Debug)]
pub struct Attendu(OwnedHandle);

impl Attendu {
    /// `None` si la porte n'attend plus, ou si ce nom n'est pas celui d'un signal.
    pub fn ouvrir(nom: &str) -> Option<Self> {
        nom.strip_prefix(PREFIXE)?;
        // SAFETY: nom valide pendant l'appel ; la poignée rendue n'est fermée que par `OwnedHandle`.
        unsafe {
            let poignee = OpenEventW(EVENT_MODIFY_STATE, false, &HSTRING::from(nom)).ok()?;
            Some(Self(OwnedHandle::from_raw_handle(poignee.0)))
        }
    }

    pub fn lever(self) {
        // SAFETY: notre poignée, ouverte avec ce droit. La porte partie, il ne sert à personne.
        let _ = unsafe { SetEvent(HANDLE(self.0.as_raw_handle())) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_signal_leve_se_voit_et_meurt_avec_la_porte() {
        let signal = Signal::nouveau().unwrap();
        assert!(!signal.attendre(Duration::ZERO));
        Attendu::ouvrir(signal.nom()).unwrap().lever();
        assert!(signal.attendre(Duration::ZERO));
        let nom = signal.nom().to_owned();
        drop(signal);
        assert!(Attendu::ouvrir(&nom).is_none());
    }

    #[test]
    fn aucun_autre_evenement_ne_se_leve() {
        let nom = format!(r"Local\autre-{}", process::id());
        // SAFETY: nom valide pendant l'appel ; poignée fermée par `OwnedHandle`.
        let _autre = unsafe {
            let poignee = CreateEventW(None, true, false, &HSTRING::from(&nom)).unwrap();
            OwnedHandle::from_raw_handle(poignee.0)
        };
        assert!(Attendu::ouvrir(&nom).is_none());
    }
}
