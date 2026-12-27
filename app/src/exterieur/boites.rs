//! Les boîtes de Windows où se choisit un dossier, un programme ou une image : la vraie a son fil (R173) ; le fictif
//! note la demande, et répond ce que l'essai lui a posé.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io;
use std::path::PathBuf;

use recif_sys::coquille::{self, Boite, Choisi};

use super::Exterieur;

/// Celles du fictif.
#[derive(Debug, Default)]
pub struct BoitesFictives {
    /// Chaque boîte demandée, dans l'ordre : aucune ne s'est montrée.
    pub demandees: RefCell<Vec<Boite>>,
    /// Ce qui se choisira dans les prochaines ; sans rien, elles se ferment sans choix.
    pub choix: RefCell<VecDeque<PathBuf>>,
}

impl Exterieur {
    /// Ouvre `boite` au-dessus de la fenêtre `proprietaire`. `choisi` reçoit la réponse de n'importe quel fil, et peut
    /// la recevoir avant que cet appel ne rende.
    pub fn choisir(&self, boite: Boite, proprietaire: Option<isize>, choisi: Choisi) {
        match self {
            Exterieur::Reel => coquille::choisir(boite, proprietaire, choisi),
            Exterieur::Fictif(fictif) => {
                fictif.boites.demandees.borrow_mut().push(boite);
                choisi(if fictif.lancements_en_panne.get() {
                    Err(io::Error::other("panne simulée"))
                } else {
                    Ok(fictif.boites.choix.borrow_mut().pop_front())
                });
            }
        }
    }
}
