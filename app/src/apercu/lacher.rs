//! L'aperçu lâche ce qu'il montre avant une opération de Récif, puis le reprend (R477). Il ne tient un
//! fichier que le temps de le lire, sauf une vidéo, un son ou un document. Windows refuse alors de le
//! renommer s'il est ouvert sans partage (un RAR, R407), et de renommer un dossier où quoi que ce
//! soit est ouvert.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use recif_core::annulation::Inverse;
use recif_core::chemin::rebaser;
use recif_core::distant::{DemandeDistante, SiPris};
use recif_sys::operations::Demande;

use super::Apercu;
use super::animation::Partante;
use super::relecture::identite;
use crate::noms_jetes::nom_d_arrivee;
use crate::ouvriers::nouvelle_generation;

/// Ce que `demande` change ou remplace sur le disque : personne ne doit le tenir. Une source copiée
/// se lit à plusieurs.
pub fn touches_par(demande: &Demande) -> Vec<PathBuf> {
    let arrivees = |sources: &[PathBuf], dossier: &Path| -> Vec<PathBuf> {
        let noms = sources.iter().filter_map(|s| nom_d_arrivee(s));
        noms.map(|nom| dossier.join(nom)).collect()
    };
    match demande {
        Demande::Copier { sources, dossier } => arrivees(sources, dossier),
        Demande::Deplacer { sources, dossier } => {
            let mut touches = arrivees(sources, dossier);
            touches.extend(sources.iter().cloned());
            touches
        }
        Demande::Corbeille { cibles } | Demande::Supprimer { cibles } => cibles.clone(),
        Demande::Renommer { chemin, .. } => vec![chemin.clone()],
        // Un nom du lot peut être celui d'un autre : les deux côtés.
        Demande::RenommerEnLot { paires } | Demande::Inverse(Inverse::RenommerEnLot { paires }) => {
            (paires.iter())
                .flat_map(|(avant, apres)| [avant.clone(), apres.clone()])
                .collect()
        }
        // Rien de ce qui est là n'y est remplacé.
        Demande::Creer { .. } | Demande::Extraire { .. } => Vec::new(),
        Demande::Compresser { archive, .. } => vec![archive.clone()],
        // Lesquels il remplace, sa mise en route seule le dira : tout ce qui est du dossier.
        Demande::Distante(DemandeDistante::Rapporter {
            dossier, si_pris, ..
        }) => match si_pris {
            SiPris::Remplacer => vec![dossier.clone()],
            SiPris::GarderLesDeux | SiPris::Ignorer => Vec::new(),
        },
        Demande::Distante(_) | Demande::Inverse(Inverse::RenommageDistant { .. }) => Vec::new(),
        Demande::Inverse(Inverse::Restaurer(elements)) => (elements.iter())
            .flat_map(|e| [e.dans_la_corbeille.clone(), e.origine.clone()])
            .collect(),
        Demande::Inverse(Inverse::Corbeille(chemins)) => chemins.clone(),
        Demande::Inverse(Inverse::Deplacer(paires)) => {
            paires.iter().map(|(de, _)| de.clone()).collect()
        }
    }
}

/// Vrai si `chemin` est l'un des `touches`, ou dessous.
fn touche(touches: &[PathBuf], chemin: &Path) -> bool {
    touches.iter().any(|t| rebaser(chemin, t, t).is_some())
}

/// Vrai si `chemin` est sous l'un des `touches`.
fn touche_au_dessus(touches: &[PathBuf], chemin: &Path) -> bool {
    chemin
        .parent()
        .is_some_and(|dossier| touche(touches, dossier))
}

/// Une opération en cours, et ce qu'elle touche.
pub(super) struct Suspension {
    operation: u64,
    touches: Vec<PathBuf>,
}

impl Apercu {
    /// Vrai si l'aperçu tient quelque chose que `touches` désigne ou contient : une lecture en cours,
    /// même abandonnée, l'ouvrier d'un GIF, même arrêté, un document d'Office, ou ce que lit mpv. mpv
    /// laisse renommer et supprimer son fichier, pas renommer un dossier au-dessus.
    pub fn tient(&self, touches: &[PathBuf]) -> bool {
        let sujet = identite(&self.etat.sujet).map(|(chemin, ..)| chemin);
        self.travaux
            .en_cours(|d| d.quoi.lit_le_fichier() && touche(touches, &d.chemin))
            || (self.suite_d_animation())
                .is_some_and(|suite| suite.tient(|chemin| touche(touches, chemin)))
            || (self.partantes.iter()).any(|p| p.tient(|chemin| touche(touches, chemin)))
            || self.etat.office.tient(|chemin| touche(touches, chemin))
            || self
                .lecteur_en
                .as_deref()
                .is_some_and(|chemin| touche_au_dessus(touches, chemin))
            || self.etat.lecture.est_chargee()
                && sujet.is_some_and(|chemin| touche_au_dessus(touches, chemin))
    }

    /// `operation` va changer `touches` : ce que l'aperçu en lit s'arrête, et ne reprend qu'à
    /// [`Apercu::reprendre`]. Ce qui est montré le reste, sauf une vidéo ou un document, dont l'affiche
    /// revient. Un autre sujet se lit normalement.
    pub fn lacher(&mut self, operation: u64, touches: Vec<PathBuf>) {
        self.suspensions.push(Suspension { operation, touches });
        if !self.est_suspendu() {
            return;
        }
        if self.etat.lecture.est_chargee() && self.lecteur_suspendu() {
            self.lecteur_en = identite(&self.etat.sujet).map(|(chemin, ..)| chemin.to_path_buf());
        }
        let generation = nouvelle_generation();
        self.courante.store(generation, Ordering::Release);
        self.voulues.dater(generation);
        self.faire_lire();
    }

    /// `operation` est finie : ce qui est choisi se relit, s'il le faut.
    pub fn reprendre(&mut self, operation: u64) {
        self.suspensions.retain(|s| s.operation != operation);
        self.faire_lire();
        self.relire_si_retenu();
        self.suivre_les_pages();
    }

    /// Le processus de mpv est parti.
    pub fn lecteur_libere(&mut self) {
        self.lecteur_en = None;
    }

    /// Une opération en cours touche ce qui est montré.
    pub(super) fn est_suspendu(&self) -> bool {
        self.suspendu_par(touche)
    }

    /// Une opération en cours touche le fichier que `partante` n'a pas encore lâché.
    pub(super) fn une_operation_attend(&self, partante: &Partante) -> bool {
        (self.suspensions.iter()).any(|s| partante.tient(|chemin| touche(&s.touches, chemin)))
    }

    /// Une opération en cours touche un dossier au-dessus de ce qui est montré.
    pub(super) fn lecteur_suspendu(&self) -> bool {
        self.suspendu_par(touche_au_dessus)
    }

    fn suspendu_par(&self, touche: impl Fn(&[PathBuf], &Path) -> bool) -> bool {
        let Some((chemin, ..)) = identite(&self.etat.sujet) else {
            return false;
        };
        self.suspensions.iter().any(|s| touche(&s.touches, chemin))
    }

    /// Donne aux travaux ce qui reste à lire ; pendant une opération qui le touche, seulement ce qui se
    /// fait sans le fichier.
    pub(super) fn faire_lire(&mut self) {
        let mut a_faire = self.voulues.a_faire();
        if self.est_suspendu() {
            a_faire.retain(|demande| !demande.quoi.lit_le_fichier());
        }
        self.travaux.remplacer(a_faire);
    }
}
