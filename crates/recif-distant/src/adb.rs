//! Le client du téléphone : une session de [`Lointain`] à travers le serveur adb de ce PC (R2208, R2209).
//!
//! Une seule prise `sync:` sert à tout, l'une après l'autre ; ce qui la laisse au milieu d'une
//! réponse (un arrêt, un refus de lire) la fait lâcher, et la demande suivante en ouvre une autre.
//!
//! Tout ce qui change le téléphone (`ecriture`, `gestes`) passe par un provisoire ou par une commande, sur une prise à elle. Une
//! règle, comme en SFTP : une panne qui ne ferme pas la session est un refus, et rien de ce qui porte un nom final n'a changé ;
//! celle qui la ferme ne dit pas si c'est fait. « Fait » et « refusé » se disent après relecture, quoi que dise la commande ; le
//! reste est [`Panne::Incertaine`].

mod commandes;
mod ecriture;
mod effacement;
mod ensemble;
pub(crate) mod garde;
mod gestes;
pub mod jumelage;
mod liste;
mod poste;
mod prise;
mod remplacement;

use std::io::Read;
use std::ops::ControlFlow;
use std::sync::Arc;
use std::time::Instant;

use recif_core::apercu::Jeton;
use recif_core::distant::adb::{self, Geste, marque};
use recif_core::distant::commande::Commande;
use recif_core::distant::{CheminDistant, EntreeDistante, Etat, Genre, Panne, Place, Serie, Voulu};

use crate::Lointain;
use crate::carnet::Suivi;
use crate::effacement::{Efface, Effaces, Juger};
use crate::ensemble::{Envoyes, Petit, Sort};
use crate::provisoire::un_provisoire;
use liste::{ELEMENTS_MAX, RETENUS_MAX};
pub(crate) use poste::Poste;
#[cfg(any(test, feature = "garde-essais"))]
pub(crate) use poste::cable;
pub(crate) use poste::{Local, PORT, est_regle_ailleurs, telephones};
use poste::{appeler, chez};
#[cfg(any(test, feature = "garde-essais"))]
pub(crate) use prise::Cable;
use prise::Prise;

pub(crate) struct SessionAdb {
    poste: Arc<dyn Poste>,
    serie: Serie,
    /// Celle de `sync:`, entre deux réponses.
    prise: Option<Prise>,
    elements_max: usize,
    /// En octets.
    retenus_max: usize,
    /// Il dit comment finit une commande : sans cela, rien ne se change.
    sait_finir: bool,
    /// Le vrai dossier de `/sdcard`, une fois demandé ; `None` dedans s'il n'y en a pas.
    stockage: Option<Option<CheminDistant>>,
    /// Une relecture après un arrêt : plus rien ne s'attend après cet instant.
    fin: Option<Instant>,
    /// Une panne a fermé la session.
    morte: bool,
    suivi: Suivi,
}

impl SessionAdb {
    /// Note désormais ses provisoires au carnet.
    pub fn noter_dans(&mut self, suivi: Suivi) {
        self.suivi = suivi;
    }

    /// Une session chez ce téléphone ; le serveur adb se démarre s'il ne tourne pas, car on n'ouvre que sur un geste (R2223).
    pub fn ouvrir(poste: Arc<dyn Poste>, serie: &Serie, jeton: &Jeton) -> Result<Self, Panne> {
        poste::eveiller(&*poste, true, Some(serie), jeton)?;
        let fonctions = poste::fonctions(&*poste, serie, jeton)?;
        if !adb::dit_les_grandes_tailles(&fonctions) {
            return Err(Panne::TelephoneTropAncien);
        }
        let mut session = Self {
            poste,
            serie: serie.clone(),
            prise: None,
            elements_max: ELEMENTS_MAX,
            retenus_max: RETENUS_MAX,
            sait_finir: adb::dit_la_fin_d_une_commande(&fonctions),
            stockage: None,
            fin: None,
            morte: false,
            suivi: Suivi::default(),
        };
        session.prise = Some(session.prendre_la_prise(jeton)?);
        Ok(session)
    }

