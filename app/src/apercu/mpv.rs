//! Le lecteur de vidéo et de son de chaque fenêtre, côté réel : un processus à part au plus, qui sert
//! les deux (R437). Les ordres partent du fil de l'interface, qui n'attend jamais. Les règles sont
//! dans `mpv/conduite.rs`.

mod conduite;

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};

use recif_apercu::video::{ARGUMENT, Nouvelle, Poste, Postes, SANS_SON};

use super::processus::lanceur;
use crate::exterieur::OrdreLecteur;
use crate::incidents::{self, signaler};
use crate::{journal, liaison};
use conduite::{Conduite, Suite};

/// Voir [`rendre_muet`].
static MUET: AtomicBool = AtomicBool::new(false);

static POSTES: LazyLock<Postes> = LazyLock::new(|| {
    let lancer = lanceur(
        std::env::current_exe,
        arguments(MUET.load(Ordering::Relaxed)),
    );
    Postes::nouveau(lancer, Box::new(|incident| signaler(incident)))
});

thread_local! {
    /// Le lecteur de chaque fenêtre, sur le fil de l'interface.
    static LECTEURS: RefCell<HashMap<u64, Conduite<Poste>>> = RefCell::default();
}

/// Aucun lecteur ne fera rien entendre : pour la fenêtre d'essai, avant le premier (R445).
pub fn rendre_muet() {
    MUET.store(true, Ordering::Relaxed);
}

/// Lâche les lecteurs de toutes les fenêtres, qui vont se détruire : leurs processus finissent, sans
/// plus rien dire (l'arrêt de Récif).
pub fn lacher() {
    let lecteurs = LECTEURS.with(|lecteurs| std::mem::take(&mut *lecteurs.borrow_mut()));
    drop(lecteurs);
}

/// Les arguments du processus de la vidéo.
fn arguments(muet: bool) -> &'static [&'static str] {
    if muet {
        &[ARGUMENT, SANS_SON]
    } else {
        &[ARGUMENT]
    }
}

/// Donne `ordre` au lecteur de la fenêtre `numero`.
pub fn ordonner(numero: u64, ordre: OrdreLecteur) {
    if journal::detaille() {
        match &ordre {
            // Sans le nom du fichier.
            OrdreLecteur::Charger { mode, .. } => {
                journal::debug(format_args!(
                    "aperçu : ordre au lecteur, Charger ({mode:?})"
                ));
            }
            autre => journal::debug(format_args!("aperçu : ordre au lecteur, {autre:?}")),
        }
    }
    conduire(numero, |conduite| conduite.ordonner(ordre));
}

/// Fait avancer la conduite de la fenêtre `numero`, puis fait ce qu'elle demande. Une fenêtre qui
/// n'a plus de lecteur n'en garde rien.
fn conduire(numero: u64, avancer: impl FnOnce(&mut Conduite<Poste>) -> Vec<Suite>) {
    let suites = LECTEURS.with(|lecteurs| {
        let mut lecteurs = lecteurs.borrow_mut();
        let conduite = lecteurs.entry(numero).or_insert_with(|| {
            Conduite::nouvelle(move |processus, fond| naitre(numero, processus, fond))
        });
        let suites = avancer(conduite);
        if conduite.vide() {
            lecteurs.remove(&numero);
        }
        suites
    });
    faire(numero, suites);
}

fn faire(numero: u64, suites: Vec<Suite>) {
    for suite in suites {
        match suite {
            Suite::Surveiller { chargement, delai } => {
                slint::Timer::single_shot(delai, move || {
                    conduire(numero, |conduite| conduite.en_retard(chargement));
                });
            }
            Suite::Noter(note) => POSTES.noter(note),
            Suite::Dire(evenement) => liaison::nouvelle_du_lecteur(numero, evenement),
        }
    }
}

/// Le processus `processus` de la fenêtre `numero`, sur le fond `fond`.
fn naitre(numero: u64, processus: u64, fond: u32) -> Poste {
    let fond = format!("#{fond:06X}");
    POSTES.ouvrir(fond, move |nouvelle| recevoir(numero, processus, nouvelle))
}

/// Remet une nouvelle au fil de l'interface.
fn recevoir(numero: u64, processus: u64, nouvelle: Nouvelle) {
    incidents::sur_la_boucle(
        || format!("une nouvelle du lecteur de la fenêtre {numero}"),
        move || conduire(numero, |conduite| conduite.recevoir(processus, nouvelle)),
    );
}

#[cfg(test)]
mod tests;
