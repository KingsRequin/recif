//! Les outils : renommer en lot, compresser et extraire, étiqueter, trouver les doublons, comparer en profondeur.
//! Chacun a son module, qui dit quand il a un sens, et ce que son action fait ; ce fichier seul les
//! nomme au reste de l'appli.

pub(super) mod archives;
pub(crate) mod doublons;
pub(super) mod etiquettes;
mod lot;
pub(crate) mod profondeur;

use recif_core::disposition::Cote;
use recif_ui::FenetrePrincipale;

use super::Liaison;
use super::reglages::Reprise;
use crate::actions::{Action, Contexte};

/// Ce que chaque outil retient d'une fenêtre.
#[derive(Default)]
pub(super) struct Etat {
    pub archives: archives::Etat,
    pub etiquettes: etiquettes::Etat,
    pub profondeur: profondeur::Etat,
    /// La page de réglages, qu'une boîte ouverte depuis elle a remplacée.
    pub reglages: Option<Reprise>,
}

/// Pourquoi l'outil de `action` n'a pas de sens dans le contexte `c` (vide si cela se comprend sans) ; `None` s'il
/// en a un, ou si `action` n'est celle d'aucun.
pub(crate) fn refus(action: Action, c: &Contexte) -> Option<&'static str> {
    match action {
        Action::RenommerEnLot => lot::refus(c),
        Action::Compresser => archives::refus_de_compresser(c),
        Action::ExtraireIci => archives::refus_d_extraire(c),
        Action::Etiqueter => etiquettes::refus(c),
        Action::TrouverLesDoublons => doublons::refus(c),
        Action::ComparerEnProfondeur | Action::ToutLire => profondeur::refus(c),
        _ => None,
    }
}

/// L'action de F2, et de « Renommer » : en lot sur plusieurs éléments.
pub(crate) fn renommer(choisis: usize) -> Action {
    match choisis {
        2.. => Action::RenommerEnLot,
        _ => Action::Renommer,
    }
}

/// Fait l'action d'un outil, déjà jugée possible ([`Liaison::action`]).
pub(super) fn faire(liaison: &mut Liaison, action: Action) {
    #[cfg(test)]
    essais::noter(action);
    match action {
        Action::RenommerEnLot => lot::ouvrir(liaison),
        Action::Compresser => archives::compresser(liaison),
        Action::ExtraireIci => archives::extraire(liaison),
        Action::TrouverLesDoublons => doublons::chercher(liaison),
        Action::ComparerEnProfondeur => profondeur::basculer(liaison),
        Action::ToutLire => profondeur::tout_lire(liaison),
        // Le sous-menu d'`Etiqueter` dit laquelle.
        _ => {}
    }
}

/// Branche les rappels des outils sur la fenêtre `numero`.
pub(super) fn brancher(ui: &FenetrePrincipale, numero: u64) {
    archives::brancher(ui, numero);
    doublons::brancher(ui, numero);
    etiquettes::brancher(ui, numero);
    lot::brancher(ui, numero);
    profondeur::brancher(ui, numero);
}

/// Ce que montre le panneau de ce côté, actif ou non, ou ce qui y est choisi, a pu changer. Appelé souvent : sans rien
/// à faire, un outil n'y coûte rien.
pub(super) fn suivre(liaison: &mut Liaison, cote: Cote) {
    #[cfg(test)]
    essais::noter_un_suivi(cote);
    archives::suivre(liaison);
    liaison.reprendre_la_question();
    etiquettes::suivre(liaison, cote);
}

/// Ce que les outils attendent encore de leurs ouvriers (`attentes::au_repos`).
pub(super) fn attentes(liaison: &Liaison) -> impl Iterator<Item = &'static str> {
    let attentes = [
        archives::attente(liaison),
        doublons::attente(liaison),
        etiquettes::attente(liaison),
        lot::attente(liaison),
        profondeur::attente(liaison),
    ];
    attentes.into_iter().flatten()
}

#[cfg(test)]
pub(crate) mod essais {
    use std::cell::{Cell, RefCell};

    use recif_core::disposition::Cote;

    use crate::actions::Action;

    /// Les actions des outils.
    pub const DES_OUTILS: [Action; 7] = [
        Action::RenommerEnLot,
        Action::Compresser,
        Action::ExtraireIci,
        Action::Etiqueter,
        Action::TrouverLesDoublons,
        Action::ComparerEnProfondeur,
        Action::ToutLire,
    ];

    /// Celles qui ajoutent quelque chose au disque, même d'une page ou des Récents : à côté, sans rien changer.
    pub const AJOUTENT: [Action; 2] = [Action::Compresser, Action::ExtraireIci];

    thread_local! {
        static SUIVIS: RefCell<Vec<Cote>> = const { RefCell::new(Vec::new()) };
        static FAITES: RefCell<Vec<Action>> = const { RefCell::new(Vec::new()) };
        static PREVUS: Cell<usize> = const { Cell::new(0) };
        static LECTURES: Cell<usize> = const { Cell::new(0) };
    }

    pub(super) fn noter_un_suivi(cote: Cote) {
        SUIVIS.with_borrow_mut(|suivis| suivis.push(cote));
    }

    /// Les côtés que les outils ont suivis sur ce fil depuis la dernière fois.
    pub fn suivis() -> Vec<Cote> {
        SUIVIS.take()
    }

    pub(super) fn noter(action: Action) {
        FAITES.with_borrow_mut(|faites| faites.push(action));
    }

    /// Les actions des outils faites sur ce fil depuis la dernière fois.
    pub fn faites() -> Vec<Action> {
        FAITES.take()
    }

    pub(crate) use super::lot::changer_pour_un_essai;

    pub(super) fn noter_une_prevision(noms: usize) {
        PREVUS.set(PREVUS.get() + noms);
    }

    /// Combien de noms d'un renommage en lot ont été prévus sur ce fil depuis la dernière fois.
    pub fn prevus_ici() -> usize {
        PREVUS.take()
    }

    pub(super) fn noter_une_lecture() {
        LECTURES.set(LECTURES.get() + 1);
    }

    /// Combien de fois un renommage en lot a fait lire son dossier depuis la dernière fois.
    pub fn lectures_ici() -> usize {
        LECTURES.take()
    }
}

#[cfg(test)]
mod tests;
