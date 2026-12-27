//! Mettre un envoi à sa place : sous un nom libre, ou à la place d'un fichier.
//!
//! Un envoi reste ouvert, et n'est qu'à son compte, jusqu'à ce moment. Ses droits et ses propriétaires se règlent par cette poignée,
//! jamais par son nom : dans un dossier qui n'est pas à nous, un autre compte peut mettre un lien à sa place, et c'est la cible de
//! ce lien qui les recevrait.

use recif_core::apercu::Jeton;
use recif_core::distant::sftp::{Attributs, Demande, avec_des_textes, extension};
use recif_core::distant::{CheminDistant, Etat, Genre, Panne};

use super::ecriture::fait;
use super::{SessionSftp, a_demander};

/// Un provisoire que cette session a écrit.
pub(super) struct Envoye {
    pub chemin: CheminDistant,
    /// `None` : refermé ; plus rien ne se règle.
    pub poignee: Option<Vec<u8>>,
    /// Ceux qu'il aura sous un nom neuf.
    pub droits: u32,
    /// Ceux qu'il a reçus en naissant.
    pub proprietaires: Option<(u32, u32)>,
    /// Un remplacement manqué lui a donné ceux d'un ancien.
    pub en_ancien: bool,
}

impl SessionSftp {
    fn rang(&self, provisoire: &CheminDistant) -> Result<usize, Panne> {
        let rang = self.envoyes.iter().position(|e| e.chemin == *provisoire);
        rang.ok_or(Panne::Interne)
    }

    /// Ne tient plus ce provisoire, s'il en est un d'ici : il est à sa place, ou va s'effacer.
    pub(super) fn lacher(&mut self, provisoire: &CheminDistant) -> Result<(), Panne> {
        let Ok(rang) = self.rang(provisoire) else {
            return Ok(());
        };
        match self.envoyes.swap_remove(rang).poignee {
            Some(poignee) => self.conduite.fermer(&poignee),
            None => Ok(()),
        }
    }

    /// Règle le fichier que tient cette poignée. L'hôte peut refuser : l'état relu dit ce qu'il en est.
    pub(super) fn regler(
        &mut self,
        poignee: &[u8],
        attributs: Attributs,
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        let demande = Demande::ReglerOuvert { poignee, attributs };
        match self.conduite.poser(&demande, jeton, fait) {
            Err(panne) if panne.ferme_la_session() || panne == Panne::Arretee => Err(panne),
            _ => Ok(()),
        }
    }

    /// Referme le provisoire, qui va prendre un nom. Un disque peut ne dire qu'ici qu'il n'a pas tout pris : il ne se place plus.
    fn refermer(&mut self, provisoire: &CheminDistant, jeton: &Jeton) -> Result<(), Panne> {
        let rang = self.rang(provisoire)?;
        let Some(poignee) = self.envoyes[rang].poignee.take() else {
            return Ok(());
        };
        let ferme = self.conduite.poser(&Demande::Fermer(&poignee), jeton, fait);
        if !matches!(ferme, Ok(()) | Err(Panne::Arretee)) {
            self.envoyes.swap_remove(rang);
        }
        ferme
    }

    /// Donne au provisoire un nom que rien ne porte.
    pub(super) fn nommer(
        &mut self,
        provisoire: &CheminDistant,
        arrivee: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        let rang = self.rang(provisoire)?;
        let Envoye {
            poignee, en_ancien, ..
        } = &self.envoyes[rang];
        let (poignee, en_ancien) = (poignee.clone(), *en_ancien);
        if en_ancien && poignee.is_none() {
            return Err(Panne::AChange);
        }
        let parti = self.permettre(provisoire, arrivee, jeton)?;
        if let Some(poignee) = poignee {
            if en_ancien {
                let attributs = Attributs {
                    proprietaires: self.envoyes[rang].proprietaires,
                    ..Attributs::default()
                };
                self.regler(&poignee, attributs, jeton)?;
            }
            let attributs = Attributs {
                mode: Some(self.envoyes[rang].droits),
                ..Attributs::default()
            };
            self.regler(&poignee, attributs, jeton)?;
            self.envoyes[rang].en_ancien = false;
        }
        self.refermer(provisoire, jeton)?;
        self.deplacer(provisoire, arrivee, &parti, jeton)
    }

    /// Met le provisoire à la place du fichier auquel mène `arrivee`, avec ses droits et ses propriétaires (R2215).
    pub(super) fn prendre_la_place(
        &mut self,
        provisoire: &CheminDistant,
        arrivee: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        let rang = self.rang(provisoire)?;
        let neuf = self.present(provisoire, jeton)?;
        let ancien = self.suivre(a_demander(arrivee)?, jeton)?;
        if neuf.genre != Genre::Fichier || ancien.genre != Genre::Fichier {
            return Err(Panne::PasUnFichier);
        }
        let vrai = self.demander_un_chemin(arrivee.octets(), jeton)?;
        let avant = self.present(&vrai, jeton)?;
        let ici = self.situer(provisoire, jeton)?;
        if ici.parent() != vrai.parent() {
            return Err(Panne::Interne);
        }
        if !self.sait_remplacer {
            return Err(Panne::NonPrisEnCharge);
        }
        // Sans poignée, il faudrait le régler par son nom.
        let poignee = self.envoyes[rang].poignee.clone().ok_or(Panne::AChange)?;
        self.envoyes[rang].en_ancien = true;
        self.donner_les_droits(&poignee, &neuf, &ancien, jeton)?;
        let relu = self.present(&ici, jeton)?;
        if relu.genre != Genre::Fichier || relu.taille != neuf.taille {
            return Err(Panne::AChange);
        }
        if siens(&relu) != siens(&ancien) || relu.droits != ancien.droits {
            return Err(Panne::ProprietaireRefuse);
        }
        self.refermer(provisoire, jeton)?;
        let demande = Demande::Etendue {
            nom: extension::REMPLACER,
            reste: &avec_des_textes(&[ici.octets(), vrai.octets()]),
        };
        match self.conduite.changer(&demande, jeton, fait) {
            // Parti, il a pris la place : ce qu'un autre en fait ensuite n'y change rien.
            Ok(()) => match self.relire(&ici, jeton)? {
                None => Ok(()),
                Some(_) => Err(Panne::Incertaine),
            },
            Err(panne) if panne.ferme_la_session() || panne == Panne::Arretee => Err(panne),
            // Refusé, à condition que l'ancien le montre.
            Err(panne) => match self.relire(&vrai, jeton)? == Some(avant) {
                true => Err(panne),
                false => Err(Panne::Incertaine),
            },
        }
    }

    /// Donne à ce que tient la poignée les propriétaires, puis les droits de l'ancien.
    fn donner_les_droits(
        &mut self,
        poignee: &[u8],
        neuf: &Etat,
        ancien: &Etat,
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        if siens(neuf) != siens(ancien) {
            let attributs = Attributs {
                proprietaires: ancien.proprietaire.zip(ancien.groupe),
                ..Attributs::default()
            };
            self.regler(poignee, attributs, jeton)?;
        }
        // Toujours après : changer de propriétaire ôte des droits.
        let attributs = Attributs {
            mode: ancien.droits,
            ..Attributs::default()
        };
        self.regler(poignee, attributs, jeton)
    }
}

fn siens(etat: &Etat) -> (Option<u32>, Option<u32>) {
    (etat.proprietaire, etat.groupe)
}
