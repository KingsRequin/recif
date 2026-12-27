//! Les incidents que `recif-sys` ne peut rendre à aucun appelant : une panique dans un rappel,
//! une écoute arrêtée sans qu'on le demande. L'appli y branche son propre point de signalement
//! ([`brancher`]) ; sans branchement (les tests d'un autre paquet), ils vont sur la sortie
//! d'erreur.

use std::any::Any;
use std::fmt::Display;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::OnceLock;

type Sortie = Box<dyn Fn(&str) + Send + Sync>;

static SORTIE: OnceLock<Sortie> = OnceLock::new();

/// Branche la sortie des incidents, une fois pour toutes ; faux si une sortie l'était déjà
/// (elle reste).
pub fn brancher(sortie: impl Fn(&str) + Send + Sync + 'static) -> bool {
    SORTIE.set(Box::new(sortie)).is_ok()
}

/// Signale un incident à la sortie branchée.
pub fn signaler(incident: impl Display) {
    let texte = incident.to_string();
    match SORTIE.get() {
        Some(sortie) => sortie(&texte),
        None => eprintln!("{texte}"),
    }
}

/// Le message d'une panique, tel que `panic!` l'a posé.
pub(crate) fn message_de_panique(charge: &(dyn Any + Send)) -> &str {
    charge
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| charge.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("panique sans message")
}

/// Appelle `rappel` sans qu'une panique le traverse (une procédure de fenêtre ou un fil ouvrier
/// ne doit pas s'arrêter) : elle est signalée avec son message, précédé de `nom`, et l'appel
/// rend `None`.
pub(crate) fn appeler<R>(nom: &str, rappel: impl FnOnce() -> R) -> Option<R> {
    intercepter(nom, rappel).ok()
}

/// Comme [`appeler`], mais rend le message de la panique, pour le dire aussi à l'appelant.
pub(crate) fn intercepter<R>(nom: &str, rappel: impl FnOnce() -> R) -> Result<R, String> {
    catch_unwind(AssertUnwindSafe(rappel)).map_err(|charge| {
        let message = message_de_panique(&*charge).to_owned();
        signaler(format_args!("{nom} : panique : {message}"));
        message
    })
}

/// Pour les tests du paquet : les incidents signalés depuis le premier appel, quel que soit
/// le fil. Chaque test cherche les siens par un texte qui lui est propre.
#[cfg(test)]
pub(crate) fn signales() -> Vec<String> {
    use std::sync::Mutex;

    static CAPTURES: Mutex<Vec<String>> = Mutex::new(Vec::new());
    static BRANCHE: std::sync::Once = std::sync::Once::new();
    BRANCHE.call_once(|| {
        brancher(|texte| {
            CAPTURES
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(texte.to_owned());
        });
    });
    CAPTURES.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_d_une_panique_texte_ou_formatee() {
        let charge = catch_unwind(|| panic!("texte fixe")).unwrap_err();
        assert_eq!(message_de_panique(&*charge), "texte fixe");
        let n = 3;
        let charge = catch_unwind(|| panic!("formatée {n}")).unwrap_err();
        assert_eq!(message_de_panique(&*charge), "formatée 3");
        let charge = catch_unwind(|| std::panic::panic_any(42)).unwrap_err();
        assert_eq!(message_de_panique(&*charge), "panique sans message");
    }

    #[test]
    fn panique_d_un_rappel_signalee_et_arretee() {
        signales();
        assert_eq!(appeler("Rappel d'essai", || 7), Some(7));
        let rendu: Option<()> = appeler("Rappel d'essai", || panic!("bogue 51c2"));
        assert_eq!(rendu, None);
        assert!(
            signales().contains(&"Rappel d'essai : panique : bogue 51c2".to_owned()),
            "{:?}",
            signales()
        );
    }
}
