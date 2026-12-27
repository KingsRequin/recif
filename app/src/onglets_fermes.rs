//! Les onglets fermés que Ctrl+Maj+T rouvre, le dernier d'abord (R622) : une seule pile pour
//! toutes les fenêtres, en mémoire. Une fenêtre fermée n'y met rien.

use std::cell::RefCell;
use std::collections::VecDeque;

use recif_core::disposition::Cote;
use recif_core::noms_suivis::Deplacements;

use crate::navigation::decrit::OngletDecrit;

/// Au-delà, le plus ancien est oublié.
const GARDES: usize = 25;

/// Un onglet fermé, et d'où il vient.
#[derive(Debug, Clone, PartialEq)]
pub struct Ferme {
    /// Le numéro de sa fenêtre ; aucune fenêtre n'a [`SANS_FENETRE`].
    pub fenetre: u64,
    pub cote: Cote,
    pub rang: usize,
    pub onglet: OngletDecrit,
}

/// La fenêtre d'un onglet dont la sienne s'est fermée.
const SANS_FENETRE: u64 = 0;

thread_local! {
    /// Du plus ancien au dernier fermé.
    static FERMES: RefCell<VecDeque<Ferme>> = const { RefCell::new(VecDeque::new()) };
}

pub fn retenir(ferme: Ferme) {
    FERMES.with_borrow_mut(|fermes| {
        if fermes.len() == GARDES {
            fermes.pop_front();
        }
        fermes.push_back(ferme);
    });
}

/// Le dernier onglet fermé, qui quitte la pile.
pub fn reprendre() -> Option<Ferme> {
    FERMES.with_borrow_mut(VecDeque::pop_back)
}

/// Récif a renommé ou déplacé des éléments : les onglets fermés suivent, comme les ouverts (R724).
pub fn chemins_deplaces(suivis: &Deplacements) {
    FERMES.with_borrow_mut(|fermes| {
        for ferme in fermes {
            ferme.onglet.chemins_deplaces(suivis);
        }
    });
}

/// La fenêtre `numero` se ferme : ses onglets se rouvriront là où l'on appuie, même si elle resert
/// ensuite sous le même numéro.
pub fn oublier_la_fenetre(numero: u64) {
    FERMES.with_borrow_mut(|fermes| {
        for ferme in fermes.iter_mut().filter(|f| f.fenetre == numero) {
            ferme.fenetre = SANS_FENETRE;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ferme(fenetre: u64, rang: usize) -> Ferme {
        Ferme {
            fenetre,
            cote: Cote::Premier,
            rang,
            onglet: OngletDecrit::default(),
        }
    }

    #[test]
    fn le_dernier_ferme_revient_d_abord_et_25_se_gardent() {
        assert_eq!(reprendre(), None);
        for rang in 0..30 {
            retenir(ferme(1, rang));
        }
        let repris: Vec<usize> = std::iter::from_fn(reprendre).map(|f| f.rang).collect();
        assert_eq!(repris, (5..30).rev().collect::<Vec<_>>());
    }

    #[test]
    fn une_fenetre_fermee_n_est_plus_celle_de_ses_onglets() {
        retenir(ferme(1, 0));
        retenir(ferme(2, 1));
        oublier_la_fenetre(1);
        assert_eq!(reprendre(), Some(ferme(2, 1)));
        assert_eq!(reprendre(), Some(ferme(SANS_FENETRE, 0)));
    }
}
