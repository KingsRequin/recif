//! Une lecture qui dure se dit (R820) : après 400 ms sans rien à montrer, le média écrit « Lecture… ».
//! Un tir unique, à l'horloge de l'aperçu (R297) ; une lecture plus courte ne change rien.

use std::time::Duration;

use super::Apercu;
use super::demandes::Sorte;

/// Une lecture plus courte ne dit rien ; une recherche non plus.
pub const LECTURE_LONGUE: Duration = Duration::from_millis(400);

/// L'attente en cours : le numéro du sujet, et l'heure où elle a commencé.
#[derive(Debug, Clone, Copy)]
pub struct Attente {
    sujet: u32,
    depuis: Duration,
}

impl Apercu {
    /// À l'heure `maintenant` de l'horloge de l'aperçu, dit si la lecture dure, et rend le temps
    /// jusqu'au moment où elle durera ; `None` quand il n'y a rien à faire venir : le contenu est
    /// là, il est déjà en retard, ou l'aperçu ne se voit pas (R296).
    pub fn avancer_la_lecture(&mut self, maintenant: Duration) -> Option<Duration> {
        self.etat.lecture_longue = false;
        if !self.est_visible() || !self.attend_de_quoi_montrer() {
            self.attente = None;
            return None;
        }
        let sujet = self.etat.numero_du_sujet;
        let attente = (self.attente)
            .filter(|attente| attente.sujet == sujet)
            .unwrap_or(Attente {
                sujet,
                depuis: maintenant,
            });
        self.attente = Some(attente);
        let reste = LECTURE_LONGUE.saturating_sub(maintenant.saturating_sub(attente.depuis));
        self.etat.lecture_longue = reste.is_zero();
        (!reste.is_zero()).then_some(reste)
    }

    /// Rien ne se montre, et une lecture en cours y remédiera : celle du contenu, ou la première image
    /// d'un modèle 3D.
    fn attend_de_quoi_montrer(&self) -> bool {
        match &self.etat.lu {
            None => self.voulues.attend(Sorte::Contenu),
            Some(_) => self.voulues.attend(Sorte::Angle) && self.etat.modele.image().is_none(),
        }
    }
}
