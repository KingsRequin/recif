//! Les deux files de lecture de l'aperçu : les PDF ont la leur, servie par leur processus (R423).
//! Un PDF coincé sur un partage ne prend ainsi aucun des fils qui lisent le reste (R260, R425).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::Instant;

use recif_apercu::Echec;
use recif_apercu::pdf::Atelier;
use recif_apercu::pdf::atelier::Besoin;
use recif_core::apercu::{Genre, Jeton};

use super::demandes::{DemandeApercu, Lire, ReponseApercu};
use crate::incidents::signaler;
use crate::journal;
use crate::ouvriers::{Retour, Travaux};

/// Les fils qui lisent : le second sert le fichier suivant quand le premier est coincé (R260).
const FILS: usize = 2;

pub(super) struct Files {
    lectures: Travaux<DemandeApercu>,
    /// Un seul fil : le processus sert une demande à la fois.
    pdf: Travaux<DemandeApercu>,
    atelier: Arc<Atelier>,
}

impl Files {
    pub fn lancer(
        courante: &Arc<AtomicU64>,
        lire: Lire,
        atelier: Arc<Atelier>,
        retour: Retour<ReponseApercu>,
    ) -> Self {
        let courante = Arc::clone(courante);
        let travail = Arc::new(move |demande: DemandeApercu| {
            let jeton = Jeton::new(Arc::clone(&courante), demande.generation);
            let debut = Instant::now();
            // Un lecteur qui panique (un fichier malformé, un paquet tiers) rend un échec :
            // l'aperçu ne reste pas sans réponse (R313).
            let (lu, infos) = catch_unwind(AssertUnwindSafe(|| lire(&demande, &jeton)))
                .unwrap_or_else(|_| {
                    signaler(format_args!(
                        "Aperçu de {} : le lecteur a paniqué",
                        journal::element(&demande.chemin, demande.quoi.vise_un_dossier())
                    ));
                    (Err(Echec::Illisible), Vec::new())
                });
            let duree_ms = u32::try_from(debut.elapsed().as_millis()).unwrap_or(u32::MAX);
            retour(ReponseApercu {
                demande,
                lu,
                infos,
                duree_ms,
            });
        });
        let pdf = Arc::clone(&travail);
        Self {
            lectures: Travaux::lancer("recif-apercu", FILS, move |d| travail(d)),
            pdf: Travaux::lancer("recif-apercu-pdf", 1, move |d| pdf(d)),
            atelier,
        }
    }

    /// Voir [`Travaux::remplacer`] ; chaque demande va dans sa file.
    pub fn remplacer(&self, voulues: Vec<DemandeApercu>) {
        let (pdf, lectures) = voulues.into_iter().partition(est_un_pdf);
        self.pdf.remplacer(pdf);
        self.lectures.remplacer(lectures);
    }

    pub fn recu(&self, demande: &DemandeApercu) {
        let file = if est_un_pdf(demande) {
            &self.pdf
        } else {
            &self.lectures
        };
        file.recu(demande);
    }

    /// Vrai si une demande prise par un fil, dont la réponse n'est pas reçue, vérifie `critere`.
    pub fn en_cours(&self, critere: impl Fn(&DemandeApercu) -> bool) -> bool {
        self.lectures.en_cours(&critere) || self.pdf.en_cours(&critere)
    }

    pub fn au_repos(&self) -> bool {
        self.lectures.au_repos() && self.pdf.au_repos()
    }

    /// Dit au processus des PDF ce qu'on attend de lui.
    pub fn besoin(&self, besoin: Besoin) {
        self.atelier.besoin(besoin);
    }
}

fn est_un_pdf(demande: &DemandeApercu) -> bool {
    demande.genre == Genre::Pdf
}
