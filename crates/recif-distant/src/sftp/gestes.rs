//! Renommer, créer, effacer : regarder d'abord, demander, puis relire.

use std::ops::ControlFlow;

use recif_core::apercu::Jeton;
use recif_core::distant::sftp::{Attributs, Demande};
use recif_core::distant::{CheminDistant, Etat, Genre, Panne};

use super::ecriture::fait;
use super::{SessionSftp, a_demander};

/// Les droits d'un dossier neuf, dont l'hôte ôte encore ceux que son `umask` refuse.
const DROITS_D_UN_DOSSIER: u32 = 0o755;

impl SessionSftp {
    /// Ce qui porte ce nom, lien non suivi ; `None` si rien ne le porte.
    fn voir(&mut self, chemin: &CheminDistant, jeton: &Jeton) -> Result<Option<Etat>, Panne> {
        match self.demander_l_etat(&Demande::Etat(a_demander(chemin)?), jeton) {
            Ok(etat) => Ok(Some(etat)),
            Err(Panne::Introuvable) => Ok(None),
            Err(panne) => Err(panne),
        }
    }

    pub(super) fn present(&mut self, chemin: &CheminDistant, jeton: &Jeton) -> Result<Etat, Panne> {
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
        let dossier = self.demander_un_chemin(a_demander(&dossier)?, jeton)?;
        Ok(dossier.joindre(&nom))
    }

    /// Un dossier de premier niveau ne se change pas, même vu par un lien (R2216), ni un lien, qui en tient souvent lieu (`/bin`) ; un
    /// fichier, si. La racine n'est jamais autre chose qu'un dossier.
    fn proteger(
        &mut self,
        chemin: &CheminDistant,
        genre: Genre,
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        if matches!(genre, Genre::Fichier | Genre::Special) {
            return Ok(());
        }
        let protege =
            chemin.est_de_premier_niveau() || self.situer(chemin, jeton)?.est_de_premier_niveau();
        match protege {
            true => Err(Panne::PremierNiveau),
            false => Ok(()),
        }
    }

