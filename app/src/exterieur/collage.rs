//! Le presse-papiers des lieux distants : ce qui y est copié ou coupé n'est lisible que de Récif (R2221). Et ce qui se lit du
//! presse-papiers, sur un ouvrier.

use std::io;
use std::sync::mpsc;

use recif_core::distant::Poses;
use recif_sys::donnees::{ErreurPressePapiers, donnees_d_ailleurs};
use recif_sys::{depot, presse_papiers};

use super::{DELAI_PRESSE_PAPIERS, Exterieur, Fictif};
use crate::ouvriers::{Retour, lancer};

/// Ce que dit le format privé : `None` s'il n'est pas là.
pub type LectureDAilleurs = Result<Option<Relues>, ErreurPressePapiers>;

/// Le format privé, relu.
#[derive(Clone, Debug, PartialEq)]
pub enum Relues {
    Poses(Poses),
    /// Récif, dans cette version, n'a pas écrit cela.
    Inconnues,
}

impl Relues {
    fn de(octets: &[u8]) -> Self {
        Poses::lire(octets).map_or(Self::Inconnues, Self::Poses)
    }
}

const TROP: &str = "il y a trop d'éléments à la fois";

impl Exterieur {
    /// Pose ces éléments distants sur le presse-papiers, à la place de tout ce qu'il portait.
    pub fn copier_d_ailleurs(&self, poses: &Poses) -> Result<(), ErreurPressePapiers> {
        let octets = poses.ecrire();
        let octets = octets.ok_or_else(|| ErreurPressePapiers::Autre(TROP.to_owned()))?;
        match self {
            Exterieur::Reel => presse_papiers::poser(donnees_d_ailleurs(&octets)?),
            Exterieur::Fictif(fictif) => fictif.ecrire_d_ailleurs(octets),
        }
    }

    /// Vrai si le presse-papiers annonce des éléments distants, sans rien y lire.
    pub fn a_du_distant(&self) -> bool {
        match self {
            Exterieur::Reel => presse_papiers::a_du_distant(),
            Exterieur::Fictif(fictif) => fictif.poses.borrow().is_some(),
        }
    }

    /// Lit les éléments distants du presse-papiers, comme [`Self::lire_fichiers`] ses fichiers.
    pub fn lire_d_ailleurs(&self, retour: Retour<LectureDAilleurs>) {
        match self {
            Exterieur::Reel => lire_en_fond(
                || Ok(presse_papiers::lire_ailleurs()?.map(|octets| Relues::de(&octets))),
                retour,
            ),
            Exterieur::Fictif(fictif) => {
                let panne = fictif.panne.borrow().clone();
                let octets = fictif.poses.borrow().clone();
                retour(match panne {
                    Some(panne) => Err(panne),
                    None => Ok(octets.map(|octets| Relues::de(&octets))),
                });
            }
        }
    }

    /// Vide le presse-papiers s'il porte encore ce que Récif y a mis.
    pub fn vider_le_notre(&self) {
        match self {
            Exterieur::Reel => presse_papiers::vider_le_notre(),
            Exterieur::Fictif(fictif) => {
                if fictif.coupe_a_nous() {
                    fictif.vider_le_presse_papiers();
                }
            }
        }
    }

    /// À la sortie de Récif, ce qu'il a mis sur le presse-papiers y reste.
    pub fn garder_apres_la_sortie(&self) {
        if let Exterieur::Reel = self {
            presse_papiers::garder_apres_la_sortie();
        }
    }

    /// Vrai si le glisser qui vient de finir a été lâché hors de toute fenêtre de Récif, sans être abandonné.
    pub fn lache_dehors(&self) -> bool {
        match self {
            Exterieur::Reel => depot::lache_dehors(),
            Exterieur::Fictif(fictif) => fictif.lache_dehors.get(),
        }
    }
}

impl Fictif {
    fn ecrire_d_ailleurs(&self, octets: Vec<u8>) -> Result<(), ErreurPressePapiers> {
        self.ecrire(None, None)?;
        self.poses_a_nous.replace(Some(octets.clone()));
        self.poses.replace(Some(octets));
        Ok(())
    }

    fn vider_le_presse_papiers(&self) {
        self.presse_papiers.replace(None);
        self.texte.replace(None);
        self.poses.replace(None);
    }
}

/// Fait lire le vrai presse-papiers par `lire`, sur un ouvrier ; un second attend sa réponse au plus
/// [`DELAI_PRESSE_PAPIERS`], puis la rend par `retour` (ou « occupé »). Ni l'un ni l'autre ne
/// retient le fil de l'interface.
pub(super) fn lire_en_fond<T: Send + 'static>(
    lire: fn() -> Result<T, ErreurPressePapiers>,
    retour: Retour<Result<T, ErreurPressePapiers>>,
) {
    let impossible = |e: io::Error| {
        Err(ErreurPressePapiers::Autre(format!(
            "la lecture n'a pas pu commencer ({e})"
        )))
    };
    let (envoi, reception) = mpsc::channel();
    if let Err(e) = lancer("recif-presse-papiers", move || {
        // Le destinataire est parti si le délai est passé : la lecture est jetée.
        let _ = envoi.send(lire());
    }) {
        retour(impossible(e));
        return;
    }
    let pour_l_attente = retour.clone();
    if let Err(e) = lancer("recif-attente-presse-papiers", move || {
        let lecture = reception
            .recv_timeout(DELAI_PRESSE_PAPIERS)
            .unwrap_or(Err(ErreurPressePapiers::Occupe));
        pour_l_attente(lecture);
    }) {
        retour(impossible(e));
    }
}
