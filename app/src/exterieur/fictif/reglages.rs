//! Les choix de la page de réglages, sans registre : ceux qu'il retient tiennent lieu de ceux de Windows.

use std::cell::{Cell, RefCell};

use recif_core::assistants::Assistants;
use recif_lien::reglages::Lus;

use crate::choix::{Demande, Reponse, fait};
use crate::ouvriers::Retour;

#[derive(Debug)]
pub struct FauxReglages {
    /// Ce que dit le registre.
    pub ecrits: Cell<Lus>,
    /// Ce que la prochaine recherche trouvera sur ce PC.
    pub sur_ce_pc: Cell<Assistants>,
    /// Elle y trouvera aussi l'appli de soundboard.
    pub soundboard: Cell<bool>,
    /// Et VS Code.
    pub vscode: Cell<bool>,
    /// Et Windows Terminal, sans quoi aucun assistant ne compte.
    pub terminal: Cell<bool>,
    /// Tant que vrai, rien ne se change.
    pub en_panne: Cell<bool>,
    /// Tant que vrai, rien ne se relit.
    pub muet: Cell<bool>,
    pub demandes: RefCell<Vec<Demande>>,
}

impl Default for FauxReglages {
    fn default() -> Self {
        Self {
            ecrits: Cell::default(),
            sur_ce_pc: Cell::new(Assistants::TOUS),
            soundboard: Cell::new(false),
            vscode: Cell::new(true),
            terminal: Cell::new(true),
            en_panne: Cell::new(false),
            muet: Cell::new(false),
            demandes: RefCell::default(),
        }
    }
}

impl FauxReglages {
    pub(in crate::exterieur) fn demander(&self, quoi: Demande, retour: Retour<Reponse>) {
        self.demandes.borrow_mut().push(quoi);
        let mut echec = None;
        let mut installes = None;
        match quoi {
            Demande::Relire if self.muet.get() => echec = Some("rien ne se lit".to_owned()),
            Demande::Relire => {
                let trouves = match self.terminal.get() {
                    true => self.sur_ce_pc.get(),
                    false => Assistants::AUCUN,
                };
                installes = Some(trouves);
                self.ecrits.set(Lus {
                    installes: trouves,
                    ..self.ecrits.get()
                });
            }
            // Comme Windows le dirait.
            Demande::Faire(_) if self.en_panne.get() => {
                echec = Some(std::io::Error::from_raw_os_error(5).to_string());
            }
            Demande::Faire(geste) => self.ecrits.set(fait(self.ecrits.get(), geste)),
        }
        retour(Reponse {
            ecrits: Some(self.ecrits.get()),
            installes,
            soundboard: (quoi == Demande::Relire).then(|| self.soundboard.get()),
            vscode: (quoi == Demande::Relire).then(|| self.vscode.get()),
            terminal: (quoi == Demande::Relire).then(|| self.terminal.get()),
            echec,
        });
    }
}
