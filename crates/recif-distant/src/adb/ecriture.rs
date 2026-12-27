//! Envoyer un fichier au téléphone : sous un nom provisoire, puis relu.

use std::io::Read;
use std::time::{SystemTime, UNIX_EPOCH};

use recif_core::apercu::Jeton;
use recif_core::distant::adb::{self, BLOC_MAX, marque};
use recif_core::distant::commande::Commande;
use recif_core::distant::{CheminDistant, Etat, Genre, Panne, Voulu};

use super::poste::ECRITURE;
use super::prise::A_ECRIRE;
use super::{SessionAdb, garde, lire_une_phrase};
use crate::ensemble::FICHIERS_MAX;
use crate::provisoire::{DROITS, remplir};

/// Ce qui est confié à la prise, et n'est peut-être pas encore parti.
const EN_ROUTE: u64 = ((A_ECRIRE + 1) * BLOC_MAX) as u64;

/// `SEND` pose toujours une date : celle voulue, ou maintenant.
pub(super) fn date(voulu: &Voulu) -> u32 {
    let voulue = voulu.modifie.and_then(|date| u32::try_from(date).ok());
    voulue.unwrap_or_else(|| {
        let depuis = SystemTime::now().duration_since(UNIX_EPOCH);
        depuis.map_or(0, |duree| {
            u32::try_from(duree.as_secs()).unwrap_or(u32::MAX)
        })
    })
}

impl SessionAdb {
    pub(super) fn ecrire(
        &mut self,
        provisoire: &CheminDistant,
        source: &mut dyn Read,
        taille: u64,
        voulu: &Voulu,
        jeton: &Jeton,
        avance: &mut dyn FnMut(u64),
    ) -> Result<Etat, Panne> {
        let demande = adb::envoi(provisoire, voulu.droits.unwrap_or(DROITS))?;
        // `SEND` créerait un dossier absent, et suivrait un lien.
        let dossier = provisoire.parent().unwrap_or_else(CheminDistant::racine);
        if self.suivre(&dossier, jeton)?.etat.genre != Genre::Dossier {
            return Err(Panne::PasUnDossier);
        }
        // Il n'y prendrait pas sa place : autant ne rien envoyer.
        let nom = provisoire.nom().ok_or(Panne::Interne)?;
        if garde::est_garde(&self.lire_le_vrai(&dossier, jeton)?.joindre(&nom)) {
            return Err(Panne::NonPrisEnCharge);
        }
        self.ranger(&dossier, jeton)?;
        // Il effacerait aussi ce qui porte déjà ce nom (R2210).
        if self.voir(provisoire, jeton)?.is_some() {
            return Err(Panne::NomPris);
        }
        self.suivi.noter(provisoire);
        let envoye = (self.verser(demande, source, taille, date(voulu), jeton, avance))
            .and_then(|()| self.relire_l_envoi(provisoire, taille, jeton));
        match envoye {
            // Coupé, il reste peut-être là-bas, et la note avec lui.
            Err(panne) if !panne.ferme_la_session() => {
                let ote = self.abandonner(provisoire, jeton);
                // Tout était peut-être déjà parti : le téléphone peut finir l'envoi après notre `rm`. La note reste alors.
                if ote && panne != Panne::Arretee {
                    self.suivi.rayer(provisoire);
                }
                Err(panne)
            }
            envoye => envoye,
        }
    }

