//! Envoyer plusieurs petits fichiers à la fois : les mêmes demandes que pour un seul (`ecriture`, `livraison`), étape par étape, chaque
//! étape en rafale pour tous. Aucune ne part avant que toutes les réponses de la précédente soient là.

use std::sync::Arc;
use std::time::Duration;

use recif_core::apercu::Jeton;
use recif_core::distant::sftp::{
    Attributs, Demande, Reponse, acces, avec_des_textes, extension, panne, panne_d_un_changement,
    statut,
};
use recif_core::distant::{CheminDistant, Etat, Genre, Panne};

use super::conduite::{Elan, Rendu};
use super::ecriture::{DROITS_PENDANT, PATIENCE_DU_DISQUE};
use super::gestes::se_ressemblent;
use super::{SessionSftp, a_demander};
use crate::ensemble::{Envoyes, Petit, Sort};
use crate::provisoire::{DROITS, un_provisoire};

/// Où en est l'un d'eux.
#[derive(Default)]
struct Un {
    /// Son provisoire est né, et n'est ni à sa place, ni effacé.
    la_bas: bool,
    /// Tant qu'il est ouvert.
    poignee: Option<Vec<u8>>,
    ecrit: Etat,
    /// Une fois décidé, plus rien ne se demande pour lui.
    sort: Option<Sort>,
}

impl Un {
    fn refuser(&mut self, panne: Panne) {
        self.sort.get_or_insert(Sort::Refuse(panne));
    }

    fn poignee(&self) -> &[u8] {
        self.poignee.as_deref().unwrap_or_default()
    }
}

/// Ceux qui avancent encore.
fn vivants(uns: &[Un]) -> Vec<usize> {
    let rangs = uns.iter().enumerate();
    let rangs = rangs.filter(|(_, un)| un.sort.is_none());
    rangs.map(|(rang, _)| rang).collect()
}

fn change(reponse: &Reponse) -> Result<(), Panne> {
    match reponse {
        Reponse::Statut(statut::FAIT) => Ok(()),
        Reponse::Statut(statut) => Err(panne_d_un_changement(*statut)),
        _ => Err(Panne::ReponseIllisible),
    }
}

/// Ce qui porte ce nom ; `None` : rien.
fn ce_qui_est_la(reponse: &Reponse) -> Result<Option<Etat>, Panne> {
    match reponse {
        Reponse::Etat(attributs) => Ok(Some(attributs.etat())),
        Reponse::Statut(statut::ABSENT) => Ok(None),
        Reponse::Statut(statut::MAUVAIS) => Err(Panne::NomRefuse),
        Reponse::Statut(statut) => Err(panne(*statut)),
        _ => Err(Panne::ReponseIllisible),
    }
}

impl SessionSftp {
    pub(super) fn envoyer_tous(&mut self, petits: &[Petit], jeton: &Jeton) -> Envoyes {
        let mut uns: Vec<Un> = petits.iter().map(|_| Un::default()).collect();
        let mut fait = self.mener(petits, &mut uns, jeton);
        // Coupé : ils restent là-bas, et leurs notes avec eux.
        if !matches!(fait, Err(panne) if panne.ferme_la_session()) {
            fait = self.nettoyer(petits, &mut uns).and(fait);
        }
        let sorts = uns.iter().map(|un| un.sort.unwrap_or(Sort::PasParti));
        (sorts.collect(), fait)
    }

    fn mener(&mut self, petits: &[Petit], uns: &mut [Un], jeton: &Jeton) -> Result<(), Panne> {
        let Some(premier) = petits.first() else {
            return Ok(());
        };
        let dossier = premier.arrivee.parent();
        for (petit, un) in petits.iter().zip(&mut *uns) {
            let ensemble =
                petit.provisoire.parent() == dossier && petit.arrivee.parent() == dossier;
            let juge = un_provisoire(&petit.provisoire)
                .and_then(|()| ensemble.then_some(()).ok_or(Panne::Interne))
                .and_then(|()| a_demander(&petit.provisoire).map(drop))
                .and_then(|()| a_demander(&petit.arrivee).map(drop));
            if let Err(panne) = juge {
                un.refuser(panne);
            }
        }
        if vivants(uns).is_empty() {
            return Ok(());
        }
        let dossier = dossier.unwrap_or_else(CheminDistant::racine);
        let la = match self.suivre(dossier.octets(), jeton) {
            Ok(la) if la.genre == Genre::Dossier => Ok(()),
            Ok(_) => Err(Panne::PasUnDossier),
            Err(panne) if panne.ferme_la_session() || panne == Panne::Arretee => {
                return Err(panne);
            }
            Err(panne) => Err(panne),
        };
        if let Err(panne) = la {
            uns.iter_mut().for_each(|un| un.refuser(panne));
            return Ok(());
        }
        self.ranger(&premier.provisoire, jeton)?;
        // Un nom pris se voit avant d'envoyer pour rien, et de nouveau juste avant de le donner.
        self.ecarter_les_pris(petits, uns, jeton)?;
        self.ouvrir_tous(petits, uns, jeton)?;
        self.verser_tous(petits, uns, jeton)?;
        self.achever_tous(petits, uns, jeton)?;
        self.relire_tous(petits, uns, jeton)?;
        self.refermer_tous(petits, uns, jeton)?;
        self.ecarter_les_pris(petits, uns, jeton)?;
        self.nommer_tous(petits, uns, jeton)
    }