    /// La prise, à rendre une fois la réponse lue jusqu'au bout : perdue en route, elle ne ressert pas.
    fn prendre_la_prise(&mut self, jeton: &Jeton) -> Result<Prise, Panne> {
        if let Some(prise) = self.prise.take() {
            return Ok(prise);
        }
        let mut prise = chez(&*self.poste, &self.serie, self.fin, jeton)?;
        appeler(&mut prise, "sync:", jeton)?.map_err(|_| Panne::ConnexionEchouee)?;
        Ok(prise)
    }

    /// Un geste entier : une panne qui ferme la session l'achève.
    fn faire<R>(
        &mut self,
        jeton: &Jeton,
        f: impl FnOnce(&mut Self) -> Result<R, Panne>,
    ) -> Result<R, Panne> {
        if self.morte {
            return Err(Panne::Coupee);
        }
        if jeton.perime() {
            return Err(Panne::Arretee);
        }
        let rendu = f(self);
        if let Err(panne) = &rendu {
            self.morte = panne.ferme_la_session();
        }
        rendu
    }

    /// De même, pour ce qui change le téléphone.
    fn changer<R>(
        &mut self,
        jeton: &Jeton,
        f: impl FnOnce(&mut Self) -> Result<R, Panne>,
    ) -> Result<R, Panne> {
        self.faire(jeton, |s| match s.sait_finir {
            true => f(s),
            false => Err(Panne::NonPrisEnCharge),
        })
    }

