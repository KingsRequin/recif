//! Lire un dossier ouvert, lot par lot, et dire où mènent ses liens.

use std::ops::ControlFlow;

use recif_core::apercu::Jeton;
use recif_core::distant::sftp::{Demande, Nomme, Reponse, statut};
use recif_core::distant::{CheminDistant, EntreeDistante, Genre, NomDistant, Panne};

use super::conduite::EN_VOL_MAX;
use super::{SessionSftp, a_demander};

/// Les lots faits de `.` et `..` seulement : un serveur honnête les dit une fois chacun.
const LOTS_VIDES_MAX: usize = 2;

/// Le plus long nom qu'un serveur puisse donner, bien au-delà des 255 octets d'un système : un paquet entier n'en est pas un.
pub(super) const NOM_MAX: usize = 4 << 10;
/// La place de tous les noms d'un dossier, au plus : au-delà, ce n'est plus un dossier.
pub(super) const NOMS_MAX: usize = 128 << 20;

/// Un nom que rien ne porte, sans doute ; et s'il est là, cela convient aussi.
const UN_NOM: &[u8] = b".recif";

impl SessionSftp {
    /// Ouvre un dossier, le lit, et le referme. Vide, il l'est vraiment : OpenSSH saute sans rien dire chaque nom qu'il ne peut
    /// pas regarder, et un dossier qui se lit sans se traverser ne montre rien.
    pub(super) fn parcourir(
        &mut self,
        dossier: &CheminDistant,
        jeton: &Jeton,
        lot: &mut dyn FnMut(Vec<EntreeDistante>) -> ControlFlow<()>,
    ) -> Result<(), Panne> {
        let (mut ouvert, mut vide) = (false, true);
        let demande = Demande::OuvrirDossier(a_demander(dossier)?);
        let lu = self.avec_une_poignee(&demande, jeton, |s, poignee| {
            ouvert = true;
            s.lire_un_dossier(dossier, poignee, jeton, &mut |entrees| {
                vide = false;
                lot(entrees)
            })
        });
        match lu {
            Ok(()) if vide => {
                let nom = NomDistant::new(UN_NOM).ok_or(Panne::Interne)?;
                let dedans = dossier.joindre(&nom);
                match self.demander_l_etat(&Demande::Etat(dedans.octets()), jeton) {
                    Err(Panne::DroitRefuse) => Err(Panne::DroitRefuse),
                    Err(panne) if panne.ferme_la_session() || panne == Panne::Arretee => Err(panne),
                    _ => Ok(()),
                }
            }
            // Refusé d'emblée : OpenSSH ne dit pas si c'est faute d'être là, ou d'être un dossier.
            Err(Panne::Introuvable | Panne::Autre) if !ouvert => {
                match self.suivre(dossier.octets(), jeton)?.genre {
                    Genre::Dossier | Genre::Illisible => lu,
                    _ => Err(Panne::PasUnDossier),
                }
            }
            _ => lu,
        }
    }

    /// Remet, lot par lot, ce que dit une poignée de dossier.
    fn lire_un_dossier(
        &mut self,
        dossier: &CheminDistant,
        poignee: &[u8],
        jeton: &Jeton,
        lot: &mut dyn FnMut(Vec<EntreeDistante>) -> ControlFlow<()>,
    ) -> Result<(), Panne> {
        let (mut vides, mut octets) = (0, 0);
        loop {
            let demande = Demande::LireDossier(poignee);
            let recus = self
                .conduite
                .poser(&demande, jeton, |reponse| match reponse {
                    // Un lot vide ne serait suivi d'aucun autre : c'est aussi la fin.
                    Reponse::Statut(statut::FIN) => Some(None),
                    Reponse::Noms(noms) if noms.is_empty() => Some(None),
                    Reponse::Noms(noms) => Some(Some(entrees(noms))),
                    _ => None,
                })?;
            let Some(entrees) = recus else {
                return Ok(());
            };
            let mut entrees = entrees?;
            octets += entrees.iter().map(|e| e.nom.octets().len()).sum::<usize>();
            if octets > self.noms_max {
                return Err(Panne::ReponseIllisible);
            }
            self.suivre_les_liens(dossier, &mut entrees, jeton)?;
            if entrees.is_empty() {
                vides += 1;
                if vides > LOTS_VIDES_MAX {
                    return Err(Panne::ReponseIllisible);
                }
            } else if lot(entrees).is_break() {
                return Err(Panne::Arretee);
            }
        }
    }

    /// Dit de chaque lien le genre de sa cible, en rafale. Une cible qui ne se dit pas, ou un nom trop long pour se
    /// demander, laisse le lien cassé.
    fn suivre_les_liens(
        &mut self,
        dossier: &CheminDistant,
        entrees: &mut [EntreeDistante],
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        let mut liens: Vec<_> = (entrees.iter_mut())
            .filter(|entree| entree.etat.genre == Genre::Lien)
            .map(|lien| (dossier.joindre(&lien.nom), lien))
            .filter(|(chemin, _)| a_demander(chemin).is_ok())
            .collect();
        for rafale in liens.chunks_mut(EN_VOL_MAX) {
            let mut demandes = Vec::with_capacity(rafale.len());
            for (chemin, _) in rafale.iter() {
                let demande = Demande::EtatSuivi(chemin.octets());
                demandes.push(self.conduite.demander(&demande, jeton)?);
            }
            for _ in 0..rafale.len() {
                let (numero, corps) = self.conduite.recevoir(jeton)?;
                let (_, reponse) = Reponse::lire(&corps).map_err(|_| Panne::ReponseIllisible)?;
                let rang = demandes.iter().position(|demande| *demande == numero);
                rafale[rang.ok_or(Panne::ReponseIllisible)?].1.cible = match reponse {
                    Reponse::Etat(attributs) => Some(attributs.etat().genre),
                    Reponse::Statut(_) => None,
                    _ => return Err(Panne::ReponseIllisible),
                };
            }
        }
        Ok(())
    }
}

/// Les éléments d'un lot, sans `.` ni `..`, que tout serveur y met ; un autre nom impossible, ou démesuré, arrête tout (R2219).
fn entrees(noms: &[Nomme]) -> Result<Vec<EntreeDistante>, Panne> {
    let vrais = noms.iter().filter(|n| !matches!(n.nom, b"." | b".."));
    let entree = |n: &Nomme| {
        let nom = Some(n.nom).filter(|nom| nom.len() <= NOM_MAX);
        Ok(EntreeDistante {
            nom: nom.and_then(NomDistant::new).ok_or(Panne::NomImpossible)?,
            etat: n.attributs.etat(),
            cible: None,
        })
    };
    vrais.map(entree).collect()
}
