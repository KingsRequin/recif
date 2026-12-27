//! Les appels en cours d'un autre fil. Il est suspendu le temps de les lire, sans que rien ne s'alloue ni ne se
//! verrouille : il peut tenir n'importe quel verrou. Leurs noms se cherchent une fois qu'il est reparti.

use std::ffi::c_void;
use std::path::Path;
use std::sync::Once;

use windows::Win32::Foundation::{CloseHandle, HANDLE, HMODULE};
use windows::Win32::System::Diagnostics::Debug::{
    CONTEXT, CONTEXT_FULL_AMD64, GetThreadContext, RtlLookupFunctionEntry, RtlVirtualUnwind,
    SYMBOL_INFOW, SYMOPT_DEFERRED_LOADS, SYMOPT_UNDNAME, SymFromAddrW, SymInitializeW,
    SymSetOptions, UNW_FLAG_NHANDLER,
};
use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    GetModuleFileNameW, GetModuleHandleExW,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentThreadId, OpenThread, ResumeThread, SuspendThread,
    THREAD_GET_CONTEXT, THREAD_QUERY_INFORMATION, THREAD_SUSPEND_RESUME,
};
use windows::core::{PCWSTR, w};

/// Les appels gardés, du plus récent au plus ancien.
const PROFONDEUR: usize = 40;
/// La longueur d'un nom de fonction.
const NOM: usize = 256;

/// Un fil du processus, dont un autre peut lire les appels.
pub struct Fil(HANDLE);

// SAFETY: une poignée de fil s'emploie depuis n'importe quel fil.
unsafe impl Send for Fil {}

impl Fil {
    /// Le fil appelant.
    pub fn courant() -> windows::core::Result<Self> {
        let droits = THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION;
        // SAFETY: le fil appelant existe ; la poignée se ferme avec `Fil`.
        unsafe { OpenThread(droits, false, GetCurrentThreadId()) }.map(Self)
    }

    /// Ses appels en cours, du plus récent au plus ancien, chacun « module!fonction+écart ». À demander d'un
    /// autre fil : un fil ne se suspend pas lui-même. Vide si Windows refuse.
    pub fn pile(&self) -> Vec<String> {
        let mut adresses = [0u64; PROFONDEUR];
        let lues = self.lire(&mut adresses);
        adresses[..lues].iter().map(|&a| nommer(a)).collect()
    }

    /// Les adresses de ses appels ; rend leur nombre.
    fn lire(&self, adresses: &mut [u64; PROFONDEUR]) -> usize {
        /// Windows veut cette structure alignée sur 16 octets.
        #[repr(C, align(16))]
        struct Aligne(CONTEXT);
        let mut contexte = Aligne(CONTEXT {
            ContextFlags: CONTEXT_FULL_AMD64,
            ..Default::default()
        });
        let mut lues = 0;
        // SAFETY: le fil est suspendu, donc sa pile ne bouge pas, de `SuspendThread` à `ResumeThread` ; entre
        // les deux, seules des tables et des piles se lisent. Chaque pas remonte d'un appel.
        unsafe {
            if SuspendThread(self.0) == u32::MAX {
                return 0;
            }
            if GetThreadContext(self.0, &mut contexte.0).is_ok() {
                while lues < PROFONDEUR && contexte.0.Rip != 0 {
                    adresses[lues] = contexte.0.Rip;
                    lues += 1;
                    if !remonter(&mut contexte.0) {
                        break;
                    }
                }
            }
            ResumeThread(self.0);
        }
        lues
    }
}

