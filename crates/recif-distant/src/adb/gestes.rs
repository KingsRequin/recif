//! Renommer, créer, effacer : regarder d'abord, lancer une commande, puis relire.

use recif_core::apercu::Jeton;
use recif_core::distant::adb::{self, Geste};
use recif_core::distant::commande::Commande;
use recif_core::distant::{CheminDistant, Etat, Genre, Panne};

use super::commandes::Verdict;
use super::garde;
use super::{SessionAdb, Vu};

impl SessionAdb {
    /// Ce qui porte ce nom, lien non suivi ; `None` si rien ne le porte.
    pub(super) fn voir(
        &mut self,
        chemin: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<Option<Vu>, Panne> {
        match self.demander(Geste::Etat, chemin, jeton) {
            Ok(vu) => Ok(Some(vu)),
            Err(Panne::Introuvable) => Ok(None),
            Err(panne) => Err(panne),
        }
    }

    pub(super) fn present(&mut self, chemin: &CheminDistant, jeton: &Jeton) -> Result<Vu, Panne> {
        self.voir(chemin, jeton)?.ok_or(Panne::Introuvable)
    }

    /// Le vrai chemin de ce qui porte ce nom : seuls les liens de son dossier se suivent.
    pub(super) fn situer(
        &mut self,
        chemin: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<CheminDistant, Panne> {
        let (Some(dossier), Some(nom)) = (chemin.parent(), chemin.nom()) else {
            return Ok(CheminDistant::racine());
        };
        Ok(self.demander_le_vrai(&dossier, jeton)?.joindre(&nom))
    }

    /// Un dossier ou un lien de premier niveau ne se change pas, même vu par un lien (R2216) ; ni une carte mémoire entière, ni le
    /// vrai dossier de `/sdcard`, ni ceux qui le portent. Un fichier, si.
    pub(super) fn proteger(
        &mut self,
        chemin: &CheminDistant,
        genre: Genre,
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        if matches!(genre, Genre::Fichier | Genre::Special) {
            return Ok(());
        }
        if chemin.est_de_premier_niveau() {
            return Err(Panne::PremierNiveau);
        }
        let vrai = self.situer(chemin, jeton)?;
        let stockage = match &self.stockage {
            Some(stockage) => stockage.clone(),
            None => {
                let depart = CheminDistant::new(adb::DEPART).ok_or(Panne::Interne)?;
                let stockage = match self.demander_le_vrai(&depart, jeton) {
                    Ok(stockage) => Some(stockage),
                    Err(Panne::Introuvable | Panne::LienSansFin) => None,
                    Err(panne) => return Err(panne),
                };
                self.stockage.insert(stockage).clone()
            }
        };
        let porte = stockage.is_some_and(|stockage| stockage.est_dans(&vrai));
        match porte || vrai.est_de_premier_niveau() || garde::est_un_stockage(&vrai) {
            true => Err(Panne::PremierNiveau),
            false => Ok(()),
        }
    }

    /// `mv -n`, vers un nom libre du même volume : là où `rename` refuse, il recopierait puis effacerait.
    pub(super) fn deplacer(
        &mut self,
        de: &CheminDistant,
        vers: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        let avant = self.present(de, jeton)?;
        self.proteger(de, avant.etat.genre, jeton)?;
        if self.voir(vers, jeton)?.is_some() {
            return Err(Panne::NomPris);
        }
        if garde::refuse_ce_nom(vers) {
            return Err(Panne::NomRefuse);
        }
        let dossier = vers.parent().unwrap_or_else(CheminDistant::racine);
        let dossier = self.suivre(&dossier, jeton)?;
        if dossier.etat.genre != Genre::Dossier {
            return Err(Panne::PasUnDossier);
        }
        // Il n'en reviendrait pas.
        self.proteger(vers, avant.etat.genre, jeton)?;
        if dossier.volume != avant.volume {
            return Err(Panne::AutreVolume);
        }
        self.permettre(de, vers, avant.etat.genre, jeton)?;
        let commande = Commande::Renommer { de, vers };
        self.commander(&commande, jeton, |s, refus, jeton| {
            let reste = s.voir(de, jeton)?;
            Ok(verdict_d_un_nom(
                reste,
                s.voir(vers, jeton)?,
                &avant.etat,
                refus,
            ))
        })
    }

    /// Ce que les vrais chemins disent d'un déplacement : pas dans soi-même, et rien autour des dossiers gardés d'Android, où
    /// `rename` peut refuser alors que le numéro de disque est le même.
    fn permettre(
        &mut self,
        de: &CheminDistant,
        vers: &CheminDistant,
        genre: Genre,
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        let vrai = self.situer(de, jeton)?;
        let vers = match (de.parent() == vers.parent(), vrai.parent(), vers.nom()) {
            (true, Some(dossier), Some(nom)) => dossier.joindre(&nom),
            _ => self.situer(vers, jeton)?,
        };
        let de = vrai;
        if genre == Genre::Dossier && vers.est_dans(&de) {
            return Err(Panne::NomRefuse);
        }
        garde::permettre(&de, &vers)
    }

    pub(super) fn creer(&mut self, chemin: &CheminDistant, jeton: &Jeton) -> Result<(), Panne> {
        let Some(dossier) = chemin.parent() else {
            return Err(Panne::NomPris);
        };
        if self.voir(chemin, jeton)?.is_some() {
            return Err(Panne::NomPris);
        }
        if self.suivre(&dossier, jeton)?.etat.genre != Genre::Dossier {
            return Err(Panne::PasUnDossier);
        }
        if garde::refuse_ce_nom(chemin) {
            return Err(Panne::NomRefuse);
        }
        self.commander(&Commande::CreerDossier(chemin), jeton, |s, refus, jeton| {
            let la = s.voir(chemin, jeton)?;
            let dossier = la
                .as_ref()
                .is_some_and(|vu| vu.etat.genre == Genre::Dossier);
            Ok(match refus {
                None if dossier => Ok(()),
                None if la.is_some() => Err(Panne::Incertaine),
                // Créé, mais ses droits ne se changent pas : `mkdir` dit alors qu'il a échoué.
                Some(Panne::DroitRefuse | Panne::Autre) if dossier => Ok(()),
                refus => Err(refus.unwrap_or(Panne::Autre)),
            })
        })
    }

    /// Un lien s'efface lui-même, jamais sa cible.
    pub(super) fn effacer(&mut self, chemin: &CheminDistant, jeton: &Jeton) -> Result<(), Panne> {
        let genre = self.present(chemin, jeton)?.etat.genre;
        match genre {
            Genre::Dossier => return Err(Panne::PasUnFichier),
            Genre::Illisible => return Err(Panne::NonPrisEnCharge),
            Genre::Fichier | Genre::Lien | Genre::Special => {}
        }
        self.proteger(chemin, genre, jeton)?;
        self.oter(chemin, jeton)
    }

    pub(super) fn effacer_un_dossier(
        &mut self,
        chemin: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        if self.present(chemin, jeton)?.etat.genre != Genre::Dossier {
            return Err(Panne::PasUnDossier);
        }
        self.proteger(chemin, Genre::Dossier, jeton)?;
        self.commander(
            &Commande::EffacerDossier(chemin),
            jeton,
            |s, refus, jeton| s.verifier_l_absence(chemin, refus, jeton),
        )
    }

    /// Dit « fait », et toujours là : un autre vient de le refaire.
    pub(super) fn verifier_l_absence(
        &mut self,
        chemin: &CheminDistant,
        refus: Option<Panne>,
        jeton: &Jeton,
    ) -> Result<Verdict, Panne> {
        Ok(match self.voir(chemin, jeton)? {
            None => Ok(()),
            Some(_) => Err(refus.unwrap_or(Panne::Incertaine)),
        })
    }
}

/// Ce qu'a fait un `mv -n` : ce qui porte encore l'ancien nom, ce qui porte le nouveau, ce qui partait, et pourquoi il dit avoir échoué.
pub(super) fn verdict_d_un_nom(
    reste: Option<Vu>,
    la: Option<Vu>,
    parti: &Etat,
    refus: Option<Panne>,
) -> Verdict {
    match (reste, la) {
        (None, Some(vu)) if le_meme(&vu.etat, parti) => Ok(()),
        (Some(_), None) => Err(refus.unwrap_or(Panne::Autre)),
        // Pris à l'instant. Devant un fichier, `mv -n` finit bien, sans rien faire ; devant un dossier, il échoue.
        (Some(_), Some(_)) if refus.is_none() => Err(Panne::NomPris),
        (Some(_), Some(vu))
            if refus == Some(Panne::PasUnFichier) && vu.etat.genre == Genre::Dossier =>
        {
            Err(Panne::NomPris)
        }
        _ => Err(Panne::Incertaine),
    }
}

/// Vrai si ce qui est arrivé est bien ce qui est parti, autant que cela se voie.
pub(super) fn le_meme(arrive: &Etat, parti: &Etat) -> bool {
    arrive.genre == parti.genre && (parti.genre != Genre::Fichier || arrive.taille == parti.taille)
}