    fn demander_l_etat(
        &mut self,
        geste: Geste,
        chemin: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<Etat, Panne> {
        Ok(self.demander(geste, chemin, jeton)?.etat)
    }

    fn demander(
        &mut self,
        geste: Geste,
        chemin: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<Vu, Panne> {
        let demande = adb::demande(geste, chemin)?;
        let mut prise = self.prendre_la_prise(jeton)?;
        prise.envoyer(demande)?;
        let vu = lire_un_etat(&mut prise, geste, jeton)?;
        self.prise = Some(prise);
        vu
    }

    /// L'état au bout des liens ; un lien cassé n'est pas un élément absent.
    fn suivre(&mut self, chemin: &CheminDistant, jeton: &Jeton) -> Result<Vu, Panne> {
        let suivi = self.demander(Geste::EtatSuivi, chemin, jeton);
        if !matches!(suivi, Err(Panne::Introuvable)) {
            return suivi;
        }
        match self.demander_l_etat(Geste::Etat, chemin, jeton)?.genre {
            Genre::Lien => Err(Panne::LienSansFin),
            _ => suivi,
        }
    }

    /// Remet le contenu d'un fichier, et rend combien d'octets. Une lecture ne s'arrête qu'en lâchant la prise.
    fn lire_le_contenu(
        &mut self,
        chemin: &CheminDistant,
        borne: u64,
        jeton: &Jeton,
        bloc: &mut dyn FnMut(&[u8]) -> ControlFlow<()>,
    ) -> Result<u64, Panne> {
        let demande = adb::demande(Geste::Lire, chemin)?;
        let mut prise = self.prendre_la_prise(jeton)?;
        prise.envoyer(demande)?;
        let mut remis = 0;
        loop {
            let marque = prise.fixe(jeton)?;
            let mut reste = prise.nombre(jeton)?;
            match marque {
                marque::DONNEES if (1..=adb::BLOC_MAX).contains(&reste) => {}
                marque::FIN => {
                    self.prise = Some(prise);
                    return Ok(remis);
                }
                marque::NON => {
                    let phrase = lire_une_phrase(&mut prise, reste, jeton)?;
                    return Err(adb::refus_d_un_geste(&phrase));
                }
                _ => return Err(Panne::ReponseIllisible),
            }
            while reste > 0 {
                let permis = usize::try_from(borne - remis).unwrap_or(usize::MAX);
                if permis == 0 {
                    return Ok(remis);
                }
                let octets = prise.prendre(reste.min(permis), jeton)?;
                reste -= octets.len();
                remis += octets.len() as u64;
                if bloc(octets).is_break() {
                    return Err(Panne::Arretee);
                }
            }
        }
    }
}

/// Un élément, et le volume qui le porte.
struct Vu {
    etat: Etat,
    volume: u64,
}

/// Le texte d'un refus, dont la longueur se juge d'abord.
fn lire_une_phrase(prise: &mut Prise, longueur: usize, jeton: &Jeton) -> Result<Vec<u8>, Panne> {
    match longueur <= adb::BLOC_MAX {
        true => prise.octets(longueur, jeton),
        false => Err(Panne::ReponseIllisible),
    }
}

/// La réponse à [`Geste::Etat`] ou [`Geste::EtatSuivi`] : une erreur du protocole, ou bien ce qu'il dit de l'élément.
fn lire_un_etat(
    prise: &mut Prise,
    geste: Geste,
    jeton: &Jeton,
) -> Result<Result<Vu, Panne>, Panne> {
    match prise.fixe(jeton)? == geste.marque() {
        true => {
            let octets = prise.fixe(jeton)?;
            Ok(adb::etat(&octets).map(|etat| Vu {
                etat,
                volume: adb::volume(&octets),
            }))
        }
        false => Err(Panne::ReponseIllisible),
    }
}

impl Lointain for SessionAdb {
    fn depart(&mut self, jeton: &Jeton) -> Result<CheminDistant, Panne> {
        self.faire(jeton, |_| {
            CheminDistant::new(adb::DEPART).ok_or(Panne::Interne)
        })
    }

    fn lister(
        &mut self,
        dossier: &CheminDistant,
        jeton: &Jeton,
        lot: &mut dyn FnMut(Vec<EntreeDistante>) -> ControlFlow<()>,
    ) -> Result<(), Panne> {
        let mut remettre = |entrees| match lot(entrees) {
            ControlFlow::Continue(()) => Ok(()),
            ControlFlow::Break(()) => Err(Panne::Arretee),
        };
        self.faire(jeton, |s| {
            match s.lire_un_dossier(dossier, jeton, &mut remettre)? {
                true => Ok(()),
                false => s.pourquoi_rien(dossier, jeton),
            }
        })
    }

    fn etat(&mut self, chemin: &CheminDistant, jeton: &Jeton) -> Result<Etat, Panne> {
        self.faire(jeton, |s| s.demander_l_etat(Geste::Etat, chemin, jeton))
    }

    fn etat_suivi(&mut self, chemin: &CheminDistant, jeton: &Jeton) -> Result<Etat, Panne> {
        self.faire(jeton, |s| Ok(s.suivre(chemin, jeton)?.etat))
    }

    fn chemin_reel(
        &mut self,
        chemin: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<CheminDistant, Panne> {
        self.faire(jeton, |s| s.demander_le_vrai(chemin, jeton))
    }

    fn cible(&mut self, chemin: &CheminDistant, jeton: &Jeton) -> Result<Vec<u8>, Panne> {
        self.faire(jeton, |s| {
            match s.demander_l_etat(Geste::Etat, chemin, jeton)?.genre {
                Genre::Lien => s.demander_un_texte(&Commande::Cible(chemin), jeton),
                _ => Err(Panne::Autre),
            }
        })
    }

    fn lire(
        &mut self,
        chemin: &CheminDistant,
        au_plus: Option<u64>,
        jeton: &Jeton,
        bloc: &mut dyn FnMut(&[u8]) -> ControlFlow<()>,
    ) -> Result<u64, Panne> {
        self.faire(jeton, |s| {
            // Avant d'ouvrir : ouvrir un tube retiendrait le téléphone jusqu'à ce que quelqu'un y écrive.
            if s.suivre(chemin, jeton)?.etat.genre != Genre::Fichier {
                return Err(Panne::PasUnFichier);
            }
            let borne = au_plus.unwrap_or(u64::MAX);
            if borne == 0 {
                return Ok(0);
            }
            s.lire_le_contenu(chemin, borne, jeton, bloc)
        })
    }

    fn ecrire_provisoire(
        &mut self,
        provisoire: &CheminDistant,
        source: &mut dyn Read,
        taille: u64,
        voulu: &Voulu,
        jeton: &Jeton,
        avance: &mut dyn FnMut(u64),
    ) -> Result<Etat, Panne> {
        un_provisoire(provisoire)?;
        self.changer(jeton, |s| {
            s.ecrire(provisoire, source, taille, voulu, jeton, avance)
        })
    }

    fn mettre_en_place(
        &mut self,
        provisoire: &CheminDistant,
        arrivee: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        un_provisoire(provisoire)?;
        self.changer(jeton, |s| {
            s.deplacer(provisoire, arrivee, jeton)?;
            s.suivi.rayer(provisoire);
            Ok(())
        })
    }

    fn envoyer_ensemble(&mut self, petits: &[Petit], jeton: &Jeton) -> Envoyes {
        let mut sorts = vec![Sort::PasParti; petits.len()];
        let fait = self.changer(jeton, |s| {
            let (rendus, fait) = s.envoyer_tous(petits, jeton);
            sorts = rendus;
            fait
        });
        match fait {
            // Il ne sait pas dire comment finit une commande : c'est un refus de ceux qui n'ont pas eu leur tour.
            Err(panne) if !panne.ferme_la_session() && panne != Panne::Arretee => {
                for sort in sorts.iter_mut().filter(|sort| **sort == Sort::PasParti) {
                    *sort = Sort::Refuse(panne);
                }
                (sorts, Ok(()))
            }
            fait => (sorts, fait),
        }
    }

    fn remplacer(
        &mut self,
        provisoire: &CheminDistant,
        arrivee: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        un_provisoire(provisoire)?;
        self.changer(jeton, |s| {
            s.prendre_la_place(provisoire, arrivee, jeton)?;
            s.suivi.rayer(provisoire);
            Ok(())
        })
    }

    fn renommer(
        &mut self,
        de: &CheminDistant,
        vers: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        self.changer(jeton, |s| s.deplacer(de, vers, jeton))
    }

    fn creer_dossier(&mut self, chemin: &CheminDistant, jeton: &Jeton) -> Result<(), Panne> {
        self.changer(jeton, |s| s.creer(chemin, jeton))
    }

    fn supprimer_fichier(&mut self, chemin: &CheminDistant, jeton: &Jeton) -> Result<(), Panne> {
        self.changer(jeton, |s| {
            s.effacer(chemin, jeton)?;
            s.suivi.rayer(chemin);
            Ok(())
        })
    }

    fn suppressions_a_la_fois(&self) -> usize {
        effacement::A_LA_FOIS
    }

    fn supprimer_fichiers(
        &mut self,
        chemins: &[&CheminDistant],
        juger: Option<&mut Juger>,
        jeton: &Jeton,
    ) -> Effaces {
        let mut sorts = vec![Efface::PasTente; chemins.len()];
        let fait = self.changer(jeton, |s| {
            let (rendus, fait) = s.effacer_ensemble(chemins, juger, jeton);
            sorts = rendus;
            fait
        });
        match fait {
            // Rien n'est parti, pour cette raison.
            Err(panne) if !panne.ferme_la_session() && panne != Panne::Arretee => {
                for sort in sorts.iter_mut().filter(|sort| **sort == Efface::PasTente) {
                    *sort = Efface::Refuse(panne);
                }
                (sorts, Ok(()))
            }
            fait => (sorts, fait),
        }
    }

    fn supprimer_dossier_vide(
        &mut self,
        chemin: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        self.changer(jeton, |s| s.effacer_un_dossier(chemin, jeton))
    }

    /// `sync:` ne la dit pas.
    fn place(&mut self, _: &CheminDistant, jeton: &Jeton) -> Result<Option<Place>, Panne> {
        self.faire(jeton, |_| Ok(None))
    }

    fn volume(&mut self, dossier: &CheminDistant, jeton: &Jeton) -> Result<Option<u64>, Panne> {
        self.faire(jeton, |s| Ok(Some(s.suivre(dossier, jeton)?.volume)))
    }

    fn est_protege(&mut self, dossier: &CheminDistant, jeton: &Jeton) -> Result<bool, Panne> {
        self.faire(jeton, |s| {
            match s.proteger(dossier, Genre::Dossier, jeton) {
                Err(Panne::PremierNiveau) => Ok(true),
                fait => fait.map(|()| false),
            }
        })
    }
}

#[cfg(test)]
mod tests;
