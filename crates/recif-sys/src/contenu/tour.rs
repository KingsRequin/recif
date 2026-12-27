//! Un disque ne sert qu'une lecture de contenus à la fois, dans tout Récif : deux à la fois feraient courir la tête
//! d'un disque dur de l'une à l'autre. Un très gros fichier se lit donc en plusieurs parts : entre deux, les autres
//! passent.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use recif_core::apercu::Jeton;

/// Celui qui attend son tour regarde à ce pas s'il est encore attendu.
const PAS: Duration = Duration::from_millis(50);

/// Avant de céder son tour, une lecture le garde au moins ce temps : plus court, la tête courrait d'un fichier à
/// l'autre.
const PART: Duration = Duration::from_millis(100);

/// Qui lit, et qui attend.
struct Tours {
    /// Les volumes où une lecture est en cours.
    occupes: Vec<u64>,
    /// Les volumes voulus par chacun, et son numéro ; le premier arrivé passe d'abord.
    attendent: VecDeque<(u64, Vec<u64>)>,
    prochain: u64,
}

static TOURS: Mutex<Tours> = Mutex::new(Tours {
    occupes: Vec::new(),
    attendent: VecDeque::new(),
    prochain: 0,
});
static CHANGEMENT: Condvar = Condvar::new();

fn tours() -> MutexGuard<'static, Tours> {
    TOURS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn se_croisent(a: &[u64], b: &[u64]) -> bool {
    a.iter().any(|volume| b.contains(volume))
}

impl Tours {
    /// Rien n'occupe ses volumes, et personne ne les attend depuis plus longtemps.
    fn est_a(&self, numero: u64, volumes: &[u64]) -> bool {
        let mut avant = (self.attendent.iter()).take_while(|(autre, _)| *autre != numero);
        !se_croisent(volumes, &self.occupes)
            && !avant.any(|(_, voulus)| se_croisent(volumes, voulus))
    }
}

/// Le tour d'une lecture ; lâché, il passe à une autre.
pub(super) struct Tour {
    volumes: Vec<u64>,
    depuis: Instant,
}

impl Tour {
    /// Attend que tous ces volumes soient libres, et les prend d'un coup : deux lectures qui en veulent deux ne
    /// s'attendent jamais l'une l'autre. `None` si `jeton` se périme avant.
    pub(super) fn prendre(volumes: &[u64], jeton: &Jeton) -> Option<Self> {
        let mut tours = tours();
        let numero = tours.prochain;
        tours.prochain += 1;
        tours.attendent.push_back((numero, volumes.to_vec()));
        let pris = loop {
            if jeton.perime() {
                break false;
            }
            if tours.est_a(numero, volumes) {
                tours.occupes.extend(volumes);
                break true;
            }
            let attente = CHANGEMENT.wait_timeout(tours, PAS);
            tours = attente.unwrap_or_else(PoisonError::into_inner).0;
        };
        tours.attendent.retain(|(autre, _)| *autre != numero);
        drop(tours);
        // Celui qui attendait derrière lui un autre volume peut passer.
        CHANGEMENT.notify_all();
        pris.then(|| Self {
            volumes: volumes.to_vec(),
            depuis: Instant::now(),
        })
    }

    /// Entre deux morceaux : si d'autres attendent et que sa part est faite, les laisse passer et attend de
    /// nouveau. Vrai si le tour a changé de mains : ce qui était vrai des fichiers est à revérifier. `None` si
    /// `jeton` se périme avant.
    pub(super) fn ceder(&mut self, jeton: &Jeton) -> Option<bool> {
        if self.depuis.elapsed() < PART || !self.est_attendu() {
            return Some(false);
        }
        let volumes = self.rendre();
        *self = Self::prendre(&volumes, jeton)?;
        Some(true)
    }

    fn est_attendu(&self) -> bool {
        let tours = tours();
        (tours.attendent.iter()).any(|(_, voulus)| se_croisent(&self.volumes, voulus))
    }

    /// Rend les volumes qu'il tenait. Rendu, il ne tient plus rien : le lâcher ensuite ne prend le tour de personne.
    fn rendre(&mut self) -> Vec<u64> {
        let volumes = std::mem::take(&mut self.volumes);
        (tours().occupes).retain(|volume| !volumes.contains(volume));
        CHANGEMENT.notify_all();
        volumes
    }
}

impl Drop for Tour {
    fn drop(&mut self) {
        self.rendre();
    }
}
