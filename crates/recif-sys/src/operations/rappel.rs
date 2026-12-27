//! Le rappel de l'appelant d'une opération, appelé sur le fil de l'opération.

use std::cell::{Cell, RefCell};

use super::{Avancee, Bilan};
use crate::incidents;

const NOM: &str = "Opération sur les fichiers : rappel";

/// Le rappel de l'appelant. La fin n'est rendue qu'une fois, et plus rien n'est appelé après
/// elle. Une panique du rappel lui-même est signalée aux incidents, et plus rien ne lui est
/// appelé, pas même la fin : l'appelant ne l'aura pas (R135).
pub(super) struct Rappel {
    rappel: Box<dyn Fn(Avancee) + Send>,
    etat: Cell<Etat>,
    /// Le message de la panique du rappel, redit quand la fin n'est pas rendue.
    panique: RefCell<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Etat {
    Ouvert,
    Fini,
    /// Le rappel a paniqué.
    Casse,
}

impl Rappel {
    pub(super) fn new(rappel: Box<dyn Fn(Avancee) + Send>) -> Self {
        Self {
            rappel,
            etat: Cell::new(Etat::Ouvert),
            panique: RefCell::default(),
        }
    }

    /// Vrai si le rappel a paniqué : l'opération doit s'arrêter.
    pub(super) fn casse(&self) -> bool {
        self.etat.get() == Etat::Casse
    }

    /// Une progression, avant la fin seulement.
    pub(super) fn avancer(&self, fait: u32, total: u32) {
        if self.etat.get() == Etat::Ouvert {
            self.appeler(Avancee::Progression { fait, total });
        }
    }

    /// La fin, une seule fois ; jamais après une panique du rappel.
    pub(super) fn finir(&self, bilan: Bilan) {
        match self.etat.replace(Etat::Fini) {
            // Une panique ici est signalée ; l'état reste `Fini` : la fin a été donnée.
            Etat::Ouvert => {
                let _ = incidents::appeler(NOM, || (self.rappel)(Avancee::Fin(Box::new(bilan))));
            }
            Etat::Fini => {}
            Etat::Casse => {
                self.etat.set(Etat::Casse);
                incidents::signaler(format_args!(
                    "{NOM} : il a paniqué pendant l'opération (« {} »), aucune fin ne lui est \
                     rendue.",
                    self.panique.borrow()
                ));
            }
        }
    }

    fn appeler(&self, avancee: Avancee) {
        if let Err(message) = incidents::intercepter(NOM, || (self.rappel)(avancee)) {
            self.etat.set(Etat::Casse);
            *self.panique.borrow_mut() = message;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    /// Un rappel qui note chaque appel, et panique avec `message` (propre à l'essai : les
    /// incidents sont communs au processus) à l'appel numéro `panique_a` (compté de 1).
    fn rappel_note(
        panique_a: Option<usize>,
        message: &'static str,
    ) -> (Rappel, Arc<Mutex<Vec<String>>>) {
        let appels = Arc::new(Mutex::new(Vec::new()));
        let notes = appels.clone();
        let rappel = Rappel::new(Box::new(move |avancee| {
            let mut notes = notes.lock().unwrap_or_else(|e| e.into_inner());
            notes.push(match avancee {
                Avancee::Progression { fait, total } => format!("{fait}/{total}"),
                Avancee::Fin(_) => "fin".to_owned(),
            });
            let rang = notes.len();
            drop(notes);
            if Some(rang) == panique_a {
                panic!("{message}");
            }
        }));
        (rappel, appels)
    }

    fn notes(appels: &Mutex<Vec<String>>) -> Vec<String> {
        appels.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    #[test]
    fn une_seule_fin_et_rien_apres() {
        let (rappel, appels) = rappel_note(None, "jamais");
        rappel.avancer(1, 2);
        rappel.finir(Bilan::default());
        rappel.avancer(2, 2);
        rappel.finir(Bilan::default());
        assert_eq!(notes(&appels), ["1/2", "fin"]);
        assert!(!rappel.casse());
    }

    #[test]
    fn rappel_qui_panique_n_est_plus_appele() {
        incidents::signales();
        let (rappel, appels) = rappel_note(Some(1), "rappel d'essai 7f3e");
        rappel.avancer(1, 2);
        assert!(rappel.casse());
        rappel.avancer(2, 2);
        rappel.finir(Bilan::default());
        assert_eq!(notes(&appels), ["1/2"]);
        let signales = incidents::signales();
        for attendu in [
            format!("{NOM} : panique : rappel d'essai 7f3e"),
            format!(
                "{NOM} : il a paniqué pendant l'opération (« rappel d'essai 7f3e »), aucune fin \
                 ne lui est rendue."
            ),
        ] {
            assert!(signales.contains(&attendu), "{attendu} : {signales:?}");
        }
    }

    #[test]
    fn rappel_qui_panique_a_la_fin_n_est_pas_rappele() {
        let (rappel, appels) = rappel_note(Some(2), "rappel d'essai 0b94");
        rappel.avancer(1, 1);
        rappel.finir(Bilan::default());
        rappel.finir(Bilan::default());
        rappel.avancer(1, 1);
        assert_eq!(notes(&appels), ["1/1", "fin"]);
    }
}
