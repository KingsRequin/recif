//! Les ordres de l'aperçu des documents Office : le réel les donne aux gestionnaires de Windows
//! (`apercu::hotes`), le fictif les note.

use std::path::PathBuf;

use recif_apercu::office::{self, Defilement, RectPx, Tapee, Teintes};

use super::Exterieur;
use crate::apercu::hotes;

/// Un ordre à l'hôte des documents Office d'une fenêtre. Aucun n'attend.
#[derive(Debug, Clone, PartialEq)]
pub enum OrdreOffice {
    /// Montrer ce document dans la fenêtre enfant `hwnd`, à la place `rect` de celle-ci, au lieu de tout
    /// autre. Sans fenêtre, le réel l'ignore.
    Montrer {
        chemin: PathBuf,
        hwnd: Option<isize>,
        rect: RectPx,
        teintes: Teintes,
    },
    /// Le document prend cette place dans la fenêtre enfant.
    Deplacer(RectPx),
    /// Le document prend les teintes d'un autre thème, sans se recharger.
    Teindre(Teintes),
    /// La molette, que la fenêtre enfant laisse à Récif.
    Defiler(Defilement),
    /// Retirer le document : son fichier est lâché.
    Retirer,
    /// Le retirer, et lâcher les programmes d'Office. `EvenementOffice::Libere` le confirme, même s'il n'y
    /// en avait pas, sauf si un `Montrer` arrive avant.
    Liberer,
}

impl Exterieur {
    /// Donne `ordre` à l'hôte Office de la fenêtre `numero` ; ce qui s'ensuit lui revient par
    /// `Message::Office`. Le réel démarre l'hôte au premier `Montrer` ; le fictif note l'ordre, sans
    /// réponse.
    pub fn office(&self, numero: u64, ordre: OrdreOffice) {
        match self {
            Exterieur::Reel => hotes::ordonner(numero, ordre),
            Exterieur::Fictif(fictif) => fictif.ordonner_a_office(numero, ordre),
        }
    }

    /// Les touches de l'aperçu, qu'un document rend à Récif (le fictif les note).
    pub fn touches_de_l_apercu(&self, touches: Vec<Tapee>) {
        match self {
            Exterieur::Reel => office::poser_celles_de_l_apercu(touches),
            Exterieur::Fictif(fictif) => *fictif.touches_de_l_apercu.borrow_mut() = touches,
        }
    }
}
