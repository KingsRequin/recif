//! Ce que la recherche dit à la boîte, espacé : une grande recherche ne noie pas le fil de l'interface.

use std::time::{Duration, Instant};

use recif_core::apercu::Jeton;
use recif_core::doublons::Groupe;

use super::DesDoublons;

/// Le premier message part tout de suite, les suivants à ce pas.
const INTERVALLE: Duration = Duration::from_millis(100);

/// Au plus tant de groupes d'un coup : les ranger parmi cent mille autres tient dans une image de l'écran.
pub(super) const LOT: usize = 200;

/// Dit quand un message de plus peut partir.
#[derive(Default)]
pub(super) struct Cadence(Option<Instant>);

impl Cadence {
    pub(super) fn c_est_l_heure(&mut self) -> bool {
        let trop_tot = (self.0).is_some_and(|dernier| dernier.elapsed() < INTERVALLE);
        if !trop_tot {
            self.0 = Some(Instant::now());
        }
        !trop_tot
    }
}

pub(super) struct Envoi<'a> {
    jeton: &'a Jeton,
    rendre: &'a dyn Fn(DesDoublons),
    cadence: Cadence,
    groupes: Vec<Groupe>,
    pub(super) faits: u64,
    pub(super) total: u64,
    /// Combien de groupes en tout.
    pub(super) trouves: usize,
}

impl<'a> Envoi<'a> {
    pub(super) fn nouveau(jeton: &'a Jeton, rendre: &'a dyn Fn(DesDoublons)) -> Self {
        Self {
            jeton,
            rendre,
            cadence: Cadence::default(),
            groupes: Vec::new(),
            faits: 0,
            total: 0,
            trouves: 0,
        }
    }

    pub(super) fn perime(&self) -> bool {
        self.jeton.perime()
    }

    /// Périmée, la recherche se tait.
    pub(super) fn dire(&self, message: DesDoublons) {
        if !self.perime() {
            (self.rendre)(message);
        }
    }

    pub(super) fn parcours(&mut self, fichiers: usize) {
        if self.cadence.c_est_l_heure() {
            self.dire(DesDoublons::Parcours { fichiers });
        }
    }

    /// Les lectures en sont là, `en_cours` octets du fichier qui se lit compris.
    pub(super) fn lecture(&mut self, en_cours: u64) {
        if self.cadence.c_est_l_heure() {
            self.dire_la_lecture(en_cours);
        }
    }

    fn dire_la_lecture(&mut self, en_cours: u64) {
        self.dire_les_groupes();
        self.dire(DesDoublons::Lecture {
            faits: self.faits + en_cours,
            total: self.total,
        });
    }

    pub(super) fn trouve(&mut self, groupe: Groupe) {
        self.trouves += 1;
        self.groupes.push(groupe);
        if self.groupes.len() >= LOT {
            self.dire_les_groupes();
        }
    }

    fn dire_les_groupes(&mut self) {
        if !self.groupes.is_empty() {
            let groupes = std::mem::take(&mut self.groupes);
            self.dire(DesDoublons::Trouves(groupes));
        }
    }

    /// Dit ce qui attend encore : les derniers groupes, et tout réglé.
    pub(super) fn finir(&mut self) {
        self.dire_la_lecture(0);
    }
}
