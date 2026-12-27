//! Le défilement de la liste pendant un survol, tant que le pointeur est dans une de ses bandes.

use recif_core::depot::{EffetsDepot, TIC_DE_DEFILEMENT};
use slint::TimerMode;

use super::HoteDepot;
use super::glisse::{Charge, effet_des_distants};

impl HoteDepot {
    /// Le défilement suit le pointeur : il part en entrant dans une bande de la liste, et
    /// s'arrête en la quittant.
    pub(super) fn suivre_le_defilement(&self, defile: bool) {
        if !defile {
            self.minuterie.stop();
        } else if !self.minuterie.running() {
            let moi = self.moi.clone();
            self.minuterie
                .start(TimerMode::Repeated, TIC_DE_DEFILEMENT, move || {
                    if let Some(hote) = moi.upgrade() {
                        hote.defiler();
                    }
                });
        }
    }

    /// Un tic du défilement : la liste avance d'un pas, puis ce qui est sous le pointeur se
    /// revise (la ligne a changé), sans appel COM : la description et la cible du shell suivent
    /// au survol suivant d'OLE. La fenêtre disparue, le défilement s'arrête.
    pub(super) fn defiler(&self) {
        let etat = self.avec_glisse(|g| {
            Some((
                g.defilement?,
                g.pointeur?,
                g.charge.clone()?,
                g.shell.as_ref().map(|s| (s.dossier.clone(), s.effet)),
            ))
        });
        let Some(((cote, sens), pointeur, charge, shell)) = etat.flatten() else {
            self.minuterie.stop();
            return;
        };
        if !self.fenetre.defiler(cote, sens) {
            self.minuterie.stop();
            return;
        }
        let Some(visee) = self.fenetre.viser(pointeur, charge.sources()) else {
            return;
        };
        let effet = match (&*charge, shell) {
            (Charge::Fichiers(_), _) => visee.decision.effet,
            (Charge::Distants(_), _) => effet_des_distants(&visee, pointeur.permis),
            (Charge::Autre, Some((dossier, effet)))
                if visee.decision.dossier.as_ref() == Some(&dossier) =>
            {
                effet
            }
            (Charge::Autre | Charge::Illisible, _) => EffetsDepot::AUCUN,
        };
        self.montrer(&visee, effet, pointeur);
    }
}
