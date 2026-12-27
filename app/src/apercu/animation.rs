//! Les GIF animés de l'aperçu (R267) : lus sur l'ouvrier par `recif_apercu`, leurs images mises
//! dans les tampons que Slint montre sans copie ; trop lourd pour les garder, un ouvrier les compose au fil
//! de l'eau (`suite.rs`). Un GIF dont une seule image se lit, ou dont la
//! toile passe la garde des images, se lit comme une image (WIC, sa première image ; sa vignette
//! de Windows s'il est trop lourd). L'image montrée suit l'horloge de l'aperçu (R297) depuis la
//! réception de l'animation ; un tir unique la fait avancer, réarmé seulement tant qu'elle se
//! voit (R296).

mod ecran;
mod suite;

use std::path::Path;
use std::time::Duration;

use recif_apercu::Echec;
use recif_apercu::animation::{Animation, Bornes, Fil, Gif, lire_gif};
use recif_apercu::proprietes::Fiche;
use recif_core::apercu::animation::rang_a_l_instant;
use recif_core::apercu::cadrage::taille_decodee;
use recif_core::apercu::{Info, Jeton, dimensions};
use slint::{Timer, TimerMode};

use super::demandes::Lu;
use super::image::{self, tampon};
use super::{Apercu, horloge};
use crate::exterieur::{self, Exterieur};

pub use ecran::Ecran;
pub use suite::{Partante, Suite};

/// Lit le GIF `chemin` pour un média de `cadre` pixels physiques à l'échelle `echelle`, avec
/// ses dimensions pour seule info lue ; au-delà des `bornes`, au fil de l'eau.
pub fn lire(
    chemin: &Path,
    cadre: (u32, u32),
    echelle: f32,
    bornes: &Bornes,
    jeton: &Jeton,
) -> (Result<Lu, Echec>, Vec<Info>) {
    let (images, delais_ms, taille_reelle, complete, suite) =
        match lire_gif(chemin, cadre, echelle, bornes, jeton) {
            Ok(Gif::Anime(Animation {
                images,
                delais_ms,
                taille_reelle,
                complete,
            })) => (images, delais_ms, taille_reelle, complete, None),
            Ok(Gif::AuFil(Fil {
                premiere,
                delai_ms,
                taille_reelle,
                source,
            })) => {
                let suite = Some(Suite::nouvelle(source));
                (vec![premiere], vec![delai_ms], taille_reelle, true, suite)
            }
            Ok(Gif::Fixe) | Err(Echec::TropGros) => {
                return comme_une_image(chemin, cadre, echelle, jeton);
            }
            Err(echec) => return (Err(echec), Vec::new()),
        };
    let infos = vec![Info::new(
        "Dimensions",
        dimensions(taille_reelle.0, taille_reelle.1),
    )];
    let lu = Lu::Animation {
        // Chaque image part dès copiée : la mémoire ne tient pas deux fois l'animation.
        images: images.into_iter().map(|image| tampon(&image)).collect(),
        delais_ms,
        taille_reelle,
        voulue: taille_decodee(taille_reelle, cadre, echelle),
        complete,
        suite,
    };
    (Ok(lu), infos)
}

/// Le GIF lu par le lecteur des images : il se zoome comme elles. Ses infos se bornent aux
/// dimensions, la seule ligne qu'un GIF réserve sous son média (R350).
fn comme_une_image(
    chemin: &Path,
    cadre: (u32, u32),
    echelle: f32,
    jeton: &Jeton,
) -> (Result<Lu, Echec>, Vec<Info>) {
    image::lire(chemin, cadre, echelle, Fiche::Dimensions, u64::MAX, jeton)
}

impl Apercu {
    /// La suite de l'animation montrée, si elle se compose au fil de l'eau.
    pub(super) fn suite_d_animation(&self) -> Option<&Suite> {
        match &self.etat.lu {
            Some(Ok(Lu::Animation { suite, .. })) => suite.as_ref(),
            _ => None,
        }
    }

