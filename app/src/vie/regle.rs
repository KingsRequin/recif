//! La règle des 5 minutes (conception, 6.9 et partie 4) : quand tout est caché depuis 5 minutes,
//! les caches se vident ; si la mémoire dépasse encore le seuil, la fenêtre cachée est détruite,
//! et l'affichage qui suit le dit (R33).

use std::time::Duration;

use recif_sys::systeme;

use super::{Vie, avec_vie};
use crate::ailleurs;
use crate::journal::{self, mo};
use crate::liaison;

/// Au-delà, toutes fenêtres cachées, la fenêtre gardée prête est détruite (conception, 4).
const SEUIL_MEMOIRE: u64 = 80 * 1024 * 1024;
/// Le temps où tout est caché au bout duquel les caches se vident, puis la fenêtre cachée est
/// détruite si la mémoire reste au-delà du seuil.
pub(super) const DELAI_REGLE: Duration = Duration::from_secs(5 * 60);

/// Ce que fait la règle des 5 minutes, une fois les caches vidés.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SuiteDeLaRegle {
    /// Une fenêtre s'est montrée entre-temps : rien, sans lire la mémoire.
    Rien,
    /// La fenêtre cachée reste prête, caches vidés ; la mémoire privée lue (`None` si
    /// illisible).
    Garder(Option<u64>),
    /// La mémoire privée lue dépasse encore le seuil : les fenêtres cachées sont détruites.
    Detruire(u64),
}

/// La suite de la règle des 5 minutes (conception, partie 4) : `une_visible` si une fenêtre
/// s'est montrée, `memoire` ce qui lit la mémoire privée après la vidange, appelé seulement si
/// rien ne se voit. Le seuil seul décide, quel que soit le moteur. Une mémoire illisible ne fait rien
/// détruire.
fn suite_de_la_regle(une_visible: bool, memoire: impl FnOnce() -> Option<u64>) -> SuiteDeLaRegle {
    if une_visible {
        return SuiteDeLaRegle::Rien;
    }
    match memoire() {
        Some(m) if m > SEUIL_MEMOIRE => SuiteDeLaRegle::Detruire(m),
        lue => SuiteDeLaRegle::Garder(lue),
    }
}

/// Ce que la barre d'état dit de la fenêtre recréée après la règle des 5 minutes (R33).
pub(super) fn avis_de_recreation(ms: f64) -> String {
    format!(
        "Fenêtre recréée en {} ms : libérée après 5 minutes cachée",
        ms.round() as u64
    )
}

impl Vie {
    /// La règle des 5 minutes : rien ne s'est montré, les caches des fenêtres cachées se vident, et ce que
    /// les lecteurs de l'aperçu gardent pour toutes (R501).
    /// La mémoire se relit au tour suivant de la boucle, une fois la vidange faite.
    pub(super) fn regle_des_5_minutes(&mut self) {
        if self.fenetres.iter().any(|f| f.visible) {
            return;
        }
        let avant = systeme::memoire_privee();
        for f in &self.fenetres {
            liaison::vider_caches(f.numero);
        }
        recif_apercu::lacher_les_reserves();
        slint::Timer::single_shot(Duration::ZERO, move || {
            avec_vie(move |vie| vie.apres_la_vidange(avant));
        });
    }

    /// Les caches sont vidés : la fenêtre cachée reste prête, sauf si la mémoire dépasse encore
    /// le seuil ; elle est alors détruite.
    fn apres_la_vidange(&mut self, avant: Option<u64>) {
        let une_visible = self.fenetres.iter().any(|f| f.visible);
        if !une_visible {
            ailleurs::lacher_les_apercus();
        }
        let apres = match suite_de_la_regle(une_visible, systeme::memoire_privee) {
            SuiteDeLaRegle::Rien => return,
            SuiteDeLaRegle::Garder(apres) => {
                self.caches_vides = true;
                journal::info(format_args!(
                    "Règle des 5 minutes : caches vidés, mémoire privée {} puis {} ; fenêtre \
                     gardée prête",
                    mo(avant),
                    mo(apres)
                ));
                return;
            }
            SuiteDeLaRegle::Detruire(apres) => Some(apres),
        };
        let cachees = std::mem::take(&mut self.fenetres);
        let nombre = cachees.len();
        for fenetre in cachees {
            self.lacher(fenetre);
        }
        self.detruite_par_la_regle = nombre > 0;
        journal::info(format_args!(
            "Règle des 5 minutes : caches vidés, mémoire privée {} puis {}, au-delà de 80 Mo : \
             {nombre} fenêtre(s) cachée(s) détruite(s), mémoire privée {}",
            mo(avant),
            mo(apres),
            mo(systeme::memoire_privee())
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn avis_de_la_fenetre_recreee() {
        assert_eq!(
            avis_de_recreation(231.6),
            "Fenêtre recréée en 232 ms : libérée après 5 minutes cachée"
        );
    }

    #[test]
    fn regle_des_5_minutes_detruit_seulement_au_dela_du_seuil() {
        let mo = |m: u64| m * 1024 * 1024;
        let lue = |m: u64| move || Some(mo(m));
        // Moteur logiciel (mesuré : 19,3 Mo après la vidange, 42,6 Mo au plus) :
        // caches vidés, la fenêtre reste prête.
        assert_eq!(
            suite_de_la_regle(false, lue(19)),
            SuiteDeLaRegle::Garder(Some(mo(19)))
        );
        assert_eq!(
            suite_de_la_regle(false, lue(43)),
            SuiteDeLaRegle::Garder(Some(mo(43)))
        );
        assert_eq!(
            suite_de_la_regle(false, || Some(SEUIL_MEMOIRE)),
            SuiteDeLaRegle::Garder(Some(SEUIL_MEMOIRE))
        );
        // Au-delà du seuil (FemtoVG : 157,3 Mo) : détruite.
        assert_eq!(
            suite_de_la_regle(false, || Some(SEUIL_MEMOIRE + 1)),
            SuiteDeLaRegle::Detruire(SEUIL_MEMOIRE + 1)
        );
        assert_eq!(
            suite_de_la_regle(false, lue(157)),
            SuiteDeLaRegle::Detruire(mo(157))
        );
        // Une fenêtre montrée entre-temps : rien, et la mémoire n'est pas lue.
        assert_eq!(
            suite_de_la_regle(true, || panic!("mémoire lue pour rien")),
            SuiteDeLaRegle::Rien
        );
        // Mémoire illisible : rien ne se détruit sur un doute.
        assert_eq!(
            suite_de_la_regle(false, || None),
            SuiteDeLaRegle::Garder(None)
        );
    }
}
