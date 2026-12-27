//! La ligne au journal d'une lecture de l'aperçu (R289).

use std::borrow::Cow;

use recif_apercu::Echec;
use recif_core::apercu::Genre;

use super::demandes::{DemandeApercu, Lu, Quoi, ReponseApercu};
use crate::journal;

/// Au-delà, une lecture se note au journal de l'appli réelle (R289) ; le rendu les note toutes.
const SEUIL_DU_JOURNAL_MS: u32 = 300;

impl ReponseApercu {
    /// La ligne du journal de cette lecture : toutes dans le rendu, et dans l'appli réelle
    /// (`reelle`) seulement celles de plus de 300 ms (R289). « aperçu : image « C:\…\*.jpg » lue
    /// en 42 ms » ; une image trop lourde dit qu'elle montre sa vignette de Windows (R342).
    pub fn ligne_du_journal(&self, reelle: bool) -> Option<String> {
        if reelle && self.duree_ms <= SEUIL_DU_JOURNAL_MS {
            return None;
        }
        let (quoi, feminin) = ce_qui_est_lu(&self.demande);
        let accord = if feminin { "e" } else { "" };
        let nom = journal::element(&self.demande.chemin, self.demande.quoi.vise_un_dossier());
        let ms = self.duree_ms;
        let debut = format!("aperçu : {quoi} « {nom} »");
        Some(match &self.lu {
            Ok(Lu::Vignette { .. }) => {
                format!("{debut} lu{accord} en {ms} ms (trop lourd{accord} : vignette de Windows)")
            }
            Ok(_) => format!("{debut} lu{accord} en {ms} ms"),
            Err(Echec::Annule) => format!("{debut} annulé{accord} après {ms} ms"),
            Err(echec) => match echec.message() {
                Some(message) => format!(
                    "{debut} lu{accord} en {ms} ms ({})",
                    message.trim_end_matches('.')
                ),
                None => format!("{debut} lu{accord} en {ms} ms"),
            },
        })
    }
}

/// Le nom de ce que lit la demande, au journal, et s'il est féminin (« image lue », « texte lu »).
fn ce_qui_est_lu(demande: &DemandeApercu) -> (Cow<'static, str>, bool) {
    let (nom, feminin) = match demande.quoi {
        Quoi::Page { numero, .. } => return (format!("page {} du PDF", numero + 1).into(), true),
        Quoi::Parcours => ("dossier", false),
        Quoi::Taille => ("taille du dossier", true),
        Quoi::Onde => ("forme d'onde", true),
        Quoi::Region { .. } if demande.genre == Genre::Vectoriel => ("région du dessin", true),
        Quoi::Region { .. } => ("région de l'image", true),
        Quoi::Vue3d(_) => ("vue du modèle 3D", true),
        Quoi::Contenu { .. } => contenu_lu(demande.genre),
    };
    (nom.into(), feminin)
}

/// Le nom du contenu d'un fichier de genre `genre`, et s'il est féminin.
fn contenu_lu(genre: Genre) -> (&'static str, bool) {
    match genre {
        Genre::Image => ("image", true),
        Genre::Animation => ("animation", true),
        Genre::Vectoriel => ("dessin vectoriel", false),
        Genre::Texte => ("texte", false),
        Genre::Code => ("code", false),
        Genre::Markdown => ("texte Markdown", false),
        Genre::Video => ("vidéo", true),
        Genre::Son => ("son", false),
        Genre::Pdf => ("PDF", false),
        Genre::Archive => ("archive", true),
        Genre::Police => ("police", true),
        Genre::Office => ("document Office", false),
        Genre::Programme => ("programme", false),
        Genre::Raccourci => ("raccourci", false),
        Genre::Modele3d => ("modèle 3D", false),
        Genre::Autre => ("fichier", false),
    }
}
