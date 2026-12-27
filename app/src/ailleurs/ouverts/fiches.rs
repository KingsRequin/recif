//! Les fiches qui s'écrivent sur un ouvrier pendant que Récif vit : l'arrêt les attend, et la dernière écrite est la dernière voulue.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use recif_core::distant::copie::Fiche;

use super::disque::Copies;
use crate::incidents::{signaler, sur_la_boucle};
use crate::{liaison, ouvriers};

#[derive(Default)]
struct Ecritures {
    en_cours: AtomicUsize,
    /// La dernière version de chacune, tant qu'elle n'est pas écrite.
    a_ecrire: Mutex<HashMap<u64, Fiche>>,
    /// Une à la fois. Le fil de l'interface n'y touche pas : il attendrait le disque.
    tour: Mutex<()>,
}

thread_local! {
    static ECRITURES: Arc<Ecritures> = Arc::default();
}

/// Tant qu'elle vit, une fiche attend d'être écrite.
pub struct Ecriture(Arc<Ecritures>);

impl Ecriture {
    /// Sur le fil de l'interface, avant que l'ouvrier naisse.
    pub fn commencer() -> Self {
        let ecritures = ECRITURES.with(Arc::clone);
        ecritures.en_cours.fetch_add(1, Ordering::SeqCst);
        Self(ecritures)
    }
}

impl Drop for Ecriture {
    fn drop(&mut self) {
        if self.0.en_cours.fetch_sub(1, Ordering::SeqCst) == 1 {
            // Elle retenait un redémarrage.
            sur_la_boucle(
                || "la fin de l'écriture d'une fiche",
                liaison::regarder_la_mise_a_jour,
            );
        }
    }
}

/// Vrai si s'arrêter maintenant perdrait ce que Récif sait d'une copie.
pub fn une_fiche_s_ecrit() -> bool {
    ECRITURES.with(|e| e.en_cours.load(Ordering::SeqCst) > 0)
}

/// Écrit cette fiche sur un ouvrier.
pub(super) fn reecrire(copies: Copies, numero: u64, fiche: Fiche) {
    let ecriture = Ecriture::commencer();
    let retenir = |ecritures: &Ecritures| {
        let mut a_ecrire = (ecritures.a_ecrire.lock()).unwrap_or_else(PoisonError::into_inner);
        a_ecrire.insert(numero, fiche);
    };
    retenir(&ecriture.0);
    let travail = move || {
        let ecritures = &ecriture.0;
        let _tour = (ecritures.tour.lock()).unwrap_or_else(PoisonError::into_inner);
        let derniere = {
            let mut a_ecrire = (ecritures.a_ecrire.lock()).unwrap_or_else(PoisonError::into_inner);
            a_ecrire.remove(&numero)
        };
        // Sinon, un ouvrier d'avant l'a écrite.
        if let Some(Err(e)) = derniere.map(|fiche| copies.noter(numero, &fiche)) {
            dire_non_ecrite(&e);
        }
    };
    if let Err(e) = ouvriers::lancer("recif-copie-ouverte", travail) {
        dire_non_ecrite(&e);
    }
}

fn dire_non_ecrite(e: &std::io::Error) {
    signaler(format_args!(
        "La fiche d'une copie dont l'original a été renommé ne s'est pas écrite : {e}"
    ));
}