    /// Une étape : ce que chaque fichier vivant demande, et ce qu'il en advient. Un refus n'arrête que le sien.
    fn etape<'d, R>(
        &mut self,
        uns: &mut [Un],
        demandes: Vec<(usize, Demande<'d>)>,
        jeton: &Jeton,
        lire: impl Fn(&Reponse) -> Result<R, Panne>,
        mut apres: impl FnMut(&mut Un, usize, Result<R, Panne>),
    ) -> Result<(), Panne> {
        let (rangs, demandes): (Vec<_>, Vec<_>) = demandes.into_iter().unzip();
        let (rendus, fin) = self.conduite.rafale(demandes, Elan::Libre, jeton, lire);
        for (rang, rendu) in rangs.into_iter().zip(rendus) {
            if let Rendu::Dit(dit) = rendu {
                apres(&mut uns[rang], rang, dit);
            }
        }
        fin
    }

    fn ecarter_les_pris(
        &mut self,
        petits: &[Petit],
        uns: &mut [Un],
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        let demandes = vivants(uns).into_iter();
        let demandes = demandes.map(|rang| (rang, Demande::Etat(petits[rang].arrivee.octets())));
        let demandes = demandes.collect();
        self.etape(uns, demandes, jeton, ce_qui_est_la, |un, _, la| match la {
            Ok(None) => {}
            Ok(Some(_)) => un.refuser(Panne::NomPris),
            Err(panne) => un.refuser(panne),
        })
    }

    fn ouvrir_tous(
        &mut self,
        petits: &[Petit],
        uns: &mut [Un],
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        let rangs = vivants(uns);
        // Notés avant d'exister.
        (self.suivi).noter_tous(rangs.iter().map(|&rang| &petits[rang].provisoire));
        let demandes = rangs.iter().map(|&rang| Demande::Ouvrir {
            chemin: petits[rang].provisoire.octets(),
            acces: acces::ECRIRE | acces::CREER | acces::NEUF,
            attributs: Attributs {
                mode: Some(DROITS_PENDANT),
                ..Attributs::default()
            },
        });
        let poignee = |reponse: &Reponse| match reponse {
            Reponse::Poignee(poignee) => Ok(poignee.to_vec()),
            autre => change(autre).and(Err(Panne::ReponseIllisible)),
        };
        let (rendus, fin) = (self.conduite).rafale(demandes.collect(), Elan::Tenu, jeton, poignee);
        let mut jamais_nes = Vec::new();
        for (&rang, rendu) in rangs.iter().zip(rendus) {
            match rendu {
                Rendu::Dit(Ok(poignee)) => {
                    uns[rang].la_bas = true;
                    uns[rang].poignee = Some(poignee);
                }
                Rendu::Dit(Err(panne)) => {
                    uns[rang].refuser(panne);
                    jamais_nes.push(&petits[rang].provisoire);
                }
                Rendu::PasPartie => jamais_nes.push(&petits[rang].provisoire),
                // Peut-être né quand même : la note reste.
                Rendu::SansReponse => {}
            }
        }
        self.suivi.rayer_tous(jamais_nes);
        // Rien d'autre que ces provisoires n'a changé : un arrêt se prend aussitôt.
        self.conduite.tient = false;
        fin
    }

    fn verser_tous(
        &mut self,
        petits: &[Petit],
        uns: &mut [Un],
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        let morceau = self.ecriture as usize;
        let poignees: Vec<_> = uns.iter().map(|un| un.poignee().to_vec()).collect();
        let demandes = vivants(uns).into_iter().flat_map(|rang| {
            let poignee = &poignees[rang][..];
            let morceaux = petits[rang].octets.chunks(morceau).enumerate();
            morceaux.map(move |(i, octets)| {
                let position = (i * morceau) as u64;
                let demande = Demande::Ecrire {
                    poignee,
                    position,
                    octets,
                };
                (rang, demande)
            })
        });
        let demandes = demandes.collect();
        self.etape(uns, demandes, jeton, change, refuser_ce_qui_l_est)
    }

