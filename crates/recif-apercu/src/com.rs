//! L'initialisation de COM pour les fils de l'aperçu (R261), et ce que chaque fil en garde : sa
//! fabrique WIC.

use std::cell::RefCell;
use std::marker::PhantomData;
use std::mem::ManuallyDrop;

use windows::Win32::Graphics::Imaging::{CLSID_WICImagingFactory, IWICImagingFactory};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_DISABLE_OLE1DDE, COINIT_MULTITHREADED, CoCreateInstance,
    CoInitializeEx, CoUninitialize,
};

thread_local! {
    /// La fabrique WIC du fil, créée à sa première image. Une garde [`ComDuFil`] la rend avant
    /// de quitter COM ; si le fil finit sans qu'une garde l'ait rendue, elle est laissée telle
    /// quelle (`ManuallyDrop`) : jamais rendue après la sortie de COM.
    static FABRIQUE_WIC: RefCell<Option<ManuallyDrop<IWICImagingFactory>>> =
        const { RefCell::new(None) };
}

/// La fabrique WIC du fil courant, créée une fois par fil (COM doit y être entré).
pub fn fabrique_wic() -> windows::core::Result<IWICImagingFactory> {
    FABRIQUE_WIC.with(|gardee| {
        if let Some(fabrique) = gardee.borrow().as_ref() {
            return Ok(IWICImagingFactory::clone(fabrique));
        }
        // SAFETY: CLSID et contexte constants ; COM rend une interface comptée.
        let fabrique: IWICImagingFactory =
            unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }?;
        *gardee.borrow_mut() = Some(ManuallyDrop::new(fabrique.clone()));
        Ok(fabrique)
    })
}

/// COM initialisé en MTA pour le fil courant tant que la garde vit : c'est ce que Windows
/// recommande pour WIC et pour attendre une opération WinRT (PDF) sans boucle de messages.
/// `CoUninitialize` à la destruction ; la garde reste sur le fil qui l'a créée.
pub struct ComDuFil {
    _lie_au_fil: PhantomData<*const ()>,
}

impl ComDuFil {
    /// Échoue si le fil est déjà en appartement unique (`RPC_E_CHANGED_MODE`).
    pub fn initialiser() -> windows::core::Result<Self> {
        // SAFETY: appel sans pointeur ; une réussite (S_OK ou S_FALSE, déjà initialisé) est
        // équilibrée par `CoUninitialize` sur le même fil (la garde n'est pas `Send`).
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED | COINIT_DISABLE_OLE1DDE) }.ok()?;
        Ok(Self {
            _lie_au_fil: PhantomData,
        })
    }
}

impl Drop for ComDuFil {
    fn drop(&mut self) {
        // La fabrique du fil est rendue tant que COM vit encore ; une garde intérieure (COM
        // entré deux fois) la rend aussi, la prochaine image la recrée. À la fin du fil, la
        // fabrique peut être déjà détruite (sans avoir été rendue) : rien à faire.
        let _ = FABRIQUE_WIC.try_with(|gardee| {
            if let Some(fabrique) = gardee.borrow_mut().take() {
                drop(ManuallyDrop::into_inner(fabrique));
            }
        });
        // SAFETY: rend l'initialisation réussie de ce même fil.
        unsafe { CoUninitialize() };
    }
}

#[cfg(test)]
mod tests;
