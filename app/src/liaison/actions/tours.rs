//! Les suites d'un gros lot, remises aux fenêtres en plusieurs tours de la boucle d'événements : la fin
//! d'un déplacement de 10 000 fichiers tenait le fil de l'interface 95 à 150 ms d'un seul bloc. L'ordre des
//! suites ne change pas, même si le chantier en donne d'autres entre deux tours.

use std::cell::RefCell;
use std::collections::VecDeque;

use crate::actions::chantier::Suite;

/// Au-delà, des suites ne s'appliquent plus d'un bloc.
const GROS_LOT: usize = 1_000;

thread_local! {
    static ATTENTE: RefCell<Attente> = const { RefCell::new(Attente(VecDeque::new())) };
}

/// Les suites qui attendent leur tour.
#[derive(Default)]
struct Attente(VecDeque<Suite>);

/// Ce que devient ce que le chantier vient de donner.
#[derive(Debug)]
pub(super) enum Sort {
    /// À appliquer tout de suite.
    Maintenant(Vec<Suite>),
    /// Gardé : un tour est à demander.
    DemanderUnTour,
    /// Gardé, derrière des suites dont le tour est déjà demandé.
    Garde,
}

pub(super) fn recevoir(suites: Vec<Suite>) -> Sort {
    ATTENTE.with_borrow_mut(|attente| attente.recevoir(suites))
}

/// Les suites d'un tour, et vrai s'il en faut un autre.
pub(super) fn prendre_un_tour() -> (Vec<Suite>, bool) {
    ATTENTE.with_borrow_mut(Attente::prendre_un_tour)
}

/// Toutes les suites qui attendent : le tour déjà demandé n'aura plus rien.
pub(super) fn tout_prendre() -> Vec<Suite> {
    ATTENTE.with_borrow_mut(|attente| std::mem::take(&mut attente.0).into())
}

pub(super) fn en_attente() -> bool {
    ATTENTE.with_borrow(|attente| !attente.0.is_empty())
}

impl Attente {
    fn recevoir(&mut self, suites: Vec<Suite>) -> Sort {
        let deja = !self.0.is_empty();
        if !deja && suites.len() <= GROS_LOT {
            return Sort::Maintenant(suites);
        }
        self.0.extend(suites);
        if deja {
            Sort::Garde
        } else {
            Sort::DemanderUnTour
        }
    }

    /// Un tour ne finit jamais entre deux déplacements qui se suivent : les fenêtres les rangent une fois
    /// (R1101). Ce qui les précède part alors avant eux ; s'ils ouvrent le tour, ils partent tous.
    fn prendre_un_tour(&mut self) -> (Vec<Suite>, bool) {
        let deplace = |suite: &Suite| matches!(suite, Suite::Deplace { .. });
        let mut pris = self.0.len().min(GROS_LOT);
        if self.0.get(pris).is_some_and(deplace) {
            let avant = self.0.iter().take(pris);
            pris -= avant.rev().take_while(|suite| deplace(suite)).count();
            if pris == 0 {
                pris = self.0.iter().take_while(|suite| deplace(suite)).count();
            }
        }
        let tour = self.0.drain(..pris).collect();
        (tour, !self.0.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deplacements(nombre: usize) -> impl Iterator<Item = Suite> {
        (0..nombre).map(|i| Suite::Deplace {
            ancien: format!(r"C:\a\{i}").into(),
            nouveau: format!(r"C:\b\{i}").into(),
        })
    }

    #[test]
    fn des_deplacements_qui_se_suivent_ne_se_coupent_pas() {
        // Le nombre de déplacements de chaque tour, et ce que le tour a d'autre.
        let tours = |suites: Vec<Suite>| {
            let mut attente = Attente(suites.into());
            let mut tours = Vec::new();
            loop {
                let (tour, encore) = attente.prendre_un_tour();
                let deplaces = |s: &&Suite| matches!(s, Suite::Deplace { .. });
                let ranges = tour.iter().filter(deplaces).count();
                tours.push((ranges, tour.len() - ranges));
                if !encore {
                    return tours;
                }
            }
        };
        // Un dépôt se dit fini avant ce qu'il a déplacé.
        let depot = [progression(1)].into_iter().chain(deplacements(10_000));
        assert_eq!(tours(depot.collect()), [(0, 1), (10_000, 0)]);
        // Peu nombreux, mais à cheval sur la fin d'un tour.
        let a_cheval = (0..900).map(progression).chain(deplacements(500));
        let a_cheval = a_cheval.chain((0..700).map(progression));
        assert_eq!(tours(a_cheval.collect()), [(0, 900), (500, 500), (0, 200)]);
    }

    fn progression(fenetre: u64) -> Suite {
        Suite::Progression { fenetre }
    }

    #[test]
    fn un_petit_lot_s_applique_aussitot() {
        let mut attente = Attente::default();
        let suites = deplacements(3).chain([progression(1)]).collect();
        let sort = attente.recevoir(suites);
        assert!(matches!(sort, Sort::Maintenant(suites) if suites.len() == 4));
        assert!(attente.0.is_empty());
    }

    #[test]
    fn un_gros_lot_part_en_plusieurs_tours_dans_l_ordre() {
        let mut attente = Attente::default();
        let lot = deplacements(10_000).chain([progression(1), progression(2)]);
        assert!(matches!(
            attente.recevoir(lot.collect()),
            Sort::DemanderUnTour
        ));
        // Une autre nouvelle du chantier, avant le premier tour : elle passe derrière.
        assert!(matches!(
            attente.recevoir(vec![progression(3)]),
            Sort::Garde
        ));

        let (tour, encore) = attente.prendre_un_tour();
        assert_eq!((tour.len(), encore), (10_000, true));
        assert!(tour.iter().all(|s| matches!(s, Suite::Deplace { .. })));
        let (tour, encore) = attente.prendre_un_tour();
        let fenetres: Vec<u64> = (tour.iter())
            .map(|suite| match suite {
                Suite::Progression { fenetre } => *fenetre,
                autre => panic!("{autre:?}"),
            })
            .collect();
        assert_eq!((fenetres, encore), (vec![1, 2, 3], false));
        // Tout est parti : la suivante n'attend plus.
        assert!(matches!(
            attente.recevoir(vec![progression(4)]),
            Sort::Maintenant(_)
        ));
    }
}
