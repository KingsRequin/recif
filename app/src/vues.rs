//! Ce que chaque dossier retient de son affichage (R808, R809) : un seul exemplaire pour toutes les
//! fenêtres, sur le fil de l'interface. La vie de l'appli le remplit de l'état lu au lancement et
//! l'écrit ; sans elle (un essai, le rendu hors écran), il ne vit que le temps du processus.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use recif_core::noms_suivis::Deplacements;
use recif_core::vues::{Affichage, VuesRetenues};

use crate::reglages;
use crate::vie::relais;

thread_local! {
    static RETENUES: RefCell<VuesRetenues> = RefCell::default();
}

/// Fait `f` sur les affichages retenus ; un dossier jamais réglé a la vue par défaut des réglages.
pub fn avec_retenues<R>(f: impl FnOnce(&mut VuesRetenues) -> R) -> R {
    let defaut = reglages::avec(|r| r.vue_par_defaut);
    RETENUES.with_borrow_mut(|vues| {
        vues.poser_le_defaut(defaut);
        f(vues)
    })
}

/// L'utilisateur a réglé l'affichage de ce dossier.
pub fn retenir(dossier: &Path, affichage: &Affichage) {
    if avec_retenues(|vues| vues.retenir(dossier, affichage)) {
        relais::vues_changees();
    }
}

/// Une surveillance a vu des dossiers renommés ou déplacés, chaque `(ancien, nouveau)` dans l'ordre : leurs
/// affichages suivent.
pub fn chemins_deplaces(deplacements: &[(PathBuf, PathBuf)]) {
    if avec_retenues(|vues| vues.chemins_deplaces(deplacements)) {
        relais::vues_changees();
    }
}

/// Récif vient de les renommer ou de les déplacer, d'un bloc.
pub fn deplaces_ensemble(suivis: &Deplacements) {
    if avec_retenues(|vues| vues.deplaces_ensemble(suivis)) {
        relais::vues_changees();
    }
}