    /// Les fait écrire sur le disque, puis leur donne leur date.
    fn achever_tous(
        &mut self,
        petits: &[Petit],
        uns: &mut [Un],
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        let poignees: Vec<_> = uns.iter().map(|un| un.poignee().to_vec()).collect();
        if self.sait_vider {
            let textes: Vec<_> = poignees.iter().map(|p| avec_des_textes(&[p])).collect();
            let demandes = vivants(uns).into_iter().map(|rang| {
                let demande = Demande::Etendue {
                    nom: extension::VIDER,
                    reste: &textes[rang],
                };
                (rang, demande)
            });
            let vide = |reponse: &Reponse| match reponse {
                // Comme pour un seul : un disque qui ne sait pas se vider n'a rien perdu.
                Reponse::Statut(statut::MAUVAIS | statut::INCONNU) => Ok(()),
                autre => change(autre),
            };
            let demandes = demandes.collect();
            self.patiemment(|s| s.etape(uns, demandes, jeton, vide, refuser_ce_qui_l_est))?;
        }
        let demandes = vivants(uns).into_iter().filter_map(|rang| {
            let date = u32::try_from(petits[rang].voulu.modifie?).ok()?;
            let attributs = Attributs {
                dates: Some((date, date)),
                ..Attributs::default()
            };
            let poignee = &poignees[rang][..];
            Some((rang, Demande::ReglerOuvert { poignee, attributs }))
        });
        let demandes = demandes.collect();
        // L'hôte peut la refuser : l'état relu dit ce qu'il en est.
        self.etape(uns, demandes, jeton, change, |_, _, _| {})
    }

    /// Fait `f` avec la patience que demande un disque.
    fn patiemment(&mut self, f: impl FnOnce(&mut Self) -> Result<(), Panne>) -> Result<(), Panne> {
        let avant: Duration = self.conduite.patience;
        self.conduite.patience = avant.max(PATIENCE_DU_DISQUE);
        let fait = f(self);
        self.conduite.patience = avant;
        fait
    }

    fn relire_tous(
        &mut self,
        petits: &[Petit],
        uns: &mut [Un],
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        let demandes = vivants(uns).into_iter();
        let demandes = demandes.map(|rang| (rang, Demande::Etat(petits[rang].provisoire.octets())));
        let demandes = demandes.collect();
        self.etape(uns, demandes, jeton, ce_qui_est_la, |un, rang, la| {
            let taille = petits[rang].octets.len() as u64;
            match la {
                Ok(Some(la)) if la.genre == Genre::Fichier && la.taille == taille => un.ecrit = la,
                // Un serveur qui ne dit pas le mode : rien ne se prouverait ensuite.
                Ok(Some(la)) if la.genre == Genre::Illisible => {
                    un.refuser(Panne::NonPrisEnCharge);
                }
                Ok(_) => un.refuser(Panne::AChange),
                Err(panne) => un.refuser(panne),
            }
        })
    }

    /// Leur donne leurs droits, puis les referme. Un disque peut ne dire qu'ici qu'il n'a pas tout pris.
    fn refermer_tous(
        &mut self,
        petits: &[Petit],
        uns: &mut [Un],
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        let poignees: Vec<_> = uns.iter().map(|un| un.poignee().to_vec()).collect();
        let rangs = vivants(uns);
        let demandes = rangs.iter().map(|&rang| {
            let droits = petits[rang].voulu.droits.unwrap_or(DROITS) & 0o7777;
            let attributs = Attributs {
                mode: Some(droits),
                ..Attributs::default()
            };
            let poignee = &poignees[rang][..];
            (rang, Demande::ReglerOuvert { poignee, attributs })
        });
        let demandes = demandes.collect();
        self.etape(uns, demandes, jeton, change, |_, _, _| {})?;
        let demandes = rangs
            .iter()
            .map(|&rang| (rang, Demande::Fermer(&poignees[rang])));
        let demandes = demandes.collect();
        self.etape(uns, demandes, jeton, change, |un, _, ferme| {
            un.poignee = None;
            if let Err(panne) = ferme {
                un.refuser(panne);
            }
        })
    }

