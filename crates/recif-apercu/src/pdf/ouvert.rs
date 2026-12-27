//! Un PDF ouvert, vu de Récif : ce qu'on en sait, et ce qu'on n'en demande plus.

use std::collections::BTreeSet;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::echange::{Demande, Fiche};

/// Un document qui a fait tomber le processus autant de fois n'en relance plus.
pub(super) const CHUTES_AU_PLUS: usize = 3;

/// Ce qu'on sait d'un PDF ouvert, et de quoi en demander les pages. Il ne retient ni le fichier ni
/// la mémoire du processus.
pub struct PdfOuvert {
    chemin: PathBuf,
    fiche: Fiche,
    /// Les pages qui ont fait tomber le processus : elles ne se redemandent pas.
    chutes: Mutex<BTreeSet<u32>>,
}

impl PdfOuvert {
    pub(super) fn nouveau(chemin: &Path, fiche: Fiche) -> Self {
        Self {
            chemin: chemin.to_owned(),
            fiche,
            chutes: Mutex::default(),
        }
    }

    /// Les dimensions de chaque page, tournée comme on la voit ; (0, 0) pour une page abîmée.
    pub fn tailles(&self) -> &[(f32, f32)] {
        &self.fiche.tailles
    }

    pub fn titre(&self) -> Option<&str> {
        self.fiche.titre.as_deref()
    }

    pub fn auteur(&self) -> Option<&str> {
        self.fiche.auteur.as_deref()
    }

    /// La demande de la page `numero` ; aucune si elle ferait encore tomber le processus.
    pub(super) fn demande(&self, numero: u32, taille: (u32, u32)) -> Option<Demande> {
        let chutes = self.chutes();
        if chutes.contains(&numero) || chutes.len() >= CHUTES_AU_PLUS {
            return None;
        }
        Some(Demande::Page {
            chemin: self.chemin.clone(),
            empreinte: self.fiche.empreinte,
            numero,
            taille,
        })
    }

    /// La page `numero` a fait tomber le processus.
    pub(super) fn noter_la_chute(&self, numero: u32) {
        self.chutes().insert(numero);
    }

    fn chutes(&self) -> MutexGuard<'_, BTreeSet<u32>> {
        self.chutes.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl fmt::Debug for PdfOuvert {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PdfOuvert({} pages)", self.tailles().len())
    }
}
