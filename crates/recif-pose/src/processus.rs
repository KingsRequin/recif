//! Lancer un programme sans rien lui laisser de nous, et le suivre. Un Récif qui hériterait des tubes de son veilleur garderait
//! ouvert celui d'un script qui lit sa sortie.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::Path;
use std::time::Duration;

use recif_sys::copie_ouverte::ouverture_de_session;
use recif_sys::instance::naissance_du_processus;
use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{
    CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DETACHED_PROCESS, GetExitCodeProcess,
    PROCESS_INFORMATION, STARTUPINFOW, TerminateProcess, WaitForSingleObject,
};
use windows::core::{PCWSTR, PWSTR};

use crate::disque::large;

/// Un processus, reconnu même si son numéro est repris par un autre.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Processus {
    pub numero: u32,
    /// L'heure de sa naissance (`FILETIME`).
    pub ne: u64,
}

impl Processus {
    pub fn courant() -> Self {
        let numero = std::process::id();
        let ne = naissance_du_processus(numero).unwrap_or(0);
        Self { numero, ne }
    }

    pub fn vit(self) -> bool {
        naissance_du_processus(self.numero) == Some(self.ne)
    }

    /// Né depuis que cette session de Windows est ouverte. Mort, un autre ne dit rien de lui : sa session s'est fermée, ou
    /// le courant s'est coupé.
    pub fn est_de_cette_session(self) -> bool {
        // De 1601 à 1970.
        const EPOQUE: u64 = 11_644_473_600;
        let ne = (self.ne / 10_000_000).saturating_sub(EPOQUE);
        ouverture_de_session().is_none_or(|ouverte| i64::try_from(ne).is_ok_and(|ne| ne >= ouverte))
    }
}

/// Un programme qu'on a lancé.
pub struct Enfant {
    poignee: HANDLE,
    pub qui: Processus,
}

impl Enfant {
    /// `arguments` : des mots sans espace ni guillemet. `marque` s'ajoute à son environnement.
    pub fn lancer(exe: &Path, arguments: &str, marque: (&str, &str)) -> io::Result<Self> {
        let programme = large(exe.as_os_str());
        let mut ligne = large(OsStr::new(&format!("\"{}\" {arguments}", exe.display())));
        let dossier = exe.parent().map(|dossier| large(dossier.as_os_str()));
        let environnement = environnement(marque);
        let demarrage = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            ..Default::default()
        };
        let mut ne = PROCESS_INFORMATION::default();
        // SAFETY: textes finis par un zéro, environnement fini par deux, structures locales, tous vivants pendant l'appel ;
        // aucune poignée ne s'hérite.
        unsafe {
            CreateProcessW(
                PCWSTR(programme.as_ptr()),
                Some(PWSTR(ligne.as_mut_ptr())),
                None,
                None,
                false,
                DETACHED_PROCESS | CREATE_UNICODE_ENVIRONMENT,
                Some(environnement.as_ptr().cast()),
                dossier
                    .as_ref()
                    .map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
                &demarrage,
                &mut ne,
            )
        }
        .map_err(|_| io::Error::last_os_error())?;
        // SAFETY: rendue par l'appel, fermée une fois ; elle ne sert pas.
        let _ = unsafe { CloseHandle(ne.hThread) };
        let numero = ne.dwProcessId;
        let naissance = naissance_du_processus(numero).unwrap_or(0);
        Ok(Self {
            poignee: ne.hProcess,
            qui: Processus {
                numero,
                ne: naissance,
            },
        })
    }

    /// Son code de sortie, s'il finit avant `limite`.
    pub fn fini(&self, limite: Duration) -> Option<u32> {
        let ms = u32::try_from(limite.as_millis()).unwrap_or(u32::MAX - 1);
        // SAFETY: poignée ouverte jusqu'au `Drop`.
        if unsafe { WaitForSingleObject(self.poignee, ms) } != WAIT_OBJECT_0 {
            return None;
        }
        let mut code = 0;
        // SAFETY: de même, sortie locale.
        unsafe { GetExitCodeProcess(self.poignee, &mut code) }.ok()?;
        Some(code)
    }

    pub fn tuer(&self) {
        // SAFETY: poignée d'un processus que nous avons lancé.
        let _ = unsafe { TerminateProcess(self.poignee, 1) };
        let _ = self.fini(Duration::from_secs(5));
    }
}

impl Drop for Enfant {
    fn drop(&mut self) {
        // SAFETY: ouverte par `lancer`, fermée une fois ; le processus continue.
        let _ = unsafe { CloseHandle(self.poignee) };
    }
}

// SAFETY: une poignée de processus vaut pour tous les fils.
unsafe impl Send for Enfant {}
// SAFETY: de même, plusieurs fils peuvent l'attendre et la tuer à la fois.
unsafe impl Sync for Enfant {}

/// Notre environnement et cette marque, tels que Windows les veut : triés, chacun fini par un zéro, et un zéro de plus.
fn environnement((nom, valeur): (&str, &str)) -> Vec<u16> {
    let mut toutes: Vec<(OsString, OsString)> = std::env::vars_os()
        .filter(|(autre, _)| !autre.eq_ignore_ascii_case(nom))
        .collect();
    toutes.push((nom.into(), valeur.into()));
    toutes.sort_by_key(|(nom, _)| nom.to_ascii_uppercase());
    let mut bloc = Vec::new();
    for (nom, valeur) in toutes {
        let mut une = nom;
        une.push("=");
        une.push(valeur);
        bloc.extend(large(&une));
    }
    bloc.push(0);
    bloc
}