impl Drop for Fil {
    fn drop(&mut self) {
        // SAFETY: ouverte par `courant`, fermée une seule fois.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Passe à l'appelant ; faux au bout de la pile.
///
/// # Safety
/// `contexte` est celui d'un fil suspendu.
unsafe fn remonter(contexte: &mut CONTEXT) -> bool {
    let avant = contexte.Rsp;
    // SAFETY: voir la fonction.
    unsafe {
        let mut base = 0;
        let fonction = RtlLookupFunctionEntry(contexte.Rip, &mut base, None);
        if fonction.is_null() {
            // Une fonction sans table n'a rien mis sur la pile que l'adresse de son retour.
            contexte.Rip = *(contexte.Rsp as *const u64);
            contexte.Rsp += 8;
        } else {
            let mut donnees: *mut c_void = std::ptr::null_mut();
            let mut cadre = 0;
            RtlVirtualUnwind(
                UNW_FLAG_NHANDLER,
                base,
                contexte.Rip,
                fonction,
                contexte,
                &mut donnees,
                &mut cadre,
                None,
            );
        }
    }
    contexte.Rsp > avant
}

fn nommer(adresse: u64) -> String {
    let mut module = HMODULE::default();
    let mut chemin = [0u16; 260];
    // SAFETY: `adresse` n'est que cherchée parmi les modules ; tampon local.
    let lus = unsafe {
        let trouve = GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(adresse as *const u16),
            &mut module,
        );
        if trouve.is_err() {
            return format!("0x{adresse:X}");
        }
        GetModuleFileNameW(Some(module), &mut chemin) as usize
    };
    let chemin = String::from_utf16_lossy(&chemin[..lus]);
    let nom = Path::new(&chemin).file_stem().unwrap_or_default();
    let nom = nom.display();
    match fonction(adresse) {
        Some((fonction, ecart)) => format!("{nom}!{fonction}+0x{ecart:X}"),
        None => format!("{nom}+0x{:X}", adresse - module.0 as u64),
    }
}

/// La fonction publique qui précède `adresse`, d'après la bibliothèque elle-même : une fonction interne prend
/// donc le nom de sa voisine, et l'écart le laisse voir.
fn fonction(adresse: u64) -> Option<(String, u64)> {
    static PRETE: Once = Once::new();
    PRETE.call_once(|| {
        // SAFETY: symboles du processus courant, cherchés dans le seul dossier de Windows, jamais en ligne.
        unsafe {
            SymSetOptions(SYMOPT_DEFERRED_LOADS | SYMOPT_UNDNAME);
            let _ = SymInitializeW(GetCurrentProcess(), w!(r"C:\Windows\System32"), true);
        }
    });
    #[repr(C)]
    struct Symbole {
        tete: SYMBOL_INFOW,
        _suite: [u16; NOM],
    }
    let mut symbole = Symbole {
        tete: SYMBOL_INFOW {
            SizeOfStruct: size_of::<SYMBOL_INFOW>() as u32,
            MaxNameLen: NOM as u32,
            ..Default::default()
        },
        _suite: [0; NOM],
    };
    let mut ecart = 0;
    // SAFETY: la structure est suivie de la place de `MaxNameLen` lettres ; un seul fil demande des noms.
    unsafe {
        let tete = (&raw mut symbole).cast::<SYMBOL_INFOW>();
        SymFromAddrW(GetCurrentProcess(), adresse, Some(&mut ecart), tete).ok()?;
        let lettres = (*tete).NameLen.min(NOM as u32) as usize;
        let nom = std::slice::from_raw_parts((&raw const (*tete).Name).cast::<u16>(), lettres);
        Some((String::from_utf16_lossy(nom), ecart))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn veille_la_pile_d_un_fil_qui_attend_dit_ce_qu_il_attend() {
        let (dire, fil) = mpsc::channel();
        let (finir, fin) = mpsc::channel::<()>();
        let attente = std::thread::spawn(move || {
            dire.send(Fil::courant().unwrap()).unwrap();
            fin.recv().unwrap_err();
        });
        let fil = fil.recv().unwrap();
        // Il arrive à son attente quand il veut.
        let pile = loop {
            let pile = fil.pile();
            assert!(!pile.is_empty());
            if pile.iter().any(|a| a.contains("!WaitOnAddress")) {
                break pile;
            }
            std::thread::yield_now();
        };
        // Jusqu'au début du fil : la pile s'est lue en entier.
        assert!(
            pile.iter().any(|a| a.contains("BaseThreadInitThunk")),
            "{pile:#?}"
        );
        drop(finir);
        attente.join().unwrap();
    }
}
