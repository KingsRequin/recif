//! Le seul point par où passent les incidents que l'appli ne montre pas : un ouvrier qui n'a pas
//! pu naître, un fichier que Windows n'a pas ouvert, un dossier lisible qui ne peut pas être
//! surveillé. Ils vont au journal, en erreur ; signaler ne fait qu'envoyer un message au fil du
//! journal (aucune écriture sur le fil appelant).
//!
//! Ce qu'un autre fil remet au fil de l'interface passe aussi par ici ([`sur_la_boucle`]) : une
//! boucle d'événements qui ne tourne plus ne le fera pas, et le journal le dit.

#[cfg(test)]
pub mod boucle_d_essai;

use std::fmt::Display;
use std::panic::Location;
use std::sync::atomic::{AtomicBool, Ordering};

use slint::EventLoopError;

use crate::essai::arrets;
use crate::journal;

/// Vrai une fois la boucle de l'interface sortie normalement (voir [`boucle_finie`]).
static BOUCLE_FINIE: AtomicBool = AtomicBool::new(false);

/// Signale un incident.
pub fn signaler(incident: impl Display) {
    journal::erreur(incident);
}

/// Remet `travail` au fil de l'interface, par la boucle d'événements de Slint, depuis n'importe
/// quel fil (une procédure de fenêtre, un ouvrier). Si la boucle ne tourne pas, `travail` n'aura
/// pas lieu : le journal dit `quoi` (calculé seulement alors), en erreur, ou en détail après la
/// sortie normale de l'appli, où c'est attendu.
#[track_caller]
pub fn sur_la_boucle<Q: Display>(
    quoi: impl FnOnce() -> Q,
    travail: impl FnOnce() + Send + 'static,
) {
    let appelant = Location::caller();
    let travail = move || arrets::pendant(|| arrets::lieu(appelant), travail);
    if let Err(e) = remettre(travail) {
        if !BOUCLE_FINIE.load(Ordering::Relaxed) {
            signaler(format_args!(
                "Boucle de l'interface arrêtée ({e}) : {} n'a pas eu lieu",
                quoi()
            ));
        } else if journal::detaille() {
            journal::debug(format_args!(
                "Après la sortie de la boucle : {} n'a pas eu lieu",
                quoi()
            ));
        }
    }
}

/// Donne `travail` à la boucle d'événements. Un essai peut tenir lieu de boucle pour son fil
/// ([`boucle_d_essai`]).
pub fn remettre(travail: impl FnOnce() + Send + 'static) -> Result<(), EventLoopError> {
    #[cfg(test)]
    if let Some(boucle) = boucle_d_essai::du_fil() {
        let _ = boucle.send(Box::new(travail));
        return Ok(());
    }
    slint::invoke_from_event_loop(travail)
}

/// La boucle de l'interface est sortie normalement : ce qui lui est remis ensuite est sans
/// suite, l'appli s'arrête.
pub fn boucle_finie() {
    BOUCLE_FINIE.store(true, Ordering::Relaxed);
}
