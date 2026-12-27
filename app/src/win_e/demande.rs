//! Un Win+E, de l'écoute à sa fenêtre. L'interface le « prend » juste avant d'ouvrir ; l'écoute qui se retire sait ainsi
//! ce que Récif montrera, et ne donne que le reste à l'Explorateur.

use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use recif_sys::win_e::{Numero, Ordre as OrdreDesGestes};

use super::veilleur::Ordre;

/// Plus vieux, il est trop tard pour commencer une fenêtre : l'Explorateur s'ouvre au bout d'une seconde (R1414).
pub const FRAICHEUR: Duration = Duration::from_millis(800);

/// Plus vieux, il est trop tard pour montrer celle qui a commencé : l'écoute ne l'apprendrait pas avant d'ouvrir
/// l'Explorateur.
pub const TROP_TARD: Duration = Duration::from_millis(950);

/// Une écoute, de sa pose à son retrait.
pub struct Pose {
    pub ordre: OrdreDesGestes,
    prises: Mutex<Prises>,
}

#[derive(Default)]
struct Prises {
    /// L'écoute se retire : plus rien ne se prend.
    finie: bool,
    /// Récif ouvre leur fenêtre.
    numeros: Vec<Numero>,
}

impl Pose {
    pub fn nouvelle(ordre: OrdreDesGestes) -> Self {
        Self {
            ordre,
            prises: Mutex::default(),
        }
    }

    fn prises(&self) -> MutexGuard<'_, Prises> {
        self.prises.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn prendre(&self, numero: Numero) -> bool {
        let mut prises = self.prises();
        if !prises.finie && !prises.numeros.contains(&numero) {
            prises.numeros.push(numero);
        }
        !prises.finie
    }

    /// Montrée, ou laissée à l'Explorateur.
    pub fn oublier(&self, numero: Numero) {
        self.prises().numeros.retain(|prise| *prise != numero);
    }

    /// Plus rien ne se prend ; rend ce que Récif ouvre encore.
    pub fn finir(&self) -> Vec<Numero> {
        let mut prises = self.prises();
        prises.finie = true;
        std::mem::take(&mut prises.numeros)
    }
}

pub struct Demande {
    numero: Numero,
    quand: Instant,
    pose: Arc<Pose>,
    ordres: Sender<Ordre>,
}

impl Demande {
    pub(super) fn nouvelle(numero: Numero, pose: Arc<Pose>, ordres: Sender<Ordre>) -> Self {
        Self {
            numero,
            quand: Instant::now(),
            pose,
            ordres,
        }
    }

    /// L'instant du Win+E.
    pub fn quand(&self) -> Instant {
        self.quand
    }

    /// Dans quel ordre la touche neutre et la demande sont parties.
    pub fn ordre(&self) -> OrdreDesGestes {
        self.pose.ordre
    }

    /// Récif va la montrer. Faux si elle est à jeter : trop vieille, ou son écoute se retire ; l'Explorateur s'en charge.
    pub fn prendre(&self) -> bool {
        self.quand.elapsed() < FRAICHEUR && self.pose.prendre(self.numero)
    }

    /// L'Explorateur s'ouvre à sa place. Jamais si l'écoute s'est retirée avec elle : elle n'attend plus que Récif.
    pub fn trop_tard(&self) -> bool {
        self.quand.elapsed() >= TROP_TARD && !self.pose.prises().finie
    }

    /// Prise, mais sa fenêtre ne viendra pas : à l'Explorateur.
    pub fn rendre(&self) {
        self.pose.oublier(self.numero);
    }

    /// Sa fenêtre se voit.
    pub fn montree(&self) {
        let pose = Arc::clone(&self.pose);
        let _ = self.ordres.send(Ordre::Montree(pose, self.numero));
    }

    #[cfg(test)]
    pub fn vieillir(&mut self, duree: Duration) {
        self.quand -= duree;
    }
}
