//! Un partage qui ne répond pas : le fictif retient toute lecture de ce dossier jusqu'au feu vert de
//! l'essai, ou la laisse sans réponse. Le réel ne retient rien.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError};

use super::Exterieur;

#[derive(Debug)]
pub struct Muet {
    dossier: PathBuf,
    feu: Arc<FeuVert>,
}

/// Ce qu'une lecture retenue attend, sur son ouvrier.
#[derive(Debug, Default)]
pub struct FeuVert {
    /// Vrai : la lecture se fait ; faux : elle reste sans réponse.
    donne: Mutex<Option<bool>>,
    reveil: Condvar,
}

impl FeuVert {
    /// Attend la réponse du disque ; faux s'il n'en vient pas.
    pub fn attendre(&self) -> bool {
        let donne = self.donne.lock().unwrap_or_else(PoisonError::into_inner);
        let donne = (self.reveil)
            .wait_while(donne, |donne| donne.is_none())
            .unwrap_or_else(PoisonError::into_inner);
        *donne != Some(false)
    }

    pub(super) fn donner(&self) {
        self.dire(true);
    }

    /// Vrai si rien n'est encore dit à ce qui attend.
    pub fn retient(&self) -> bool {
        self.donne
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_none()
    }

    fn dire(&self, reponse: bool) {
        let mut donne = self.donne.lock().unwrap_or_else(PoisonError::into_inner);
        // La première réponse vaut pour ce qui a attendu.
        donne.get_or_insert(reponse);
        self.reveil.notify_all();
    }
}

impl Muet {
    pub fn nouveau(dossier: PathBuf) -> Self {
        Self {
            dossier,
            feu: Arc::default(),
        }
    }

    /// Un dossier dont la patience est toujours passée : ses lectures restent sans réponse, sans attendre.
    pub fn sans_reponse(dossier: PathBuf) -> Self {
        let muet = Self::nouveau(dossier);
        muet.feu.dire(false);
        muet
    }
}

impl Drop for Muet {
    /// Il répond : les lectures retenues repartent.
    fn drop(&mut self) {
        self.feu.donner();
    }
}

impl Exterieur {
    /// Ce que la lecture de `dossier` doit attendre, s'il ne répond pas.
    pub fn feu_vert(&self, dossier: &Path) -> Option<Arc<FeuVert>> {
        let fictif = self.fictif()?;
        (fictif.dossiers_lus.borrow_mut()).push(dossier.to_path_buf());
        let muet = fictif.muet.borrow();
        let muet = muet.as_ref().filter(|muet| muet.dossier == dossier)?;
        Some(Arc::clone(&muet.feu))
    }
}
