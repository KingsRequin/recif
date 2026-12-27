//! « Ouvrir dans Claude Code » et « Ouvrir dans Codex » au premier niveau du menu de Windows 11 : la DLL que nomment les
//! deux paquets (`packaging`), chargée par l'Explorateur ou par un hôte de Windows. Un paquet par entrée : Windows range
//! dans un sous-menu celles d'un même paquet.
//!
//! Elle vit chez eux : rien ne panique hors d'ici, aucun fil ne naît, et montrer le menu ne touche ni au disque ni au
//! réseau : il ne lit au registre que deux petites valeurs, le choix de l'utilisateur. Tout le reste se fait dans la porte, le petit programme posé à côté d'elle.

// L'éditeur de liens demande des exports « PRIVATE », que seul un fichier .def sait dire : sans objet ici, rien ne se
// lie à cette DLL.
#![allow(linker_messages)]

mod choix;
mod entree;
mod porte;

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};

use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_POINTER, E_UNEXPECTED, S_FALSE, S_OK,
};
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl};
use windows::Win32::UI::Shell::IExplorerCommand;
use windows::core::{BOOL, GUID, HRESULT, IUnknown, Interface, Ref, Result, implement};

use entree::Entree;
use recif_core::assistants::Assistant;

/// L'identifiant de la classe de cet assistant. Le manifeste de son paquet porte le même.
pub const fn classe_de(assistant: Assistant) -> GUID {
    GUID::from_u128(match assistant {
        Assistant::ClaudeCode => 0xf3b79308_5179_43dc_b775_8147ac4f8cc0,
        Assistant::Codex => 0x6c1e0d52_9a37_4b86_8f1d_2e7a53b9c4f6,
    })
}

/// Les objets en vie et les verrous de Windows : à zéro, la DLL peut partir.
static EN_VIE: AtomicUsize = AtomicUsize::new(0);

/// Compte l'objet qui le porte, de sa naissance à sa fin.
struct EnVie;

impl EnVie {
    fn nouveau() -> Self {
        EN_VIE.fetch_add(1, Ordering::SeqCst);
        Self
    }
}

impl Drop for EnVie {
    fn drop(&mut self) {
        EN_VIE.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Une panique devient une erreur COM : elle arrêterait l'Explorateur en passant la frontière. Tout ce que
/// cette DLL écrit pour Windows, méthodes et exports, passe par ici.
fn sans_panique<T>(faire: impl FnOnce() -> Result<T>) -> Result<T> {
    let faire = || {
        #[cfg(test)]
        essais::paniquer_si_demande();
        faire()
    };
    catch_unwind(AssertUnwindSafe(faire)).unwrap_or_else(|_| Err(E_UNEXPECTED.into()))
}

/// Donne à Windows l'interface voulue d'`objet`, ou rien.
///
/// # Safety
/// `voulue` et `sortie` sont nuls, ou valides comme COM le promet.
unsafe fn rendre(
    objet: &impl Interface,
    voulue: *const GUID,
    sortie: *mut *mut c_void,
) -> Result<()> {
    if voulue.is_null() || sortie.is_null() {
        return Err(E_POINTER.into());
    }
    // SAFETY: les deux pointeurs viennent d'être vérifiés ; `query` écrit la sortie, nulle en cas de refus.
    unsafe { objet.query(voulue, sortie) }.ok()
}

/// # Safety
/// Appelée par COM, avec ses pointeurs.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(
    classe: *const GUID,
    voulue: *const GUID,
    sortie: *mut *mut c_void,
) -> HRESULT {
    let rendu = sans_panique(|| {
        if classe.is_null() || sortie.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: pointeurs de COM, non nuls.
        unsafe {
            *sortie = std::ptr::null_mut();
            let mut tous = Assistant::TOUS.into_iter();
            let assistant = tous.find(|assistant| *classe == classe_de(*assistant));
            let assistant = assistant.ok_or(CLASS_E_CLASSNOTAVAILABLE)?;
            let fabrique = Fabrique {
                assistant,
                _en_vie: EnVie::nouveau(),
            };
            let fabrique: IClassFactory = fabrique.into();
            rendre(&fabrique, voulue, sortie)
        }
    });
    rendu.into()
}

/// Oui quand plus rien d'ici ne vit : Windows rend alors le fichier.
#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    match sans_panique(|| Ok(EN_VIE.load(Ordering::SeqCst))) {
        Ok(0) => S_OK,
        _ => S_FALSE,
    }
}

#[implement(IClassFactory, Agile = false)]
struct Fabrique {
    assistant: Assistant,
    _en_vie: EnVie,
}

impl IClassFactory_Impl for Fabrique_Impl {
    fn CreateInstance(
        &self,
        englobant: Ref<IUnknown>,
        voulue: *const GUID,
        sortie: *mut *mut c_void,
    ) -> Result<()> {
        sans_panique(|| {
            if !englobant.is_null() {
                return Err(CLASS_E_NOAGGREGATION.into());
            }
            let entree: IExplorerCommand = Entree::nouvelle(self.assistant).into();
            // SAFETY: pointeurs de COM, vérifiés par `rendre`.
            unsafe { rendre(&entree, voulue, sortie) }
        })
    }

    fn LockServer(&self, verrouiller: BOOL) -> Result<()> {
        sans_panique(|| {
            if verrouiller.as_bool() {
                EN_VIE.fetch_add(1, Ordering::SeqCst);
            } else {
                EN_VIE.fetch_sub(1, Ordering::SeqCst);
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod essais;
