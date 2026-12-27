//! Ce qu'un téléphone lit à la fois : deux fichiers au plus, miniatures et aperçu ensemble. L'aperçu passe devant : dès qu'il en
//! veut un, une des deux miniatures en route s'arrête et lui laisse la place.

use std::cell::Cell;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use recif_core::apercu::Jeton;

const AU_PLUS: usize = 2;
/// Rien ne réveille un jeton périmé : qui attend le regarde à ce rythme.
const RELIRE_LE_JETON: Duration = Duration::from_millis(100);

#[derive(Default)]
struct Etat {
    /// L'aperçu lit, ou attend de lire : ses demandes se suivent sur une seule session, et il n'en lit qu'une.
    apercus: usize,
    miniatures: usize,
    /// Celles qui s'arrêtent pour lui.
    cedent: usize,
}

/// Les places d'un hôte, pour toutes les fenêtres.
#[derive(Default)]
pub struct Places {
    etat: Mutex<Etat>,
    libre: Condvar,
}

impl Places {
    fn etat(&self) -> MutexGuard<'_, Etat> {
        self.etat.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Attend que `libre` soit vrai ; `None` si `jeton` est périmé avant.
    fn attendre(
        &self,
        jeton: &Jeton,
        libre: impl Fn(&Etat) -> bool,
    ) -> Option<MutexGuard<'_, Etat>> {
        let mut etat = self.etat();
        loop {
            if jeton.perime() {
                return None;
            }
            if libre(&etat) {
                return Some(etat);
            }
            let attente = self.libre.wait_timeout(etat, RELIRE_LE_JETON);
            etat = attente.unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    /// La place de l'aperçu, qu'une miniature lui laisse s'il le faut ; `None` si `jeton` est périmé avant.
    pub fn apercu(&self, jeton: &Jeton) -> Option<PlaceDeLApercu<'_>> {
        self.etat().apercus += 1;
        let place = PlaceDeLApercu(self);
        drop(self.attendre(jeton, |etat| etat.miniatures < AU_PLUS)?);
        Some(place)
    }

    /// La place d'une miniature, qui attend l'aperçu ; `None` si `jeton` est périmé avant.
    pub fn miniature(&self, jeton: &Jeton) -> Option<PlaceDUneMiniature<'_>> {
        let prises = |etat: &Etat| etat.miniatures + etat.apercus.min(1);
        let mut etat = self.attendre(jeton, |etat| prises(etat) < AU_PLUS)?;
        etat.miniatures += 1;
        Some(PlaceDUneMiniature {
            places: self,
            cede: Cell::new(false),
        })
    }

    #[cfg(test)]
    pub fn l_apercu_est_annonce(&self) -> bool {
        self.etat().apercus > 0
    }

    #[cfg(test)]
    pub fn miniatures_en_route(&self) -> usize {
        self.etat().miniatures
    }
}

/// Tenue, l'aperçu lit, ou va lire.
pub struct PlaceDeLApercu<'a>(&'a Places);

impl Drop for PlaceDeLApercu<'_> {
    fn drop(&mut self) {
        self.0.etat().apercus -= 1;
        self.0.libre.notify_all();
    }
}

/// Tenue, une miniature se lit.
pub struct PlaceDUneMiniature<'a> {
    places: &'a Places,
    cede: Cell<bool>,
}

impl PlaceDUneMiniature<'_> {
    /// Vrai si l'aperçu attend cette place : à elle de s'arrêter. Une seule le fait.
    pub fn doit_ceder(&self) -> bool {
        let mut etat = self.places.etat();
        if !self.cede.get() && etat.apercus > 0 && etat.miniatures - etat.cedent >= AU_PLUS {
            etat.cedent += 1;
            self.cede.set(true);
        }
        self.cede.get()
    }

    pub fn a_cede(&self) -> bool {
        self.cede.get()
    }
}

impl Drop for PlaceDUneMiniature<'_> {
    fn drop(&mut self) {
        let mut etat = self.places.etat();
        etat.miniatures -= 1;
        etat.cedent -= usize::from(self.cede.get());
        drop(etat);
        self.places.libre.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::thread;

    use super::*;

    fn jeton() -> Jeton {
        Jeton::new(Arc::default(), 0)
    }

    #[test]
    fn l_apercu_prend_la_place_d_une_miniature_et_d_une_seule() {
        let places = Places::default();
        let une = places.miniature(&jeton()).unwrap();
        let autre = places.miniature(&jeton()).unwrap();
        assert!(!une.doit_ceder(), "personne n'attend");
        // Rien ne s'affirme tant qu'un fil attend : l'essai ne finirait pas.
        let (cedent, trop_tot, a_deux) = thread::scope(|fils| {
            let apercu = fils.spawn(|| {
                places
                    .apercu(&jeton())
                    .map(|_| places.miniatures_en_route())
            });
            while !places.l_apercu_est_annonce() && !apercu.is_finished() {
                thread::yield_now();
            }
            let cedent = (une.doit_ceder(), une.a_cede(), autre.doit_ceder());
            let trop_tot = apercu.is_finished();
            drop(une);
            (cedent, trop_tot, apercu.join().unwrap())
        });
        assert_eq!(cedent, (true, true, false));
        assert!(!trop_tot, "elle se lisait encore");
        assert_eq!(a_deux, Some(1));
        // Il a fini : l'autre place se rend.
        assert!(!autre.doit_ceder());
        assert!(places.miniature(&jeton()).is_some());
    }

    #[test]
    fn une_miniature_attend_l_apercu_et_se_laisse_arreter() {
        let places = Places::default();
        let _apercu = places.apercu(&jeton()).unwrap();
        let _une = places.miniature(&jeton()).unwrap();
        let courante = Arc::new(AtomicU64::new(1));
        let attendue = Jeton::new(Arc::clone(&courante), 1);
        let servie = thread::scope(|fils| {
            let (envoi, elle_demande) = std::sync::mpsc::channel();
            let (places, attendue) = (&places, &attendue);
            let seconde = fils.spawn(move || {
                let _ = envoi.send(());
                places.miniature(attendue).is_some()
            });
            let _ = elle_demande.recv();
            thread::sleep(Duration::from_millis(200));
            courante.store(2, Ordering::Release);
            seconde.join().unwrap()
        });
        assert!(!servie, "il n'y avait pas de place");
        assert_eq!(places.miniatures_en_route(), 1);
    }
}