    /// Vrai si l'hôte dit que ces deux dossiers sont sur des volumes différents.
    fn changent_de_volume(
        &mut self,
        a: &CheminDistant,
        b: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<bool, Panne> {
        let a = self.demander_le_volume(a.octets(), jeton)?;
        let b = self.demander_le_volume(b.octets(), jeton)?;
        Ok(a.zip(b).is_some_and(|(a, b)| a.numero != b.numero))
    }

    /// Ce qui se juge avant de déplacer `de` vers `vers` ; rend l'état de ce qui part.
    pub(super) fn permettre(
        &mut self,
        de: &CheminDistant,
        vers: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<Etat, Panne> {
        let parti = self.present(de, jeton)?;
        let genre = parti.genre;
        self.proteger(de, genre, jeton)?;
        if self.voir(vers, jeton)?.is_some() {
            return Err(Panne::NomPris);
        }
        // Un nom sans dossier n'est pas un refus de ce nom.
        if self.suivre(a_demander(&dossier_de(vers))?, jeton)?.genre != Genre::Dossier {
            return Err(Panne::PasUnDossier);
        }
        // Il n'en reviendrait pas.
        self.proteger(vers, genre, jeton)?;
        if genre == Genre::Dossier {
            let (de, vers) = (self.situer(de, jeton)?, self.situer(vers, jeton)?);
            if vers.est_dans(&de) {
                return Err(Panne::NomRefuse);
            }
        }
        Ok(parti)
    }

    /// `RENAME`, une fois [permis](Self::permettre). OpenSSH refuse un nom pris, d'un coup là où les liens durs existent (`link`) ;
    /// sinon, et pour tout ce qui n'est pas un fichier, il regarde puis renomme : un nom pris entre les deux serait écrasé. Un autre
    /// serveur fait peut-être autrement.
    pub(super) fn deplacer(
        &mut self,
        de: &CheminDistant,
        vers: &CheminDistant,
        parti: &Etat,
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        let demande = Demande::Renommer {
            de: de.octets(),
            vers: vers.octets(),
        };
        match self.conduite.changer(&demande, jeton, fait) {
            // L'ancien nom est libre : c'est fait, quoi que porte maintenant le nouveau.
            Ok(()) => match self.relire(de, jeton)? {
                None => Ok(()),
                Some(_) => match self.relire(vers, jeton)? {
                    // Rien n'a bougé, quoi qu'il en dise.
                    None => Err(Panne::Autre),
                    Some(_) => Err(Panne::Incertaine),
                },
            },
            Err(panne) if panne.ferme_la_session() || panne == Panne::Arretee => Err(panne),
            // Refusé, à condition que l'arrivée le montre : libre, ou prise par autre chose que ce qui partait.
            Err(panne) => match self.relire(vers, jeton)? {
                Some(la) if se_ressemblent(&la, parti) || self.relire(de, jeton)?.is_none() => {
                    Err(Panne::Incertaine)
                }
                Some(_) => Err(Panne::NomPris),
                // OpenSSH dit « échec » pour un autre volume comme pour le reste.
                None if panne == Panne::Autre
                    && self.changent_de_volume(&dossier_de(de), &dossier_de(vers), jeton)? =>
                {
                    Err(Panne::AutreVolume)
                }
                None => Err(panne),
            },
        }
    }

    /// Ce qui porte ce nom après un geste que l'hôte dit fait. S'il ne se relit pas, rien ne prouve ce geste.
    pub(super) fn relire(
        &mut self,
        chemin: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<Option<Etat>, Panne> {
        self.voir(chemin, jeton)
            .map_err(|panne| match panne.ferme_la_session() {
                true => panne,
                false => Panne::Incertaine,
            })
    }

    pub(super) fn creer(&mut self, chemin: &CheminDistant, jeton: &Jeton) -> Result<(), Panne> {
        if self.voir(chemin, jeton)?.is_some() {
            return Err(Panne::NomPris);
        }
        let demande = Demande::CreerDossier {
            chemin: chemin.octets(),
            attributs: Attributs {
                mode: Some(DROITS_D_UN_DOSSIER),
                ..Attributs::default()
            },
        };
        match self.conduite.changer(&demande, jeton, fait) {
            Ok(()) => match self.relire(chemin, jeton)? {
                Some(etat) if etat.genre == Genre::Dossier => Ok(()),
                Some(_) => Err(Panne::Incertaine),
                None => Err(Panne::Autre),
            },
            Err(panne) if panne.ferme_la_session() => Err(panne),
            Err(panne) => Err(self.pourquoi_pas_cree(chemin, panne, jeton)),
        }
    }

    /// Un lien s'efface lui-même, jamais sa cible.
    pub(super) fn effacer(&mut self, chemin: &CheminDistant, jeton: &Jeton) -> Result<(), Panne> {
        let Some(etat) = self.voir(chemin, jeton)? else {
            // Effacé là-bas par un autre : il n'y reste pas ouvert.
            self.lacher(chemin)?;
            return Err(Panne::Introuvable);
        };
        let genre = etat.genre;
        match genre {
            Genre::Dossier => return Err(Panne::PasUnFichier),
            // Ce peut être un dossier, que certains systèmes laissent effacer ainsi.
            Genre::Illisible => return Err(Panne::NonPrisEnCharge),
            Genre::Fichier | Genre::Lien | Genre::Special => {}
        }
        self.proteger(chemin, genre, jeton)?;
        self.lacher(chemin)?;
        let demande = Demande::Effacer(chemin.octets());
        match self.conduite.changer(&demande, jeton, fait) {
            Ok(()) => self.verifier_l_absence(chemin, jeton),
            Err(panne)
                if panne.ferme_la_session()
                    || matches!(panne, Panne::Arretee | Panne::Introuvable) =>
            {
                Err(panne)
            }
            // Refusé, à condition qu'il soit encore là.
            Err(panne) => match self.relire(chemin, jeton)? {
                Some(_) => Err(panne),
                None => Ok(()),
            },
        }
    }

    pub(super) fn effacer_un_dossier(
        &mut self,
        chemin: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        if self.present(chemin, jeton)?.genre != Genre::Dossier {
            return Err(Panne::PasUnDossier);
        }
        self.proteger(chemin, Genre::Dossier, jeton)?;
        let demande = Demande::EffacerDossier(chemin.octets());
        match self.conduite.changer(&demande, jeton, fait) {
            Ok(()) => self.verifier_l_absence(chemin, jeton),
            // « Échec » vaut pour tout ce qui n'est ni un droit ni une absence : plein, monté, occupé.
            Err(Panne::Autre) => match self.est_vide(chemin, jeton)? {
                true => Err(Panne::Autre),
                false => Err(Panne::PasVide),
            },
            Err(panne) => Err(panne),
        }
    }

    /// Dit « fait », et toujours là : l'hôte ment, ou un autre vient de le refaire.
    fn verifier_l_absence(&mut self, chemin: &CheminDistant, jeton: &Jeton) -> Result<(), Panne> {
        match self.relire(chemin, jeton)? {
            None => Ok(()),
            Some(_) => Err(Panne::Incertaine),
        }
    }

    /// Faux si l'hôte y montre quelque chose ; une panne s'il ne se lit pas.
    fn est_vide(&mut self, dossier: &CheminDistant, jeton: &Jeton) -> Result<bool, Panne> {
        let mut vide = true;
        let lu = self.parcourir(dossier, jeton, &mut |_| {
            vide = false;
            ControlFlow::Break(())
        });
        match vide {
            true => lu.map(|()| true),
            false => Ok(false),
        }
    }
}

/// Vrai si l'un peut être l'autre ; ses droits ont pu changer avant qu'il parte.
pub(super) fn se_ressemblent(a: &Etat, b: &Etat) -> bool {
    (a.genre, a.taille, a.modifie) == (b.genre, b.taille, b.modifie)
}

fn dossier_de(chemin: &CheminDistant) -> CheminDistant {
    chemin.parent().unwrap_or_else(CheminDistant::racine)
}