    /// Envoie toute la source d'un trait. Un envoi ne s'arrête qu'en lâchant la prise : le téléphone efface alors ce qu'il avait.
    fn verser(
        &mut self,
        demande: Vec<u8>,
        source: &mut dyn Read,
        taille: u64,
        date: u32,
        jeton: &Jeton,
        avance: &mut dyn FnMut(u64),
    ) -> Result<(), Panne> {
        let mut prise = self.prendre_la_prise(jeton)?;
        let avant = prise.patience();
        prise.patienter(avant.max(ECRITURE));
        let mut ecoute = prise.pousser(demande, jeton)?;
        let mut place = vec![0; BLOC_MAX];
        let mut position = 0;
        while ecoute && position < taille {
            let reste = usize::try_from(taille - position).unwrap_or(usize::MAX);
            let voulus = reste.min(BLOC_MAX);
            if remplir(source, &mut place[..voulus])? < voulus {
                return Err(Panne::AChange);
            }
            ecoute = prise.pousser(adb::bloc(&place[..voulus]), jeton)?;
            position += voulus as u64;
            if let Some(partis) = position.checked_sub(EN_ROUTE) {
                avance(partis);
            }
        }
        if ecoute {
            // Elle a grandi depuis qu'on l'a mesurée.
            if remplir(source, &mut [0])? > 0 {
                return Err(Panne::AChange);
            }
            prise.pousser(adb::fin_d_envoi(date), jeton)?;
        }
        let marque = prise.fixe(jeton)?;
        let longueur = prise.nombre(jeton)?;
        match marque {
            marque::OUI if ecoute && longueur == 0 => {
                // Elle ressert à tout le reste, qui n'écrit rien.
                prise.patienter(avant);
                self.prise = Some(prise);
                avance(taille);
                Ok(())
            }
            marque::NON => {
                let phrase = lire_une_phrase(&mut prise, longueur, jeton)?;
                Err(adb::refus_d_un_geste(&phrase))
            }
            _ => Err(Panne::ReponseIllisible),
        }
    }

    fn relire_l_envoi(
        &mut self,
        provisoire: &CheminDistant,
        taille: u64,
        jeton: &Jeton,
    ) -> Result<Etat, Panne> {
        match self.voir(provisoire, jeton)? {
            Some(vu) if vu.etat.genre == Genre::Fichier && vu.etat.taille == taille => Ok(vu.etat),
            _ => Err(Panne::AChange),
        }
    }

    /// Efface un envoi manqué, même après un arrêt ; vrai si c'est confirmé.
    fn abandonner(&mut self, provisoire: &CheminDistant, jeton: &Jeton) -> bool {
        self.relire(jeton, |s, jeton| s.oter(provisoire, jeton))
            .is_ok()
    }

    /// Efface d'abord ce qu'une session a laissé dans ce dossier : seulement ce que dit le carnet, et si c'est bien un fichier.
    pub(super) fn ranger(&mut self, dossier: &CheminDistant, jeton: &Jeton) -> Result<(), Panne> {
        let laisses = self.suivi.laisses(dossier);
        for ceux_ci in laisses.chunks(FICHIERS_MAX) {
            match self.ranger_ceux_ci(&ceux_ci.iter().collect::<Vec<_>>(), jeton) {
                // Refusé cette fois-ci : à la prochaine.
                Err(panne) if !panne.ferme_la_session() && panne != Panne::Arretee => {}
                fait => fait?,
            }
        }
        Ok(())
    }

    fn ranger_ceux_ci(&mut self, laisses: &[&CheminDistant], jeton: &Jeton) -> Result<(), Panne> {
        let (mut fichiers, mut partis) = (Vec::new(), Vec::new());
        for (&laisse, vu) in laisses.iter().zip(self.voir_tous(laisses, jeton)?) {
            match vu {
                Ok(Some(vu)) if vu.etat.genre == Genre::Fichier => fichiers.push(laisse),
                Ok(_) => partis.push(laisse),
                Err(_) => {}
            }
        }
        let otes = self.oter_tous(&fichiers, jeton)?;
        let otes = fichiers.into_iter().zip(otes).filter(|(_, ote)| *ote);
        partis.extend(otes.map(|(laisse, _)| laisse));
        self.suivi.rayer_tous(partis);
        Ok(())
    }

    /// Efface cet élément, qui n'est pas un dossier, et s'assure qu'il n'y est plus.
    pub(super) fn oter(&mut self, chemin: &CheminDistant, jeton: &Jeton) -> Result<(), Panne> {
        self.commander(&Commande::Effacer(chemin), jeton, |s, refus, jeton| {
            s.verifier_l_absence(chemin, refus, jeton)
        })
    }
}
