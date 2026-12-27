//! Le jeton d'annulation d'une lecture (R260) : la génération courante, partagée avec le pilote
//! de l'aperçu, et celle de la demande. Chaque lecteur le consulte entre deux morceaux de
//! travail et s'arrête dès qu'il est périmé.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug, Clone)]
pub struct Jeton {
    courante: Arc<AtomicU64>,
    mienne: u64,
}

impl Jeton {
    /// Le jeton de la génération `mienne`, périmé dès que `courante` en change.
    pub fn new(courante: Arc<AtomicU64>, mienne: u64) -> Self {
        Self { courante, mienne }
    }

    /// Vrai quand la sélection a changé depuis la demande : personne n'attend plus la réponse.
    pub fn perime(&self) -> bool {
        self.courante.load(Ordering::Acquire) != self.mienne
    }
}
