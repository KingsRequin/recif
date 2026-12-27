//! Ce que les fenêtres montrent d'une version prête (R3003) : la ligne au bas de la barre latérale
//! (`app/ui/mise-a-jour.slint`), et « Redémarrer Récif », éteint tant qu'un redémarrage couperait quelque chose.
//!
//! Ce qui retient se relève hors de tout emprunt : une fenêtre prise compterait pour occupée. Le relevé se garde ici, et les
//! fenêtres le montrent.

use std::cell::{Cell, RefCell};
use std::time::Duration;

use recif_ui::{FenetrePrincipale, MiseAJourUi};
use slint::{ComponentHandle, Timer};

use super::{Liaison, a_chaque_fenetre, avis};
use crate::exterieur;
use crate::maj::{self, Demande, Etat, Version};

/// Une version prête.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Prete {
    pub version: Version,
    /// Pourquoi « Redémarrer Récif » est éteint ; vide : il est allumé.
    pub refus: String,
}

thread_local! {
    static PRETE: RefCell<Option<Prete>> = const { RefCell::new(None) };
    /// Le relevé est demandé, et se fera au tour suivant.
    static DEMANDE: Cell<bool> = const { Cell::new(false) };
}

/// Telle qu'au dernier relevé.
pub(super) fn prete() -> Option<Prete> {
    PRETE.with_borrow(Clone::clone)
}

fn relever() -> Option<Prete> {
    let vue = maj::vue();
    let version = match vue.etat {
        Etat::Prete(version) | Etat::Echange(version) => version,
        Etat::Cherche | Etat::Telecharge(_) => vue.prete?,
        _ => return None,
    };
    let refus = maj::bouton().err().unwrap_or_default();
    Some(Prete { version, refus })
}

/// L'état de la mise à jour a changé, ou ce qui retient un redémarrage : chaque fenêtre suit, au tour suivant de la boucle.
pub(crate) fn mise_a_jour_changee() {
    if DEMANDE.replace(true) {
        return;
    }
    Timer::single_shot(Duration::ZERO, || {
        DEMANDE.set(false);
        PRETE.set(relever());
        a_chaque_fenetre(|liaison| {
            liaison.poser_la_mise_a_jour();
            liaison.remontrer_les_reglages();
        });
    });
}

/// Une boîte, un nom ou une opération vient de commencer ou de finir : le bouton suit, s'il se montre.
pub(crate) fn regarder() {
    if PRETE.with_borrow(Option::is_some) {
        mise_a_jour_changee();
    }
}

/// « Redémarrer Récif », cliqué dans la fenêtre `numero`. Ce qui retient a pu commencer depuis le dernier relevé : il se
/// revoit, et se dit.
pub(super) fn redemarrer(numero: u64) {
    Timer::single_shot(Duration::ZERO, move || match maj::bouton() {
        Ok(()) => exterieur::avec(|e| e.mettre_a_jour(Demande::Redemarrer)),
        Err(refus) => {
            avis::dire(numero, refus);
            mise_a_jour_changee();
        }
    });
}

pub(super) fn brancher(ui: &FenetrePrincipale, numero: u64) {
    let maj = ui.global::<MiseAJourUi>();
    maj.on_regarder(regarder);
    maj.on_redemarrer(move || redemarrer(numero));
}

impl Liaison {
    pub(super) fn poser_la_mise_a_jour(&self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let maj = ui.global::<MiseAJourUi>();
        let (version, refus) = prete().map_or_else(Default::default, |prete| {
            (prete.version.to_string(), prete.refus)
        });
        maj.set_prete(version.into());
        maj.set_refus(refus.into());
    }
}
