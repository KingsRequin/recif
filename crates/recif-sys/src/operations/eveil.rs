//! Une longue opération que Récif mène lui-même garde le PC éveillé, comme une copie de Windows.

use std::marker::PhantomData;

use windows::Win32::System::Power::{ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState};

/// Tant qu'il vit, le PC ne se met pas en veille de lui-même ; l'écran, si. Il reste sur son fil : Windows y attache la demande.
#[derive(Debug)]
pub struct Eveil(PhantomData<*const ()>);

impl Eveil {
    pub fn tenir() -> Self {
        // SAFETY: sans condition ; un refus laisse le PC s'endormir, rien de plus.
        unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
        Self(PhantomData)
    }
}

impl Drop for Eveil {
    fn drop(&mut self) {
        // SAFETY: de même.
        unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
    }
}
