//! Les ordres du lecteur de vidéo et de son : le réel les donne à mpv (`apercu::mpv`), le fictif les
//! note.

use std::path::PathBuf;

use recif_apercu::video::ModeLecture;

use super::Exterieur;
use crate::apercu::mpv;

/// Un ordre au lecteur d'une fenêtre. Aucun n'attend.
#[derive(Debug, Clone, PartialEq)]
pub enum OrdreLecteur {
    /// Lire ce fichier depuis le début, muet, à la place de tout autre ; une vidéo dans la fenêtre
    /// enfant `hwnd`, un son sans fenêtre. `fond` (0xRRVVBB) est la couleur derrière l'image.
    Charger {
        chemin: PathBuf,
        mode: ModeLecture,
        hwnd: Option<isize>,
        fond: u32,
    },
    Pause(bool),
    /// Aller à ce nombre de secondes du début.
    Chercher(f64),
    /// Faire entendre, ou couper le son.
    Son(bool),
    Arreter,
    /// Lâcher les deux lecteurs. `EvenementLecteur::Libere` le confirme pour chacun, même s'il n'y en
    /// avait pas, sauf si un `Charger` de son mode arrive avant.
    Liberer,
}

impl Exterieur {
    /// Donne `ordre` au lecteur de la fenêtre `numero` ; ce qui s'ensuit lui revient par
    /// `Message::Lecteur`. Le réel démarre mpv au premier `Charger` ; le fictif note l'ordre, sans
    /// réponse.
    pub fn lecteur(&self, numero: u64, ordre: OrdreLecteur) {
        match self {
            Exterieur::Reel => mpv::ordonner(numero, ordre),
            Exterieur::Fictif(fictif) => fictif.ordonner_au_lecteur(numero, ordre),
        }
    }
}
