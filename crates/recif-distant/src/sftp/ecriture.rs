//! Envoyer un fichier : sous un nom provisoire, en rafale, puis relu.

use std::io::Read;
use std::time::Duration;

use recif_core::apercu::Jeton;
use recif_core::distant::sftp::{
    Attributs, Demande, Reponse, acces, avec_des_textes, extension, panne_d_un_changement, statut,
};
use recif_core::distant::{CheminDistant, Etat, Genre, Panne, Voulu};

use super::conduite::{EN_VOL_MAX, EN_VOL_OCTETS};
use super::livraison::Envoye;
use super::{SessionSftp, a_demander};
use crate::provisoire::{DROITS, remplir};

/// Vider un gros fichier sur un disque lent prend plus de temps qu'aucune autre réponse.
pub(super) const PATIENCE_DU_DISQUE: Duration = Duration::from_secs(300);

/// Tant qu'il n'est pas à sa place, personne d'autre ne le lit.
pub(super) const DROITS_PENDANT: u32 = 0o600;

/// « Fait », sans autre contenu.
pub(super) fn fait(reponse: &Reponse) -> Option<()> {
    matches!(reponse, Reponse::Statut(statut::FAIT)).then_some(())
}

impl SessionSftp {
    pub(super) fn ecrire(
        &mut self,
        provisoire: &CheminDistant,
        source: &mut dyn Read,
        taille: u64,
        voulu: &Voulu,
        jeton: &Jeton,
        avance: &mut dyn FnMut(u64),
    ) -> Result<Etat, Panne> {
        let chemin = a_demander(provisoire)?;
        self.ranger(provisoire, jeton)?;
        // Noté avant d'exister : coupé entre les deux, il n'y a rien à effacer.
        self.suivi.noter(provisoire);
        let demande = Demande::Ouvrir {
            chemin,
            acces: acces::ECRIRE | acces::CREER | acces::NEUF,
            attributs: Attributs {
                mode: Some(DROITS_PENDANT),
                ..Attributs::default()
            },
        };
        let ouvert = self
            .conduite
            .changer(&demande, jeton, |reponse| match reponse {
                Reponse::Poignee(poignee) => Some(poignee.to_vec()),
                _ => None,
            });
        let poignee = match ouvert {
            Ok(poignee) => poignee,
            // Peut-être né quand même : la note reste.
            Err(panne) if panne.ferme_la_session() => return Err(panne),
            Err(panne) => {
                self.suivi.rayer(provisoire);
                return Err(self.pourquoi_pas_cree(provisoire, panne, jeton));
            }
        };
        // Un autre a effacé celui d'avant, et son nom ressert.
        self.lacher(provisoire)?;
        // Jusqu'ici, rien d'autre que ce provisoire n'a changé : un arrêt se prend aussitôt.
        self.conduite.tient = false;
        let ecrit = (self.verser(&poignee, source, taille, jeton, avance))
            .and_then(|()| self.achever(&poignee, voulu, jeton))
            .and_then(|()| self.relire_l_envoi(chemin, taille, jeton));
        match ecrit {
            Ok(etat) => {
                self.envoyes.push(Envoye {
                    chemin: provisoire.clone(),
                    poignee: Some(poignee),
                    droits: voulu.droits.unwrap_or(DROITS) & 0o7777,
                    proprietaires: etat.proprietaire.zip(etat.groupe),
                    en_ancien: false,
                });
                Ok(etat)
            }
            // Coupé : il reste là-bas, et la note avec lui.
            Err(panne) if panne.ferme_la_session() => Err(panne),
            Err(panne) => {
                self.conduite.oublier();
                self.conduite.fermer(&poignee)?;
                Err(self.abandonner(provisoire, taille, panne, jeton))
            }
        }
    }

