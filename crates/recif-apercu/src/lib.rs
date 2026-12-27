//! Les lecteurs de l'aperçu de Récif : chacun lit un genre de fichier sur un ouvrier et rend
//! ce que l'interface montre. Ce paquet ne connaît ni Slint ni l'exe (R258) ; les règles pures
//! (genre, sujet, jeton d'annulation, mises en mots) sont dans `recif_core::apercu`.

pub mod animation;
pub mod archives;
pub mod com;
pub mod dossier;
pub mod image;
mod memoire;
pub mod modele3d;
pub mod office;
pub mod pdf;
pub mod police;
pub mod processus;
pub mod programme;
pub mod proprietes;
mod reserve;
pub mod son;
mod source;
pub mod texte;
pub mod vectoriel;
pub mod video;

/// Lâche ce que les lecteurs gardent d'un fichier à l'autre : les syntaxes du code et les polices des
/// SVG. Le prochain fichier qui en a besoin les refait (R501). N'attend jamais une lecture.
pub fn lacher_les_reserves() {
    texte::lacher_les_syntaxes();
    vectoriel::lacher_les_polices();
}

/// Lâche celles dont aucune lecture ne se sert ; faux s'il en reste une.
fn lacher_les_reserves_libres() -> bool {
    // Chacune, même si une autre reste.
    texte::lacher_les_syntaxes_libres() & vectoriel::lacher_les_polices_libres()
}

/// Pourquoi un lecteur n'a rien à montrer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Echec {
    /// Le fichier est abîmé, ou son extension ment.
    Illisible,
    /// Zéro octet.
    Vide,
    /// Chiffré : il demande un mot de passe.
    Protege,
    /// Au-delà de ce que l'aperçu accepte (mémoire bornée).
    TropGros,
    /// Le lecteur vidéo (`video::chemin_de_la_dll`) manque.
    Absent,
    /// Rien ici ne sait lire ce fichier (un binaire inconnu, un codec WIC absent) : ce n'est
    /// pas une erreur, `lecteurs::lire` le change en `Ok(Lu::Rien)`, la fiche (R266, R269).
    SansLecteur,
    /// Le contenu est resté dans le nuage : le lire le téléchargerait.
    DansLeNuage,
    /// Un nom de document Office, sur un contenu qui n'en est pas un.
    FauxDocument,
    /// Un modèle 3D sans aucun triangle à dessiner.
    SansSurface,
    /// Un modèle 3D dont la surface est compressée (Draco, meshopt).
    Compresse,
    /// La sélection a changé pendant la lecture : plus personne n'attend la réponse.
    Annule,
}

impl Echec {
    /// La ligne que l'aperçu écrit sous le pictogramme du genre, ou `None` quand il n'y a rien
    /// à dire (la fiche, ou une lecture que personne n'attend plus).
    pub fn message(self) -> Option<&'static str> {
        match self {
            Echec::Illisible => Some("Aperçu impossible : le fichier est illisible."),
            Echec::Vide => Some("Fichier vide."),
            Echec::Protege => Some("Ce fichier est protégé par un mot de passe."),
            Echec::TropGros => Some("Trop lourd pour l'aperçu."),
            Echec::Absent => Some("Le lecteur de Récif est absent."),
            Echec::DansLeNuage => {
                Some("Ce fichier est dans le nuage : l'aperçu ne le télécharge pas.")
            }
            Echec::FauxDocument => Some("Ce fichier n'est pas un vrai document Office."),
            Echec::SansSurface => Some("Ce modèle n'a aucune surface à montrer."),
            Echec::Compresse => Some("Ce modèle est compressé : l'aperçu ne sait pas le lire."),
            Echec::SansLecteur | Echec::Annule => None,
        }
    }
}

#[cfg(test)]
mod tests;
