//! Effacer plusieurs fichiers à la fois au téléphone (R2749). Seul, chacun paie une commande : presque tout son temps passe à la lancer, pas à
//! effacer. Ici, un seul `rm` les nomme tous ; ce qui est regardé avant, et relu après, est le même que pour un seul (`gestes`).

use recif_core::apercu::Jeton;
use recif_core::distant::adb::{self, Geste};
use recif_core::distant::commande::Commande;
use recif_core::distant::{CheminDistant, Genre, Panne};

use super::SessionAdb;
use super::commandes::{Fin, GRACE};
use super::ensemble::en_lignes;
use crate::effacement::{Efface, Effaces, Juger, sort_d_un_seul};

/// Combien de fichiers par commande : un arrêt attend la fin de celle qui est partie, et une coupure les met tous en doute.
pub(super) const A_LA_FOIS: usize = 16;

impl SessionAdb {
    pub(super) fn effacer_ensemble(
        &mut self,
        chemins: &[&CheminDistant],
        juger: Option<&mut Juger>,
        jeton: &Jeton,
    ) -> Effaces {
        let mut sorts = vec![Efface::PasTente; chemins.len()];
        let fait = self.effacer_ceux_la(chemins, juger, &mut sorts, jeton);
        let partis = chemins.iter().zip(&sorts);
        let partis = partis.filter(|(_, sort)| matches!(sort, Efface::Parti | Efface::Absent));
        (self.suivi).rayer_tous(partis.map(|(chemin, _)| *chemin));
        (sorts, fait)
    }

    fn effacer_ceux_la(
        &mut self,
        chemins: &[&CheminDistant],
        mut juger: Option<&mut Juger>,
        sorts: &mut [Efface],
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        for (chemin, sort) in chemins.iter().zip(&mut *sorts) {
            if let Err(panne) = adb::demande(Geste::Etat, chemin) {
                *sort = Efface::Refuse(panne);
            }
        }
        let rangs = (0..chemins.len()).filter(|&rang| sorts[rang] == Efface::PasTente);
        let rangs: Vec<_> = rangs.collect();
        if rangs.is_empty() {
            return Ok(());
        }
        let vises: Vec<_> = rangs.iter().map(|&rang| chemins[rang]).collect();
        let vus = self.voir_tous(&vises, jeton)?;
        let (mut fichiers, mut liens) = (Vec::new(), Vec::new());
        for (rang, vu) in rangs.into_iter().zip(vus) {
            let etat = match vu {
                Ok(Some(vu)) => vu.etat,
                Ok(None) => {
                    sorts[rang] = Efface::Absent;
                    continue;
                }
                Err(panne) => {
                    sorts[rang] = Efface::Refuse(panne);
                    continue;
                }
            };
            if let Some(juger) = &mut juger {
                // Juger peut attendre longtemps un partage : l'arrêt n'attend que celui en cours.
                if jeton.perime() {
                    return Err(Panne::Arretee);
                }
                if !juger(rang, &etat) {
                    sorts[rang] = Efface::Garde;
                    continue;
                }
            }
            match etat.genre {
                Genre::Fichier | Genre::Special => fichiers.push(rang),
                // Celui de premier niveau reste, et le savoir demande plus.
                Genre::Lien => liens.push(rang),
                Genre::Dossier => sorts[rang] = Efface::Refuse(Panne::PasUnFichier),
                Genre::Illisible => sorts[rang] = Efface::Refuse(Panne::NonPrisEnCharge),
            }
        }
        let longueurs = fichiers
            .iter()
            .map(|&rang| Commande::Effacer(chemins[rang]).ligne().len());
        let mut reste = &fichiers[..];
        for combien in en_lignes(longueurs, A_LA_FOIS) {
            let ceux_ci;
            (ceux_ci, reste) = reste.split_at(combien);
            self.effacer_ces_fichiers(chemins, ceux_ci, sorts, jeton)?;
        }
        for rang in liens {
            let fait = self.effacer(chemins[rang], jeton);
            let arret;
            (sorts[rang], arret) = sort_d_un_seul(fait);
            arret?;
        }
        Ok(())
    }

    /// Un seul `rm`, puis ce qu'il a fait : seul ce qui n'y est plus est parti, et seul ce qui se relit là peut être refusé.
    fn effacer_ces_fichiers(
        &mut self,
        chemins: &[&CheminDistant],
        rangs: &[usize],
        sorts: &mut [Efface],
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        let vises: Vec<_> = rangs.iter().map(|&rang| chemins[rang]).collect();
        let (refus, perdue) = match self.lancer(&Commande::EffacerTous(&vises), Some(GRACE), jeton)
        {
            Ok(Fin::Bien(_)) => (None, None),
            // `rm` dit une phrase par refus : la dernière vaut pour tous ceux qui restent.
            Ok(Fin::Mal(panne)) => (Some(panne), None),
            Err(panne) if panne.ferme_la_session() => (None, Some(panne)),
            // Elle n'est pas partie.
            Err(panne) => return Err(panne),
        };
        // Jusqu'à la relecture, rien ne dit s'ils y sont encore.
        rangs
            .iter()
            .for_each(|&rang| sorts[rang] = Efface::Incertain);
        let vus = match self.relire(jeton, |s, jeton| s.voir_tous(&vises, jeton)) {
            Ok(vus) => vus,
            Err(panne) => {
                let relue = Some(panne).filter(|panne| panne.ferme_la_session());
                return Err(perdue.or(relue).unwrap_or(Panne::Incertaine));
            }
        };
        for (&rang, vu) in rangs.iter().zip(&vus) {
            sorts[rang] = match (vu, refus) {
                (Ok(None), _) => Efface::Parti,
                (Ok(Some(_)), Some(panne)) => Efface::Refuse(panne),
                // Il ne se relit pas ; ou il est là sans avoir été refusé : la réponse s'est perdue, ou un autre vient de le refaire.
                _ => Efface::Incertain,
            };
        }
        match rangs.iter().any(|&rang| sorts[rang] == Efface::Incertain) {
            true => Err(perdue.unwrap_or(Panne::Incertaine)),
            false => Ok(()),
        }
    }
}