    /// Envoie toute la source, plusieurs morceaux à la fois ; `avance` ne compte que ce que l'hôte a confirmé.
    fn verser(
        &mut self,
        poignee: &[u8],
        source: &mut dyn Read,
        taille: u64,
        jeton: &Jeton,
        avance: &mut dyn FnMut(u64),
    ) -> Result<(), Panne> {
        let mut place = vec![0; self.ecriture as usize];
        let d_avance = (EN_VOL_OCTETS / place.len()).clamp(1, EN_VOL_MAX);
        let mut en_vol: Vec<(u32, usize)> = Vec::with_capacity(d_avance);
        let (mut position, mut confirmes) = (0, 0);
        loop {
            while position < taille && en_vol.len() < d_avance {
                if jeton.perime() {
                    return Err(Panne::Arretee);
                }
                let reste = usize::try_from(taille - position).unwrap_or(usize::MAX);
                let voulus = reste.min(place.len());
                if remplir(source, &mut place[..voulus])? < voulus {
                    return Err(Panne::AChange);
                }
                let demande = Demande::Ecrire {
                    poignee,
                    position,
                    octets: &place[..voulus],
                };
                en_vol.push((self.conduite.demander(&demande, jeton)?, voulus));
                position += voulus as u64;
            }
            if en_vol.is_empty() {
                break;
            }
            let (numero, corps) = self.conduite.recevoir(jeton)?;
            let rang = en_vol.iter().position(|(n, _)| *n == numero);
            let (_, octets) = en_vol.swap_remove(rang.ok_or(Panne::ReponseIllisible)?);
            match Reponse::lire(&corps) {
                Ok((_, Reponse::Statut(statut::FAIT))) => {}
                Ok((_, Reponse::Statut(statut))) => return Err(panne_d_un_changement(statut)),
                _ => return Err(Panne::ReponseIllisible),
            }
            confirmes += octets as u64;
            avance(confirmes);
        }
        // Elle a grandi depuis qu'on l'a mesurée.
        match remplir(source, &mut [0])? {
            0 => Ok(()),
            _ => Err(Panne::AChange),
        }
    }

    /// Fait écrire le fichier sur le disque, puis lui donne sa date. L'hôte peut la refuser : l'état rendu à la fin dit ce qu'il en
    /// est. Ses droits attendent sa mise en place.
    fn achever(&mut self, poignee: &[u8], voulu: &Voulu, jeton: &Jeton) -> Result<(), Panne> {
        if self.sait_vider {
            let demande = Demande::Etendue {
                nom: extension::VIDER,
                reste: &avec_des_textes(&[poignee]),
            };
            let avant = self.conduite.patience;
            self.conduite.patience = avant.max(PATIENCE_DU_DISQUE);
            let vide = self
                .conduite
                .poser(&demande, jeton, |reponse| match reponse {
                    // Un disque qui ne sait pas se vider n'a rien perdu ; un échec, lui, peut avoir perdu des octets.
                    Reponse::Statut(statut::FAIT | statut::MAUVAIS | statut::INCONNU) => Some(()),
                    _ => None,
                });
            self.conduite.patience = avant;
            vide?;
        }
        let Some(date) = voulu.modifie.and_then(|date| u32::try_from(date).ok()) else {
            return Ok(());
        };
        let attributs = Attributs {
            dates: Some((date, date)),
            ..Attributs::default()
        };
        self.regler(poignee, attributs, jeton)
    }

    fn relire_l_envoi(&mut self, chemin: &[u8], taille: u64, jeton: &Jeton) -> Result<Etat, Panne> {
        let etat = self.demander_l_etat(&Demande::Etat(chemin), jeton)?;
        match etat.genre {
            Genre::Fichier if etat.taille == taille => Ok(etat),
            // Un serveur qui ne dit pas le mode : rien ne se prouverait ensuite.
            Genre::Illisible => Err(Panne::NonPrisEnCharge),
            _ => Err(Panne::AChange),
        }
    }

