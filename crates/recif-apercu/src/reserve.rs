//! Ce qu'un lecteur garde d'un fichier à l'autre (les syntaxes et leurs expressions compilées, les
//! polices des SVG) : fait au premier besoin, partagé, et lâché 30 s après le dernier (R501, R508).

use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};
use std::thread;
use std::time::{Duration, Instant};

/// Le temps sans lecture au bout duquel les réserves se lâchent, comme mpv et Office.
const DELAI: Duration = Duration::from_secs(30);

pub(crate) struct Reserve<T> {
    tenue: Mutex<Option<Arc<T>>>,
    faire: fn() -> T,
}

impl<T> Reserve<T> {
    pub(crate) const fn nouvelle(faire: fn() -> T) -> Self {
        Self {
            tenue: Mutex::new(None),
            faire,
        }
    }

    /// Ce qui est gardé, fait s'il ne l'est pas. Un second fil attend le premier plutôt que de le faire
    /// deux fois.
    pub(crate) fn prendre(&self) -> Arc<T> {
        // Rien n'est à moitié fait : empoisonné par un `faire` qui panique, le verrou reste utilisable.
        let mut tenue = self.tenue.lock().unwrap_or_else(PoisonError::into_inner);
        let prise = Arc::clone(tenue.get_or_insert_with(|| Arc::new((self.faire)())));
        drop(tenue);
        servir();
        prise
    }

    /// Lâche ce qui est gardé ; le lecteur qui s'en sert encore le garde jusqu'à sa fin. N'attend jamais :
    /// en train de se faire, il sert à une lecture, et reste.
    pub(crate) fn lacher(&self) {
        // Rendu hors du verrou.
        drop(self.essayer().and_then(|mut tenue| tenue.take()));
    }

    /// Lâche ce qui est gardé si aucune lecture ne s'en sert ; faux si l'une s'en sert.
    pub(crate) fn lacher_si_libre(&self) -> bool {
        let Some(mut tenue) = self.essayer() else {
            return false;
        };
        // Un clone ne se prend que sous le verrou : seul ici, il l'est encore après.
        if tenue.as_ref().is_some_and(|t| Arc::strong_count(t) > 1) {
            return false;
        }
        let libre = tenue.take();
        drop(tenue);
        drop(libre);
        true
    }

    /// Le verrou, sans l'attendre.
    fn essayer(&self) -> Option<MutexGuard<'_, Option<Arc<T>>>> {
        match self.tenue.try_lock() {
            Ok(tenue) => Some(tenue),
            Err(TryLockError::Poisoned(e)) => Some(e.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        }
    }
}

/// Le lâcher à venir : un seul attend à la fois, armé par l'usage.
struct Attente {
    /// Le dernier usage, tant qu'un lâcher est attendu.
    dernier: Option<Instant>,
}

impl Attente {
    /// Une réserve sert ; vrai s'il faut lancer le fil qui lâchera, aucun n'attendant.
    fn servir(&mut self, maintenant: Instant) -> bool {
        self.dernier.replace(maintenant).is_none()
    }

    /// Ce qu'il reste à attendre ; `None` quand il est temps, et plus rien n'est attendu.
    fn reste(&mut self, maintenant: Instant) -> Option<Duration> {
        let ecoule = maintenant.saturating_duration_since(self.dernier?);
        let reste = DELAI.checked_sub(ecoule).filter(|r| !r.is_zero());
        if reste.is_none() {
            self.dernier = None;
        }
        reste
    }
}

static ATTENTE: Mutex<Attente> = Mutex::new(Attente { dernier: None });

fn attente() -> MutexGuard<'static, Attente> {
    ATTENTE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Une réserve vient de servir : toutes se lâcheront [`DELAI`] après le dernier usage. Sur un fil à part :
/// rendre 200 Mo prend 60 ms, et le fil ne vit que d'un usage à son lâcher.
fn servir() {
    if !attente().servir(Instant::now()) {
        return;
    }
    let fil = thread::Builder::new().name("recif-reserves".into());
    if fil.spawn(lacher_apres_l_usage).is_err() {
        // Au prochain usage.
        attente().dernier = None;
    }
}

fn lacher_apres_l_usage() {
    loop {
        // Le verrou ne se tient pas pendant le sommeil.
        let reste = attente().reste(Instant::now());
        if let Some(reste) = reste {
            thread::sleep(reste);
        } else if crate::lacher_les_reserves_libres() || !attente().servir(Instant::now()) {
            // Tout est lâché, ou un usage venu entre-temps a son propre fil. Sinon une lecture dure
            // encore : un délai de plus.
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    #[test]
    fn lachee_la_reserve_rend_sa_memoire_et_se_refait() {
        static FAITES: AtomicU32 = AtomicU32::new(0);
        let reserve = Reserve::nouvelle(|| FAITES.fetch_add(1, Ordering::Relaxed));
        reserve.lacher();
        assert_eq!(
            FAITES.load(Ordering::Relaxed),
            0,
            "rien ne se fait d'avance"
        );
        let premiere = Arc::downgrade(&reserve.prendre());
        assert_eq!(*reserve.prendre(), 0, "gardée d'une lecture à l'autre");
        reserve.lacher();
        assert!(premiere.upgrade().is_none(), "plus rien ne la tient");
        assert_eq!(*reserve.prendre(), 1);
    }

    #[test]
    fn un_lecteur_garde_la_sienne_jusqu_a_sa_fin() {
        let reserve = Reserve::nouvelle(|| 7);
        let en_lecture = reserve.prendre();
        reserve.lacher();
        assert_eq!(*en_lecture, 7);
        assert!(!Arc::ptr_eq(&en_lecture, &reserve.prendre()));
    }

    #[test]
    fn lacher_n_attend_pas_celle_qui_se_fait() {
        let reserve = Reserve::nouvelle(|| 7);
        let occupee = reserve.tenue.lock().unwrap();
        reserve.lacher();
        assert!(!reserve.lacher_si_libre());
        drop(occupee);
        assert_eq!(*reserve.prendre(), 7);
    }

    #[test]
    fn au_repos_la_reserve_attend_la_fin_de_la_lecture() {
        let reserve = Reserve::nouvelle(|| 7);
        assert!(reserve.lacher_si_libre(), "rien à lâcher");
        let en_lecture = reserve.prendre();
        assert!(!reserve.lacher_si_libre());
        assert!(
            Arc::ptr_eq(&en_lecture, &reserve.prendre()),
            "jamais lâchée pendant une lecture"
        );
        let suivie = Arc::downgrade(&en_lecture);
        drop(en_lecture);
        assert!(reserve.lacher_si_libre());
        assert!(suivie.upgrade().is_none(), "plus rien ne la tient");
    }

    #[test]
    fn un_seul_lacher_attend_30_s_apres_le_dernier_usage() {
        let debut = Instant::now();
        let a = |s: u64| debut + Duration::from_secs(s);
        let mut attente = Attente { dernier: None };
        assert!(attente.servir(a(0)), "le premier usage l'arme");
        assert!(!attente.servir(a(20)), "le suivant le repousse");
        assert_eq!(attente.reste(a(30)), Some(Duration::from_secs(20)));
        assert_eq!(attente.reste(a(50)), None);
        assert_eq!(attente.reste(a(51)), None, "rien au repos");
        assert!(attente.servir(a(60)), "et l'usage d'après le réarme");
    }
}
