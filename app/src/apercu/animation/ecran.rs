//! Une appli en plein écran, un jeu surtout, fige les animations de l'aperçu qu'elle couvre. Windows ne
//! prévient pas quand elle vient ou s'en va : la question se repose, tant qu'il y a de quoi animer.

use std::time::Duration;

use crate::exterieur::{self, Exterieur};

/// Le temps qu'une réponse vaut.
const RELIRE: Duration = Duration::from_secs(1);

/// La dernière réponse, et l'heure à laquelle elle a été donnée.
#[derive(Default)]
pub struct Ecran(Option<(Duration, bool)>);

impl Ecran {
    /// Le temps avant de reposer la question si l'écran est pris ; `None` s'il est libre.
    pub(super) fn pris(&mut self, maintenant: Duration) -> Option<Duration> {
        let fraiche = |heure: Duration| (heure..heure + RELIRE).contains(&maintenant);
        let (heure, pris) = (self.0)
            .filter(|(heure, _)| fraiche(*heure))
            .unwrap_or_else(|| (maintenant, exterieur::avec(Exterieur::ecran_pris)));
        self.0 = Some((heure, pris));
        pris.then(|| heure + RELIRE - maintenant)
    }
}
