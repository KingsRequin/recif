//! Accès en lecture seule aux serveurs multimédias de « Ce PC ».
//! Aucun chemin n'est confié à un programme externe et aucun provisoire n'est écrit.

use std::io::Read;
use std::ops::ControlFlow;

use recif_core::apercu::Jeton;
use recif_core::distant::{
    CheminDistant, EntreeDistante, Etat, Genre, Multimedia, Panne, Place, Voulu,
};
use recif_sys::multimedia;

use crate::Lointain;

pub(super) struct Session(pub(super) Multimedia);

impl Lointain for Session {
    fn depart(&mut self, jeton: &Jeton) -> Result<CheminDistant, Panne> {
        if jeton.perime() {
            return Err(Panne::Arretee);
        }
        Ok(CheminDistant::racine())
    }

    fn lister(
        &mut self,
        dossier: &CheminDistant,
        jeton: &Jeton,
        lot: &mut dyn FnMut(Vec<EntreeDistante>) -> ControlFlow<()>,
    ) -> Result<(), Panne> {
        let liste = multimedia::lister(self.0.texte(), dossier, jeton)?;
        if jeton.perime() || (!liste.is_empty() && lot(liste).is_break()) {
            return Err(Panne::Arretee);
        }
        Ok(())
    }

    fn etat(&mut self, chemin: &CheminDistant, jeton: &Jeton) -> Result<Etat, Panne> {
        if jeton.perime() {
            return Err(Panne::Arretee);
        }
        if chemin.parent().is_none() {
            return Ok(Etat {
                genre: Genre::Dossier,
                ..Etat::default()
            });
        }
        multimedia::etat_de(self.0.texte(), chemin, jeton)
    }

    fn etat_suivi(&mut self, chemin: &CheminDistant, jeton: &Jeton) -> Result<Etat, Panne> {
        self.etat(chemin, jeton)
    }

    fn chemin_reel(
        &mut self,
        chemin: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<CheminDistant, Panne> {
        self.etat(chemin, jeton)?;
        Ok(chemin.clone())
    }

    fn cible(&mut self, _: &CheminDistant, _: &Jeton) -> Result<Vec<u8>, Panne> {
        Err(Panne::NonPrisEnCharge)
    }

    fn lire(
        &mut self,
        chemin: &CheminDistant,
        au_plus: Option<u64>,
        jeton: &Jeton,
        bloc: &mut dyn FnMut(&[u8]) -> ControlFlow<()>,
    ) -> Result<u64, Panne> {
        multimedia::lire(self.0.texte(), chemin, au_plus, jeton, bloc)
    }

    fn place(&mut self, _: &CheminDistant, _: &Jeton) -> Result<Option<Place>, Panne> {
        Ok(None)
    }

    fn est_protege(&mut self, _: &CheminDistant, _: &Jeton) -> Result<bool, Panne> {
        Ok(true)
    }

    fn ecrire_provisoire(
        &mut self,
        provisoire: &CheminDistant,
        _: &mut dyn Read,
        _: u64,
        _: &Voulu,
        _: &Jeton,
        _: &mut dyn FnMut(u64),
    ) -> Result<Etat, Panne> {
        if !provisoire.est_provisoire() {
            return Err(Panne::Interne);
        }
        Err(Panne::DroitRefuse)
    }

    fn mettre_en_place(
        &mut self,
        _: &CheminDistant,
        _: &CheminDistant,
        _: &Jeton,
    ) -> Result<(), Panne> {
        Err(Panne::DroitRefuse)
    }

    fn remplacer(&mut self, _: &CheminDistant, _: &CheminDistant, _: &Jeton) -> Result<(), Panne> {
        Err(Panne::DroitRefuse)
    }

    fn renommer(&mut self, _: &CheminDistant, _: &CheminDistant, _: &Jeton) -> Result<(), Panne> {
        Err(Panne::DroitRefuse)
    }

    fn creer_dossier(&mut self, _: &CheminDistant, _: &Jeton) -> Result<(), Panne> {
        Err(Panne::DroitRefuse)
    }

    fn supprimer_fichier(&mut self, _: &CheminDistant, _: &Jeton) -> Result<(), Panne> {
        Err(Panne::DroitRefuse)
    }

    fn supprimer_dossier_vide(&mut self, _: &CheminDistant, _: &Jeton) -> Result<(), Panne> {
        Err(Panne::DroitRefuse)
    }
}

#[cfg(test)]
mod tests;
