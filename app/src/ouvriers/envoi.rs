//! L'envoi des entrées lues à leur panneau : des lots triés, espacés, jamais trop grands.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use recif_core::entree::Entree;
use recif_core::tri::{Tri, fusionner, trier};

use super::lecture::{DemandeLecture, Lecture};

/// Après le premier lot, montré tout de suite, au plus un envoi par intervalle : un grand
/// dossier arrive en quelques lots, pas en des centaines.
const INTERVALLE: Duration = Duration::from_millis(100);
/// Au-delà de tant d'entrées, une vue à plat espace ses envois : chacun range la liste entière.
const BEAUCOUP: usize = 10_000;
const INTERVALLE_ESPACE: Duration = Duration::from_millis(500);

/// Le plus grand lot : le ranger dans une longue liste tient dans une image de l'écran. Les suivants
/// laissent passer cette image.
const PLUS_GRAND_LOT: usize = 10_000;
const ENTRE_DEUX_MORCEAUX: Duration = Duration::from_millis(16);

/// Ce qu'une lecture, ou le parcours d'une recherche, remet à son panneau : des lots triés, espacés (voir [`INTERVALLE`]).
pub(super) struct Envoi<'a> {
    remettre: Box<dyn Fn(Vec<Entree>) + 'a>,
    a_jour: &'a dyn Fn() -> bool,
    tri: Tri,
    a_plat: bool,
    d_un_bloc: bool,
    tampon: RefCell<Vec<Entree>>,
    dernier: Cell<Option<Instant>>,
    envoyees: Cell<usize>,
}

impl<'a> Envoi<'a> {
    pub(super) fn nouveau(
        demande: &DemandeLecture,
        retour: &'a (dyn Fn(Lecture) + Send + Sync),
        a_jour: &'a dyn Fn() -> bool,
    ) -> Envoi<'a> {
        let (generation, tri) = (demande.generation, demande.tri);
        let remettre = move |entrees| {
            retour(Lecture::Lot {
                generation,
                tri,
                entrees,
            });
        };
        Envoi {
            remettre: Box::new(remettre),
            a_jour,
            tri,
            a_plat: demande.a_plat,
            d_un_bloc: demande.d_un_bloc,
            tampon: RefCell::default(),
            dernier: Cell::default(),
            envoyees: Cell::default(),
        }
    }

    /// Pour ce qu'une recherche trouve peu à peu, espacé comme une vue à plat.
    pub(super) fn d_une_recherche(
        tri: Tri,
        remettre: &'a dyn Fn(Vec<Entree>),
        a_jour: &'a dyn Fn() -> bool,
    ) -> Envoi<'a> {
        Envoi {
            remettre: Box::new(remettre),
            a_jour,
            tri,
            a_plat: true,
            d_un_bloc: false,
            tampon: RefCell::default(),
            dernier: Cell::default(),
            envoyees: Cell::default(),
        }
    }

    pub(super) fn ajouter(&self, lot: Vec<Entree>) {
        self.tampon.borrow_mut().extend(lot);
        self.a_l_heure();
    }

    /// Envoie ce qui attend, si le dernier envoi est assez loin.
    pub(super) fn a_l_heure(&self) {
        let intervalle = intervalle(self.a_plat, self.envoyees.get());
        let trop_tot = |dernier: Instant| dernier.elapsed() < intervalle;
        if !self.d_un_bloc && !self.dernier.get().is_some_and(trop_tot) {
            self.tout_envoyer();
        }
    }

    pub(super) fn tout_envoyer(&self) {
        let Some(mut entrees) = self.ranger(self.tampon.take()) else {
            return;
        };
        if entrees.is_empty() {
            return;
        }
        self.envoyees.set(self.envoyees.get() + entrees.len());
        let plus_grand = if self.d_un_bloc {
            entrees.len()
        } else {
            PLUS_GRAND_LOT
        };
        loop {
            let suite = entrees.split_off(plus_grand.min(entrees.len()));
            (self.remettre)(entrees);
            if suite.is_empty() || !(self.a_jour)() {
                break;
            }
            entrees = suite;
            std::thread::sleep(ENTRE_DEUX_MORCEAUX);
        }
        self.dernier.set(Some(Instant::now()));
    }
}

impl Envoi<'_> {
    /// Trie `entrees` par morceaux, qui se fusionnent : la lecture devenue périmée s'arrête (`None`)
    /// sans attendre le tri de tout le reste.
    fn ranger(&self, mut entrees: Vec<Entree>) -> Option<Vec<Entree>> {
        let mut rangees = Vec::new();
        while !entrees.is_empty() {
            if !(self.a_jour)() {
                return None;
            }
            let suite = entrees.split_off(PLUS_GRAND_LOT.min(entrees.len()));
            trier(&mut entrees, &self.tri);
            fusionner(&mut rangees, entrees, &self.tri);
            entrees = suite;
        }
        Some(rangees)
    }
}

/// Entre deux lots, après `envoyees` entrées.
fn intervalle(a_plat: bool, envoyees: usize) -> Duration {
    if a_plat && envoyees > BEAUCOUP {
        INTERVALLE_ESPACE
    } else {
        INTERVALLE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_lots_d_une_grande_vue_a_plat_s_espacent() {
        let ms = |a_plat, envoyees| intervalle(a_plat, envoyees).as_millis();
        assert_eq!(
            [ms(true, 0), ms(true, 10_000), ms(true, 10_001)],
            [100, 100, 500]
        );
        assert_eq!(ms(false, 50_000), 100);
    }
}
