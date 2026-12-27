//! La recherche par Everything, et son lancement : les vrais, ou ceux du fictif.

use std::collections::HashMap;
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use recif_sys::ouvrir::programme_introuvable;

use super::Exterieur;
use super::fictif::LancementRetenu;
use crate::incidents::signaler;
use crate::journal;
use crate::ouvriers::Retour;
use crate::ouvriers::recherche::{self, DemandeRecherche, DemandeTailles, Tailles, Trouvailles};

/// Vrai quand le réel n'interroge pas Everything.
static SANS_EVERYTHING: AtomicBool = AtomicBool::new(false);

/// Le réel ne demande plus la taille d'aucun dossier à Everything : l'essai masqué d'un gros lot.
pub fn se_passer_d_everything() {
    SANS_EVERYTHING.store(true, Ordering::Relaxed);
}

impl Exterieur {
    /// Mène la recherche `demande`, et rend ses étages par `retour`. Le réel demande à Everything, sur
    /// l'ouvrier unique ; le fictif rend ce qu'on lui a dit de trouver ([`Fictif::trouves`]), aussitôt ou
    /// quand l'essai le veut.
    ///
    /// [`Fictif::trouves`]: super::Fictif::trouves
    pub fn chercher(
        &self,
        demande: DemandeRecherche,
        retour: impl Fn(Trouvailles) + Send + Sync + 'static,
    ) {
        match self {
            Exterieur::Reel => recherche::chercher(demande, Arc::new(retour)),
            Exterieur::Fictif(fictif) => fictif.chercher(demande, Arc::new(retour)),
        }
    }

    /// Demande la taille des sous-dossiers de `demande`, rendues par `retour`. Le réel demande à Everything,
    /// après toute recherche ; le fictif rend celles de [`Fictif::indexes`], aussitôt ou quand l'essai le
    /// veut.
    ///
    /// [`Fictif::indexes`]: super::Fictif::indexes
    pub fn mesurer(
        &self,
        demande: DemandeTailles,
        retour: impl Fn(Tailles) + Send + Sync + 'static,
    ) {
        match self {
            Exterieur::Reel if SANS_EVERYTHING.load(Ordering::Relaxed) => retour(Tailles {
                generation: demande.generation,
                tailles: HashMap::new(),
            }),
            Exterieur::Reel => recherche::mesurer(demande, Arc::new(retour)),
            Exterieur::Fictif(fictif) => fictif.mesurer(demande, Arc::new(retour)),
        }
    }

    /// Lance Everything, sans fenêtre, et appelle `retour` dès qu'il répond, ou au bout de 30 s ; aussitôt
    /// si le lancement échoue, ou si `attendu` dit que plus personne n'attend. Le fictif le note, et c'est
    /// l'essai qui répond.
    pub fn lancer_everything(
        &self,
        attendu: impl Fn() -> bool + Send + 'static,
        retour: Retour<io::Result<()>>,
    ) {
        match self {
            Exterieur::Reel => recherche::lancer_everything(attendu, retour),
            Exterieur::Fictif(fictif) => {
                let lancement = LancementRetenu {
                    attendu: Box::new(attendu),
                    retour,
                };
                fictif.lancements_d_everything.borrow_mut().push(lancement);
            }
        }
    }
}

/// L'avis d'un lancement d'Everything raté ; le journal le garde.
pub fn avis_sans_everything(erreur: &io::Error) -> String {
    if let Some(introuvable) = programme_introuvable(erreur) {
        journal::info(format_args!("Lancement d'Everything : {introuvable}"));
        return introuvable.to_string();
    }
    signaler(format_args!("Everything ne s'est pas lancé : {erreur}"));
    format!("Everything ne s'est pas lancé ({erreur}).")
}