    /// Donne à chacun son nom, puis relit ce qui en est : voir [`SessionSftp::deplacer`].
    fn nommer_tous(
        &mut self,
        petits: &[Petit],
        uns: &mut [Un],
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        let rangs = vivants(uns);
        let demandes = rangs.iter().map(|&rang| Demande::Renommer {
            de: petits[rang].provisoire.octets(),
            vers: petits[rang].arrivee.octets(),
        });
        let (rendus, fin) = (self.conduite).rafale(demandes.collect(), Elan::Tenu, jeton, change);
        let partis = rangs.iter().zip(rendus);
        let partis = partis.filter_map(|(&rang, rendu)| match rendu {
            Rendu::PasPartie => None,
            Rendu::SansReponse => Some((rang, None)),
            Rendu::Dit(dit) => Some((rang, Some(dit))),
        });
        let partis: Vec<(usize, Option<Result<(), Panne>>)> = partis.collect();
        // Jusqu'à la relecture, rien ne dit s'ils y sont.
        for &(rang, _) in &partis {
            uns[rang].la_bas = false;
            uns[rang].sort = Some(Sort::Incertain(uns[rang].ecrit));
        }
        if matches!(fin, Err(panne) if panne.ferme_la_session()) {
            return fin;
        }
        let provisoires = partis.iter().map(|(rang, _)| &petits[*rang].provisoire);
        let arrivees = partis.iter().map(|(rang, _)| &petits[*rang].arrivee);
        let demandes = provisoires.chain(arrivees);
        let demandes = demandes.map(|chemin| Demande::Etat(chemin.octets()));
        let (relus, fin_de_relecture) =
            (self.conduite).rafale(demandes.collect(), Elan::MalgreLArret, jeton, ce_qui_est_la);
        fin_de_relecture?;
        let (restes, arrives) = relus.split_at(partis.len());
        let mut incertain = false;
        for (((rang, dit), reste), la) in partis.into_iter().zip(restes).zip(arrives) {
            let un = &mut uns[rang];
            let (Some(dit), Rendu::Dit(Ok(reste)), Rendu::Dit(la)) = (dit, reste, la) else {
                incertain = true;
                continue;
            };
            un.sort = Some(match (dit, reste, la) {
                // L'ancien nom est libre : c'est fait, quoi que porte maintenant le nouveau.
                (Ok(()), None, la) => Sort::La {
                    ecrit: un.ecrit,
                    droits: la.ok().flatten().and_then(|la| la.droits),
                },
                (Ok(()), Some(_), Ok(None)) => Sort::Refuse(Panne::Autre),
                (Err(panne), _, Ok(None)) => Sort::Refuse(panne),
                (Err(_), Some(_), Ok(Some(la))) if !se_ressemblent(la, &un.ecrit) => {
                    Sort::Refuse(Panne::NomPris)
                }
                _ => Sort::Incertain(un.ecrit),
            });
            un.la_bas = matches!(un.sort, Some(Sort::Refuse(_)));
            incertain |= matches!(un.sort, Some(Sort::Incertain(_)));
        }
        let places = petits.iter().zip(&*uns);
        let places = places.filter(|(_, un)| matches!(un.sort, Some(Sort::La { .. })));
        (self.suivi).rayer_tous(places.map(|(petit, _)| &petit.provisoire));
        match incertain {
            true => Err(Panne::Incertaine),
            false => fin,
        }
    }

    /// Referme et efface les provisoires qui ne prendront pas de nom. Un arrêt n'y change rien : ce qui était en vol finit de passer, puis
    /// eux. Ce qui n'est pas confirmé effacé reste au carnet.
    fn nettoyer(&mut self, petits: &[Petit], uns: &mut [Un]) -> Result<(), Panne> {
        let jeton = &Jeton::new(Arc::default(), 0);
        self.conduite.oublier();
        let poignees: Vec<_> = uns.iter_mut().filter_map(|un| un.poignee.take()).collect();
        // Une rafale, et non `fermer` : elles sont plus nombreuses que la place qui lui est gardée.
        let demandes = poignees.iter().map(|poignee| Demande::Fermer(poignee));
        let (_, fin) = (self.conduite).rafale(demandes.collect(), Elan::Libre, jeton, change);
        fin?;
        let restes = petits.iter().zip(&*uns);
        let restes = restes.filter(|(_, un)| un.la_bas);
        let restes: Vec<_> = restes.map(|(petit, _)| &petit.provisoire).collect();
        let demandes = restes
            .iter()
            .map(|chemin| Demande::Effacer(chemin.octets()));
        let (rendus, fin) = (self.conduite).rafale(demandes.collect(), Elan::Libre, jeton, change);
        let otes = restes.into_iter().zip(rendus);
        let otes =
            otes.filter(|(_, rendu)| matches!(rendu, Rendu::Dit(Ok(()) | Err(Panne::Introuvable))));
        self.suivi.rayer_tous(otes.map(|(chemin, _)| chemin));
        fin
    }
}

fn refuser_ce_qui_l_est(un: &mut Un, _: usize, dit: Result<(), Panne>) {
    if let Err(panne) = dit {
        un.refuser(panne);
    }
}
