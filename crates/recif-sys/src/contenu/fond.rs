//! Un fil qui lit beaucoup passe après tout le reste.

use std::marker::PhantomData;

use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN, THREAD_MODE_BACKGROUND_END,
};

/// Tant qu'il vit, le processeur et les disques servent les autres d'abord. Il reste sur son fil.
pub struct EnFond {
    pris: bool,
    sur_ce_fil: PhantomData<*const ()>,
}

/// Met ce fil en fond : processeur, disque et mémoire de basse priorité, jusqu'au lâcher de la garde.
#[must_use]
pub fn en_fond() -> EnFond {
    // SAFETY: la pseudo-poignée du fil courant est toujours valable.
    let pris =
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) }.is_ok();
    EnFond {
        pris,
        sur_ce_fil: PhantomData,
    }
}

impl Drop for EnFond {
    fn drop(&mut self) {
        // Déjà en fond avant elle, il y reste.
        if self.pris {
            // SAFETY: la même pseudo-poignée, sur le même fil : la garde ne le quitte pas.
            unsafe {
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END);
            }
        }
    }
}
