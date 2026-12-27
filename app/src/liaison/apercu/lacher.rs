//! Les aperçus lâchent ce qu'une opération va toucher, avant qu'elle ne parte (R477). L'interface
//! n'attend jamais : l'opération part à la confirmation du dernier, ou après [`AU_PLUS`].

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use crate::actions::chantier::agir_au_chantier;
use crate::incidents::remettre;
use crate::journal;
use crate::liaison::{FENETRES, Liaison, a_chaque_fenetre, agir};

/// Le temps laissé aux aperçus : une lecture s'arrête d'ordinaire en quelques millisecondes, mpv en
/// moins d'un dixième de seconde. Au-delà (un partage qui ne répond plus), Windows dira ce qu'il en est.
const AU_PLUS: Duration = Duration::from_secs(1);
/// Après la fin d'une opération : la liste apprend ce qui a changé avant que l'aperçu ne relise.
const AVANT_DE_REPRENDRE: Duration = Duration::from_millis(300);

/// Une opération qui attend ; elle part quand la dernière fenêtre lâche ceci, fermée ou non.
struct Depart {
    operation: u64,
}

impl Drop for Depart {
    fn drop(&mut self) {
        let operation = self.operation;
        // Pas de minuterie : la fenêtre peut se détruire avec le fil. Boucle finie, plus rien n'attend.
        let _ = remettre(move || partir(operation));
    }
}

fn partir(operation: u64) {
    agir_au_chantier(move |chantier| {
        chantier.partir(operation);
        Vec::new()
    });
}

/// Ce qu'une fenêtre doit encore lâcher pour une opération.
pub(super) struct Attendu {
    touches: Vec<PathBuf>,
    _depart: Rc<Depart>,
}

/// Vrai si un aperçu tient ce que l'opération `operation` va toucher : il le lâche, et elle doit attendre
/// `Chantier::partir`. Une fenêtre occupée par son action ne peut pas le dire : elle compte pour oui. C'est
/// le cas de celle qui la demande : l'opération part alors au tour suivant de la boucle, sans rien à lâcher.
pub(crate) fn lacher_avant(operation: u64, touches: &[PathBuf]) -> bool {
    if touches.is_empty() {
        return false;
    }
    let fenetres = FENETRES.with(|r| r.borrow().numeros());
    let tenu = fenetres.iter().any(|&numero| {
        let partage = FENETRES.with(|r| r.borrow().trouver(numero));
        partage.is_some_and(|p| p.try_borrow().map_or(true, |l| l.apercu.tient(touches)))
    });
    if !tenu {
        return false;
    }
    let depart = Rc::new(Depart { operation });
    for numero in fenetres {
        let (depart, touches) = (Rc::clone(&depart), touches.to_vec());
        agir(numero, move |liaison| liaison.lacher(depart, touches));
    }
    slint::Timer::single_shot(AU_PLUS, move || partir(operation));
    true
}

/// L'opération `operation`, qui a attendu, est finie : les aperçus reprennent.
pub(crate) fn reprendre_apres(operation: u64) {
    slint::Timer::single_shot(AVANT_DE_REPRENDRE, move || {
        a_chaque_fenetre(move |liaison| {
            liaison.apercu.reprendre(operation);
            liaison.peindre_l_apercu();
        });
    });
}

impl Liaison {
    fn lacher(&mut self, depart: Rc<Depart>, touches: Vec<PathBuf>) {
        self.apercu.lacher(depart.operation, touches.clone());
        if self.apercu.tient(&touches) {
            journal::debug(format_args!("aperçu : il lâche avant l'opération"));
            self.panneau_apercu.attendus.push(Attendu {
                touches,
                _depart: depart,
            });
        }
        self.peindre_l_apercu();
    }

    /// L'aperçu a peut-être lâché ce qu'une opération attend.
    pub(in crate::liaison) fn verifier_les_attendus(&mut self) {
        let apercu = &self.apercu;
        let attendus = &mut self.panneau_apercu.attendus;
        attendus.retain(|attendu| apercu.tient(&attendu.touches));
    }
}
