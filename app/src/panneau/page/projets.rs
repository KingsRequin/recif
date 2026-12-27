//! Les projets d'une page (R1205, R1254) : une fois un dossier là, un coup d'œil à sa racine dit sa sorte et sa
//! branche, sur un ouvrier. Sa fiche se montre sans l'attendre, et un disque muet ne retient que les siennes.

use std::ffi::OsString;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use recif_core::pages::IdPage;
use recif_core::projet::Projet;

use super::Panneau;
use crate::exterieur;
use crate::ouvriers::{Lecture, nouvelle_generation};

/// Ce que montre la fiche d'un projet. Sur la page Projets, chaque dossier en est un ; ailleurs, celui dont la
/// racine le dit. Un jeu n'en est jamais un.
pub(super) fn projet_montre(id: &IdPage, est_dossier: bool, projet: &Projet) -> Option<Projet> {
    let en_est_un =
        est_dossier && *id != IdPage::jeux() && (*id == IdPage::projets() || !projet.est_vide());
    en_est_un.then(|| projet.clone())
}

impl Panneau {
    /// Demande ce que disent les racines de ces dossiers, tous d'un même disque.
    pub(super) fn regarder_les_projets(&mut self, dossiers: Vec<PathBuf>) {
        let page = self.page_montree_mut();
        let Some(page) = page.filter(|page| page.id != IdPage::jeux() && !dossiers.is_empty())
        else {
            return;
        };
        let numero = nouvelle_generation();
        for dossier in &dossiers {
            if let Some(connue) = page.connues.get_mut(dossier.as_os_str()) {
                connue.regard = numero;
            }
        }
        let (retour, noms) = (self.retour.clone(), dossiers.clone());
        let rendre = Arc::new(move |vus: Vec<Option<Projet>>| {
            let noms = noms.iter().map(|dossier| dossier.clone().into_os_string());
            retour(Lecture::Projets {
                numero,
                vus: noms.zip(vus).collect(),
            });
        });
        exterieur::avec(|e| e.regarder_les_projets(dossiers, rendre));
    }

    /// Un disque a dit ce que sont ces dossiers ; vrai si une fiche a changé. Ce qui n'a pas pu se lire reste
    /// ce qu'on en savait, et se relira au retour sur la page.
    pub(in crate::panneau) fn recevoir_les_projets(
        &mut self,
        numero: u64,
        vus: Vec<(OsString, Option<Projet>)>,
    ) -> bool {
        let Some(page) = self.page_montree_mut() else {
            return false;
        };
        let mut changees = Vec::new();
        for (nom, vu) in vus {
            let connue = page.connues.get_mut(&nom);
            let Some(connue) = connue.filter(|connue| connue.regard == numero) else {
                continue;
            };
            connue.regard = 0;
            if let Some(vu) = vu.filter(|vu| *vu != connue.projet) {
                connue.projet = vu;
                let projet = projet_montre(&page.id, true, &connue.projet);
                changees.push((nom, projet));
            }
        }
        // Celles d'un onglet endormi ne se montrent pas.
        let Some(montrees) = page.fiches.as_mut().filter(|_| !changees.is_empty()) else {
            return false;
        };
        let fiches = Rc::make_mut(montrees);
        for (nom, projet) in changees {
            if let Some(fiche) = fiches.get_mut(&nom) {
                fiche.projet = projet;
            }
        }
        let fiches = montrees.clone();
        if !self.en_partout() {
            self.contenu.borrow_mut().changer_les_fiches(fiches);
        }
        true
    }
}