    /// Pose l'image de l'animation montrée que donne l'heure `maintenant` de l'horloge de
    /// l'aperçu, et rend le temps jusqu'à la suivante : le délai du prochain tir. `None` quand il
    /// n'y en a pas : aucune animation (un autre sujet, une image), une seule image, des délais
    /// tous nuls, ou l'aperçu qui ne se voit pas (R296). Quand Windows n'anime pas les fenêtres, la
    /// première image reste. Sous une appli en plein écran, celle qui est posée, et l'aperçu revient voir
    /// si l'écran est libre. Une animation au fil de l'eau s'arrête aussi pendant une opération qui la
    /// touche (R477) ; tant que celle-ci attend un ouvrier qui part, l'aperçu revient voir, de
    /// moins en moins souvent.
    pub fn avancer_animation(&mut self, maintenant: Duration) -> Option<Duration> {
        let animation = self.avancer_ce_qui_bouge(maintenant);
        self.partantes.retain(|p| !p.est_partie());
        let attendues = (self.partantes.iter())
            .filter(|p| self.une_operation_attend(p))
            .map(|p| p.revoir(maintenant));
        attendues.chain(animation).min()
    }

    fn avancer_ce_qui_bouge(&mut self, maintenant: Duration) -> Option<Duration> {
        if !self.est_visible() {
            return None;
        }
        let suspendu = self.est_suspendu();
        let Some(Ok(Lu::Animation {
            images,
            delais_ms,
            suite,
            ..
        })) = &mut self.etat.lu
        else {
            return None;
        };
        let defilement = self.etat.defilement.as_mut()?;
        let bouge = match suite {
            Some(suite) => !suite.est_finie(),
            None => images.len() > 1 && delais_ms.iter().any(|&ms| ms > 0),
        };
        if !bouge {
            return None;
        }
        if !exterieur::avec(Exterieur::animations_voulues) {
            defilement.rang = 0;
            if let Some(suite) = suite {
                self.partantes.extend(suite.arreter(maintenant));
                suite.revenir();
            }
            return None;
        }
        if let Some(suite) = suite {
            if suspendu {
                self.partantes.extend(suite.arreter(maintenant));
                return None;
            }
            if let Some(delai) = self.ecran.pris(maintenant) {
                self.partantes.extend(suite.arreter(maintenant));
                return Some(delai);
            }
            return suite.avancer(defilement, delais_ms[0], maintenant);
        }
        if let Some(delai) = self.ecran.pris(maintenant) {
            return Some(delai);
        }
        let ecoule = maintenant.saturating_sub(defilement.debut);
        let ecoule_ms = u64::try_from(ecoule.as_millis()).unwrap_or(u64::MAX);
        let (rang, reste_ms) = rang_a_l_instant(delais_ms, ecoule_ms);
        defilement.rang = rang;
        (reste_ms > 0).then(|| Duration::from_millis(reste_ms.into()))
    }

    /// Remplace le contenu montré. L'ouvrier d'une animation au fil de l'eau s'arrête, et se garde
    /// jusqu'à ce qu'il ait lâché son fichier.
    pub(super) fn poser_le_contenu(&mut self, lu: Option<Result<Lu, Echec>>) {
        let avant = std::mem::replace(&mut self.etat.lu, lu);
        if let Some(Ok(Lu::Animation {
            suite: Some(mut suite),
            ..
        })) = avant
        {
            self.partantes.extend(suite.arreter(horloge::maintenant()));
        }
    }
}

/// Où en est l'animation montrée : l'heure de l'horloge de l'aperçu à sa réception, et le rang
/// de l'image posée. Au fil de l'eau, l'heure de l'image posée, que tient sa [`Suite`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Defilement {
    pub debut: Duration,
    pub rang: usize,
}

impl Defilement {
    /// Une animation reçue maintenant : sa première image.
    pub fn maintenant() -> Self {
        Self {
            debut: horloge::maintenant(),
            rang: 0,
        }
    }
}

/// Le tir unique qui fait avancer l'animation montrée (R267) : armé pour le délai jusqu'à
/// l'image suivante, arrêté quand il n'y en a pas. Une seule minuterie, réarmée à chaque tir :
/// un nouveau sujet ou un aperçu caché l'arrêtent, et aucun tir d'avant ne reste en route (le
/// délai d'un GIF va jusqu'à 655 s).
#[derive(Default)]
pub struct Tir(Timer);

impl Tir {
    /// Arme le tir pour `delai` (le précédent ne part pas), ou l'arrête sans délai.
    pub fn armer(&self, delai: Option<Duration>, tirer: impl FnMut() + 'static) {
        match delai {
            Some(delai) => self.0.start(TimerMode::SingleShot, delai, tirer),
            None => self.0.stop(),
        }
    }
}