    /// Efface un envoi manqué, et rend pourquoi il l'est. Ce qui n'est pas confirmé effacé reste au carnet.
    fn abandonner(
        &mut self,
        provisoire: &CheminDistant,
        taille: u64,
        panne: Panne,
        jeton: &Jeton,
    ) -> Panne {
        self.conduite.oublier();
        // Même après un arrêt, le temps que l'hôte réponde.
        self.conduite.tient = true;
        let efface = (self.conduite).poser(&Demande::Effacer(provisoire.octets()), jeton, fait);
        match efface {
            Ok(()) | Err(Panne::Introuvable) => self.suivi.rayer(provisoire),
            // Il répondra plus tard : ce n'est pas une panne de la session.
            Err(Panne::Muet) if jeton.perime() => self.conduite.oublier(),
            Err(panne) if panne.ferme_la_session() => return panne,
            Err(_) => {}
        }
        match panne {
            Panne::Autre => self.peut_etre_plein(provisoire, taille, jeton),
            _ => panne,
        }
    }

    /// OpenSSH ne dit pas qu'un disque est plein : il a échoué, et n'a pas la place de ce qu'on lui donnait.
    fn peut_etre_plein(&mut self, chemin: &CheminDistant, taille: u64, jeton: &Jeton) -> Panne {
        let dossier = chemin.parent().unwrap_or_else(CheminDistant::racine);
        match self.demander_le_volume(dossier.octets(), jeton) {
            Ok(Some(volume)) if volume.place.libre < taille => Panne::PlacePleine,
            Err(panne) if panne.ferme_la_session() => panne,
            _ => Panne::Autre,
        }
    }

    /// Pourquoi rien n'a pu naître sous ce nom, `panne` étant ce qu'en dit l'hôte.
    pub(super) fn pourquoi_pas_cree(
        &mut self,
        chemin: &CheminDistant,
        panne: Panne,
        jeton: &Jeton,
    ) -> Panne {
        let dossier = chemin.parent().unwrap_or_else(CheminDistant::racine);
        let dit = match panne {
            Panne::Introuvable => (self.suivre(dossier.octets(), jeton))
                .map(|etat| (etat.genre != Genre::Dossier).then_some(Panne::PasUnDossier)),
            Panne::Autre => match self.demander_l_etat(&Demande::Etat(chemin.octets()), jeton) {
                Ok(_) => Ok(Some(Panne::NomPris)),
                Err(Panne::Introuvable) => Ok(Some(self.peut_etre_plein(chemin, 1, jeton))),
                Err(panne) => Err(panne),
            },
            _ => Ok(None),
        };
        match dit {
            Ok(mieux) => mieux.unwrap_or(panne),
            Err(fin) if fin.ferme_la_session() => fin,
            Err(_) => panne,
        }
    }

    /// Efface d'abord ce qu'une session a laissé dans ce dossier : seulement ce que dit le carnet, et si c'est bien un fichier.
    pub(super) fn ranger(
        &mut self,
        provisoire: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        let Some(dossier) = provisoire.parent() else {
            return Ok(());
        };
        for laisse in self.suivi.laisses(&dossier) {
            let oublier = match self.demander_l_etat(&Demande::Etat(laisse.octets()), jeton) {
                Ok(etat) if etat.genre == Genre::Fichier => {
                    let demande = Demande::Effacer(laisse.octets());
                    self.conduite.changer(&demande, jeton, fait)
                }
                Ok(_) | Err(Panne::Introuvable) => Ok(()),
                Err(panne) => Err(panne),
            };
            match oublier {
                Ok(()) => self.suivi.rayer(&laisse),
                Err(panne) if panne.ferme_la_session() || panne == Panne::Arretee => {
                    return Err(panne);
                }
                // Refusé cette fois-ci : à la prochaine.
                Err(_) => {}
            }
            self.conduite.tient = false;
        }
        Ok(())
    }
}
