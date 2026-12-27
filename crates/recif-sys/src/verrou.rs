//! Un travail qu'un seul processus fait à la fois, dans cette session de Windows. Le suivant attend son tour, un temps donné ;
//! Windows rend celui d'un processus mort.

use std::io;
use std::time::Duration;

use windows::Win32::Foundation::{
    CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows::core::HSTRING;

use crate::erreurs::erreur_io;

/// Rendu avec cette garde, sur le fil qui l'a pris.
pub struct Verrou(HANDLE);

impl Verrou {
    /// En erreur (`TimedOut`) si un autre le tient encore au bout de `limite`.
    pub fn prendre(nom: &str, limite: Duration) -> io::Result<Self> {
        // Un point : aucune instance de Récif (`Recif-<nom>`) ne porte ce nom.
        let nom = HSTRING::from(format!(r"Local\Recif.{nom}"));
        // SAFETY: nom vivant pendant l'appel, attributs par défaut.
        let mutex = unsafe { CreateMutexW(None, false, &nom) }.map_err(erreur_io)?;
        // Jamais `INFINITE`.
        let limite = u32::try_from(limite.as_millis()).unwrap_or(u32::MAX - 1);
        // SAFETY: mutex ouvert à l'instant.
        let echec = match unsafe { WaitForSingleObject(mutex, limite) } {
            WAIT_OBJECT_0 | WAIT_ABANDONED => return Ok(Self(mutex)),
            WAIT_TIMEOUT => {
                io::Error::new(io::ErrorKind::TimedOut, "un autre Récif y travaille encore")
            }
            _ => io::Error::last_os_error(),
        };
        // SAFETY: ouvert ici, fermé une fois ; il n'est pas pris.
        let _ = unsafe { CloseHandle(mutex) };
        Err(echec)
    }
}

impl Drop for Verrou {
    fn drop(&mut self) {
        // SAFETY: pris par ce fil (un `HANDLE` ne change pas de fil), fermé une fois.
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::process;
    use std::thread;

    use super::*;

    #[test]
    fn un_seul_a_la_fois_et_l_attente_a_une_limite() {
        let nom = format!("essai-{}", process::id());
        let tenu = Verrou::prendre(&nom, Duration::ZERO).unwrap();
        let ailleurs = |limite| {
            let nom = nom.clone();
            let autre = thread::spawn(move || Verrou::prendre(&nom, limite).map(drop));
            autre.join().unwrap()
        };
        let echec = ailleurs(Duration::from_millis(20)).unwrap_err();
        assert_eq!(echec.kind(), io::ErrorKind::TimedOut);
        drop(tenu);
        ailleurs(Duration::from_secs(5)).unwrap();
        // Mort sans le rendre : Windows le donne au suivant.
        let oublieux = nom.clone();
        thread::spawn(move || {
            std::mem::forget(Verrou::prendre(&oublieux, Duration::ZERO).unwrap())
        })
        .join()
        .unwrap();
        ailleurs(Duration::from_secs(5)).unwrap();
    }
}
