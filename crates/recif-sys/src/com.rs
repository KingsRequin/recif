//! L'initialisation de COM pour les fils qui appellent le shell, et d'OLE pour ceux qui touchent
//! au presse-papiers.

use std::marker::PhantomData;

use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows::core::HRESULT;

/// COM initialisé en STA pour le fil courant tant que la garde vit ; `CoUninitialize` à sa
/// destruction si l'initialisation a réussi. La garde reste sur le fil qui l'a créée.
pub(crate) struct ComSta {
    initialise: bool,
    _lie_au_fil: PhantomData<*const ()>,
}

impl ComSta {
    pub(crate) fn initialiser() -> Self {
        // SAFETY: appel sans pointeur ; équilibré par `CoUninitialize` sur le même fil (la
        // garde n'est pas `Send`). Un fil déjà en MTA rend RPC_E_CHANGED_MODE : rien à rendre.
        let resultat =
            unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        Self {
            initialise: resultat.is_ok(),
            _lie_au_fil: PhantomData,
        }
    }
}

impl Drop for ComSta {
    fn drop(&mut self) {
        if self.initialise {
            // SAFETY: rend l'initialisation réussie de ce même fil.
            unsafe { CoUninitialize() };
        }
    }
}

/// OLE initialisé pour le fil courant (STA, ce que demandent le presse-papiers et le glisser)
/// tant que la garde vit ; `OleUninitialize` à sa destruction. La garde reste sur le fil qui l'a
/// créée.
pub(crate) struct OleSta {
    _lie_au_fil: PhantomData<*const ()>,
}

impl OleSta {
    /// Échoue si le fil est déjà en MTA (`RPC_E_CHANGED_MODE`) : OLE n'y est pas utilisable.
    pub(crate) fn initialiser() -> windows::core::Result<Self> {
        // SAFETY: appel sans pointeur ; une réussite (S_OK ou S_FALSE, déjà initialisé) est
        // équilibrée par `OleUninitialize` sur le même fil (la garde n'est pas `Send`).
        unsafe { OleInitialize(None) }?;
        Ok(Self {
            _lie_au_fil: PhantomData,
        })
    }
}

impl Drop for OleSta {
    fn drop(&mut self) {
        // SAFETY: rend l'initialisation réussie de ce même fil.
        unsafe { OleUninitialize() };
    }
}

thread_local! {
    /// OLE gardé pour toute la vie du fil, voir [`ole_pour_le_fil`].
    static OLE_DU_FIL: Result<OleSta, HRESULT> = OleSta::initialiser().map_err(|e| e.code());
}

/// Initialise OLE sur le fil courant pour toute sa vie, au premier appel ; les suivants rendent
/// le même résultat. Pour le fil de l'interface : winit n'y appelle `OleInitialize` que pour son
/// propre glisser-déposer, que Récif n'utilise pas (`with_drag_and_drop(false)`), alors que le
/// presse-papiers et notre cible de dépôt en ont besoin tant que la fenêtre vit (R110).
pub(crate) fn ole_pour_le_fil() -> windows::core::Result<()> {
    OLE_DU_FIL.with(|ole| match ole {
        Ok(_) => Ok(()),
        Err(h) => Err((*h).into()),
    })
}

#[cfg(test)]
mod tests {
    use std::thread;

    use windows::Win32::System::Com::{
        APTTYPE, APTTYPE_MAINSTA, APTTYPE_STA, APTTYPEQUALIFIER, CoGetApartmentType,
    };

    use super::*;

    fn appartement() -> Option<APTTYPE> {
        let (mut genre, mut precision) = (APTTYPE::default(), APTTYPEQUALIFIER::default());
        // SAFETY: simples lectures dans des variables locales.
        unsafe { CoGetApartmentType(&mut genre, &mut precision) }
            .ok()
            .map(|()| genre)
    }

    #[test]
    fn ole_garde_pour_la_vie_du_fil() {
        thread::spawn(|| {
            let sta = |genre| matches!(genre, Some(APTTYPE_STA | APTTYPE_MAINSTA));
            assert!(!sta(appartement()), "fil neuf : pas encore en STA");
            ole_pour_le_fil().unwrap();
            ole_pour_le_fil().unwrap();
            // Rien n'est rendu au retour : le fil reste en STA, OLE prêt.
            assert!(sta(appartement()));
        })
        .join()
        .unwrap();
    }
}
