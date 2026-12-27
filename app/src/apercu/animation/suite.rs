//! La suite d'une animation trop lourde pour se garder (R267) : un ouvrier compose d'avance quelques
//! images, l'aperçu en prend une à chaque échéance. En retard, l'image montrée reste ; aucune ne se
//! saute. L'ouvrier naît quand l'animation se voit, et finit dès qu'elle ne se voit plus ou s'arrête ;
//! reprise, elle repart de sa première image.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use recif_apercu::animation::{Deroulement, Source};
use slint::{Rgba8Pixel, SharedPixelBuffer};

use super::Defilement;
use crate::apercu::image::tampon;
use crate::incidents::signaler;

type Trame = SharedPixelBuffer<Rgba8Pixel>;
type Naissance = Box<dyn Fn(&Source) -> io::Result<Deroulement<Trame>> + Send>;

/// Le temps avant de revoir ce qui tarde : voir [`revoir`].
const REVOIR_AU_MOINS: Duration = Duration::from_millis(15);
const REVOIR_AU_PLUS: Duration = Duration::from_millis(250);

/// Le temps avant de revoir si une image en retard de `retard` est prête, ou si un ouvrier arrêté depuis
/// `retard` est parti : autant que ce retard, entre
/// deux bornes. Un disque qui ne répond plus ne fait pas tourner l'interface.
fn revoir(retard: Duration) -> Duration {
    retard.clamp(REVOIR_AU_MOINS, REVOIR_AU_PLUS)
}

pub struct Suite {
    source: Source,
    /// Fait naître l'ouvrier.
    naitre: Naissance,
    /// `None` tant que l'animation n'a pas commencé, ou une fois arrêtée.
    ouvrier: Option<Deroulement<Trame>>,
    /// L'image posée et son délai ; `None`, la première, que l'animation garde.
    montree: Option<(Trame, u32)>,
    /// Plus d'image à venir pour ce contenu : le GIF ne se lit plus, ou l'ouvrier n'a pas pu naître.
    finie: bool,
}

impl Suite {
    pub fn nouvelle(source: Source) -> Self {
        Self {
            source,
            naitre: Box::new(|source| source.derouler(tampon)),
            ouvrier: None,
            montree: None,
            finie: false,
        }
    }

    /// Pose une autre naissance : un ouvrier qui échoue, ou que l'essai retient.
    #[cfg(test)]
    pub fn naitre_par(&mut self, naitre: Naissance) {
        self.naitre = naitre;
    }

    pub fn montree(&self) -> Option<&Trame> {
        self.montree.as_ref().map(|(trame, _)| trame)
    }

    /// Vrai si l'image suivante n'est pas prête, et qu'un ouvrier la compose.
    pub fn a_sec(&self) -> bool {
        self.ouvrier.as_ref().is_some_and(Deroulement::a_sec)
    }

    pub(super) fn est_finie(&self) -> bool {
        self.finie
    }

    /// Vrai si son ouvrier peut tenir ouvert un fichier que désigne `touche`.
    pub fn tient(&self, touche: impl Fn(&Path) -> bool) -> bool {
        self.ouvrier.as_ref().is_some_and(|o| !o.est_fini()) && touche(self.source.chemin())
    }

    /// Passe à l'image suivante si son heure est venue et qu'elle est prête, et rend le temps avant de
    /// revenir ; `None` quand il n'y en aura plus. `premiere_ms` est le délai de la première image.
    pub(super) fn avancer(
        &mut self,
        defilement: &mut Defilement,
        premiere_ms: u32,
        maintenant: Duration,
    ) -> Option<Duration> {
        if self.finie {
            return None;
        }
        let ouvrier = match &self.ouvrier {
            Some(ouvrier) => ouvrier,
            None => {
                self.montree = None;
                defilement.debut = maintenant;
                match (self.naitre)(&self.source) {
                    Ok(ne) => self.ouvrier.insert(ne),
                    Err(e) => {
                        signaler(format_args!("L'ouvrier d'un GIF n'a pas pu naître : {e}"));
                        self.finie = true;
                        return None;
                    }
                }
            }
        };
        let duree = |ms: u32| Duration::from_millis(ms.into());
        let delai_ms = self.montree.as_ref().map_or(premiere_ms, |(_, ms)| *ms);
        let echeance = defilement.debut + duree(delai_ms);
        if maintenant < echeance {
            return Some(echeance - maintenant);
        }
        // Lu avant de prendre : une image posée entre les deux ne se perd pas.
        let fini = ouvrier.est_fini();
        let Some(suivante) = ouvrier.prendre() else {
            self.finie = fini;
            return (!fini).then(|| revoir(maintenant - echeance));
        };
        // Un petit retard se rattrape sur cette image ; au-delà d'elle, la cadence repart d'ici.
        let duree = duree(suivante.1);
        defilement.debut = if maintenant < echeance + duree {
            echeance
        } else {
            maintenant
        };
        self.montree = Some(suivante);
        Some(defilement.debut + duree - maintenant)
    }

    /// Arrête l'ouvrier, l'image posée restant : il est à garder, avec le fichier qu'il lit, jusqu'à ce
    /// qu'il l'ait lâché.
    pub(super) fn arreter(&mut self, maintenant: Duration) -> Option<Partante> {
        let ouvrier = self.ouvrier.take()?;
        ouvrier.arreter();
        Some(Partante {
            chemin: self.source.chemin().to_path_buf(),
            ouvrier,
            depuis: maintenant,
        })
    }

    /// Revient à la première image.
    pub(super) fn revenir(&mut self) {
        self.montree = None;
    }
}

/// Un ouvrier arrêté, qui n'a peut-être pas encore lâché son fichier.
pub struct Partante {
    chemin: PathBuf,
    ouvrier: Deroulement<Trame>,
    /// L'heure de son arrêt.
    depuis: Duration,
}

impl Partante {
    pub fn est_partie(&self) -> bool {
        self.ouvrier.est_fini()
    }

    /// Le temps avant de revoir si elle est partie.
    pub(super) fn revoir(&self, maintenant: Duration) -> Duration {
        revoir(maintenant.saturating_sub(self.depuis))
    }

    /// Vrai si elle peut tenir ouvert un fichier que désigne `touche`.
    pub fn tient(&self, touche: impl Fn(&Path) -> bool) -> bool {
        !self.est_partie() && touche(&self.chemin)
    }
}

#[cfg(test)]
mod tests;
