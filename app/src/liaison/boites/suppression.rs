//! La suppression définitive (Maj+Suppr, dessin C) : ce que sa boîte demande, et ce que fait sa réponse.

use recif_core::entree::attr;
use recif_core::format::confirmation_suppression;

use super::{Boite, SUPPRIMER};
use crate::actions::chantier::{agir_au_chantier, avec_chantier};
use crate::actions::ne_repond_plus;
use crate::incidents::signaler;
use crate::journal;
use crate::liaison::actions::possibles::est_muette;
use crate::liaison::resultats::avis_du_doute;
use crate::liaison::{Liaison, Regard};

impl Liaison {
    /// Maj+Suppr : la boîte C s'ouvre sur les éléments choisis. Des résultats se relisent avant ; si
    /// l'utilisateur est passé à autre chose entre-temps, rien ne s'ouvre. Ni si l'un d'eux n'a pas pu
    /// être relu : dans le doute, rien ne s'efface pour de bon (R1064).
    pub(in crate::liaison) fn demander_la_suppression(&mut self) {
        if self.nav.panneau().ailleurs().is_some() {
            return self.demander_d_effacer_la_bas();
        }
        let chemins = self.chemins_des_cibles();
        self.relire_puis(chemins, |liaison, relecture| {
            if !relecture.a_l_identique || liaison.boite.is_some() {
                return;
            }
            match relecture.illisibles {
                0 => liaison.confirmer_la_suppression_du_choix(),
                n => liaison.dire(avis_du_doute(n)),
            }
        });
    }

    /// La boîte C s'ouvre sur les éléments choisis, dont le chantier réserve la suppression dès
    /// maintenant (R725).
    fn confirmer_la_suppression_du_choix(&mut self) {
        let chemins = self.chemins_des_cibles();
        let cibles = self.nav.panneau().cibles();
        let Some(premier) = cibles.first() else {
            return;
        };
        let caches = cibles.iter().filter(|e| attr::est_cache(e.attributs));
        let (titre, message) = confirmation_suppression(
            cibles.len(),
            caches.count(),
            &premier.nom_affiche(),
            premier.est_dossier,
            premier.jete.is_some(),
        );
        let origine = self.origine();
        // Le chantier pris, ce qui n'arrive pas ici, rien ne s'ouvre.
        let Some(reserve) = avec_chantier(|c| c.reserver_la_suppression(origine, chemins)) else {
            signaler(
                "Supprimer définitivement pendant un traitement du chantier : la boîte ne s'ouvre pas",
            );
            return;
        };
        let regard = Box::new(Regard::de(&self.nav));
        let boite = Boite::Suppression { regard, reserve };
        self.demander_confirmation(boite, titre, message, SUPPRIMER);
    }

    /// La suppression réservée se fait, si rien n'a changé depuis l'ouverture de la boîte.
    pub(super) fn supprimer_la_reserve(&mut self, regard: &Regard, reserve: u64) {
        // Son partage s'est tu pendant que la boîte attendait.
        if est_muette(Some(self.nav.panneau())) {
            rendre_la_reserve(reserve);
            return self.dire(format!("{}.", ne_repond_plus()));
        }
        if !regard.tient(&self.nav) {
            journal::info("Suppression définitive écartée : le dossier ou le choix a changé");
            rendre_la_reserve(reserve);
            return;
        }
        agir_au_chantier(move |c| c.confirmer_la_reserve(reserve));
    }
}

/// La boîte C fermée sans rien effacer, sa réserve ne tient plus rien.
pub(super) fn rendre_la_reserve(reserve: u64) {
    agir_au_chantier(move |c| {
        c.rendre_la_reserve(reserve);
        Vec::new()
    });
}
