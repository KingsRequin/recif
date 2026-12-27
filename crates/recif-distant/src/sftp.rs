//! Le client SFTP : une session de [`Lointain`] à travers un [`Flux`], les tubes de `ssh.exe` (R2203, R2204).
//!
//! Pour ce qui change l'hôte (`ecriture`, `livraison`, `gestes`), une règle : une panne qui ne ferme pas la session est un refus de
//! l'hôte ou de Récif, et rien de ce qui porte un nom final n'a changé ; celle qui la ferme ne dit pas si c'est fait. « Fait » se
//! dit après relecture, et un « fait » que la relecture ne montre pas est [`Panne::Incertaine`].

mod conduite;
mod ecriture;
mod ensemble;
mod envoi;
mod gestes;
mod lecture;
mod liste;
mod livraison;

use std::io::Read;
use std::ops::ControlFlow;
use std::time::Duration;

use recif_core::apercu::Jeton;
use recif_core::distant::sftp::{
    Accueil, Attributs, Demande, Reponse, VERSION, acces, avec_des_textes, extension, limites,
    place, statut, volume,
};
use recif_core::distant::{CheminDistant, EntreeDistante, Etat, Genre, Panne, Place, Voulu};

use crate::Lointain;
use crate::carnet::Suivi;
use crate::ensemble::{Envoyes, Petit, Sort};
use crate::provisoire::un_provisoire;
pub(crate) use conduite::Bouts;
use conduite::Conduite;
use lecture::Lecture;
use livraison::Envoye;

/// Sans réponse pendant ce temps, un serveur est muet. `ssh.exe` s'aperçoit seul d'une ligne coupée ; ceci vaut pour un
/// serveur joint, mais dont le disque ou le programme est bloqué.
pub(crate) const PATIENCE: Duration = Duration::from_secs(30);

/// Ce que porte une lecture ou une écriture quand le serveur n'en dit rien (R2204).
const MORCEAU: u64 = 32 << 10;

/// Le plus qu'elle porte, quoi que le serveur permette : [`EN_VOL_MAX`] fois cela, en mémoire, au pire.
const MORCEAU_MAX: u64 = 256 << 10;

/// Le plus long chemin qui se demande, bien au-delà de ce que prend un système : un serveur ne fait pas grossir nos
/// demandes par les noms qu'il donne.
const CHEMIN_MAX: usize = 16 << 10;

/// Ce qui tient la connexion (voir [`Bouts`]) : ses deux bouts servent chacun sur un fil à lui. Lâché, il la ferme, et
/// une lecture ou une écriture qui attendait finit.
pub(crate) trait Flux: Send {
    /// Pourquoi il s'est fermé, avant que le serveur ait rien dit.
    fn cause(&mut self) -> Panne;
}

pub(crate) struct SessionSftp {
    conduite: Conduite,
    sait_la_place: bool,
    /// Ce que porte une lecture.
    lecture: u32,
    /// Ce que porte une écriture.
    ecriture: u32,
    sait_vider: bool,
    sait_remplacer: bool,
    suivi: Suivi,
    /// Ce qui est écrit, et attend sa place.
    envoyes: Vec<Envoye>,
    /// La place des noms d'un dossier, au plus.
    noms_max: usize,
}

impl SessionSftp {
    /// Une session par cette connexion.
    pub fn ouvrir(bouts: Bouts, patience: Duration, jeton: &Jeton) -> Result<Self, Panne> {
        Self::saluer(bouts, patience, jeton).map_err(|panne| match panne {
            // Une clé à confirmer, plusieurs adresses à essayer : il n'a pas cessé de répondre, il n'a pas été joint.
            Panne::Muet => Panne::ConnexionEchouee,
            _ => panne,
        })
    }

    /// Note désormais ses provisoires au carnet.
    pub fn noter_dans(&mut self, suivi: Suivi) {
        self.suivi = suivi;
    }

    fn saluer(bouts: Bouts, patience: Duration, jeton: &Jeton) -> Result<Self, Panne> {
        let (mut conduite, salut) = Conduite::ouvrir(bouts, patience, jeton)?;
        let accueil = Accueil::lire(&salut).ok().filter(|a| a.version == VERSION);
        let accueil = accueil.ok_or(Panne::ReponseIllisible)?;
        let (mut lecture, mut ecriture) = (0, 0);
        if accueil.connait(extension::LIMITES) {
            let demande = Demande::Etendue {
                nom: extension::LIMITES,
                reste: &[],
            };
            (lecture, ecriture) = conduite.poser(&demande, jeton, |reponse| match reponse {
                Reponse::Etendue(octets) => limites(octets).ok(),
                // Annoncée, puis refusée : comme si elle n'était pas dite.
                Reponse::Statut(_) => Some((0, 0)),
                _ => None,
            })?;
        }
        let morceau = |dite| match dite {
            0 => MORCEAU,
            dite => dite.min(MORCEAU_MAX),
        };
        Ok(Self {
            conduite,
            sait_la_place: accueil.connait(extension::PLACE),
            sait_vider: accueil.connait(extension::VIDER),
            sait_remplacer: accueil.connait(extension::REMPLACER),
            lecture: morceau(lecture) as u32,
            ecriture: morceau(ecriture) as u32,
            suivi: Suivi::default(),
            envoyes: Vec::new(),
            noms_max: liste::NOMS_MAX,
        })
    }

    /// Un geste entier : ce que le précédent a laissé en route s'oublie, même s'il a paniqué ; une panne qui ferme la
    /// session l'achève.
    fn faire<R>(&mut self, f: impl FnOnce(&mut Self) -> Result<R, Panne>) -> Result<R, Panne> {
        if self.conduite.morte {
            return Err(Panne::Coupee);
        }
        self.conduite.oublier();
        (self.conduite.tient, self.conduite.arret) = (false, None);
        let rendu = f(self);
        if let Err(panne) = &rendu {
            self.conduite.morte |= panne.ferme_la_session();
        }
        rendu
    }

    /// Ouvre, laisse `f` se servir de la poignée, puis la referme quoi qu'il arrive.
    fn avec_une_poignee<R>(
        &mut self,
        demande: &Demande,
        jeton: &Jeton,
        f: impl FnOnce(&mut Self, &[u8]) -> Result<R, Panne>,
    ) -> Result<R, Panne> {
        let poignee = self
            .conduite
            .poser(demande, jeton, |reponse| match reponse {
                Reponse::Poignee(poignee) => Some(poignee.to_vec()),
                _ => None,
            })?;
        let rendu = f(self, &poignee);
        let vivante = !matches!(&rendu, Err(panne) if panne.ferme_la_session());
        // Ce qui est lu l'est : une coupure ici ne vaut que pour la suite.
        self.conduite.morte |= vivante && self.conduite.fermer(&poignee).is_err();
        rendu
    }

    fn demander_l_etat(&mut self, demande: &Demande, jeton: &Jeton) -> Result<Etat, Panne> {
        let etat = |reponse: &Reponse| match reponse {
            Reponse::Etat(attributs) => Some(Ok(attributs.etat())),
            // Un nom que son disque ne prend pas : il ne porte rien, et ne portera rien.
            Reponse::Statut(statut::MAUVAIS) => Some(Err(Panne::NomRefuse)),
            _ => None,
        };
        self.conduite.poser(demande, jeton, etat)?
    }

    /// L'état au bout des liens. OpenSSH dit « absent » d'un lien cassé ou sans fin comme de rien du tout : il faut
    /// regarder ce qui est là pour les distinguer.
    fn suivre(&mut self, chemin: &[u8], jeton: &Jeton) -> Result<Etat, Panne> {
        let suivi = self.demander_l_etat(&Demande::EtatSuivi(chemin), jeton);
        if suivi != Err(Panne::Introuvable) {
            return suivi;
        }
        match self.demander_l_etat(&Demande::Etat(chemin), jeton)?.genre {
            Genre::Lien => Err(Panne::LienSansFin),
            _ => suivi,
        }
    }

    /// Le volume qui porte `chemin` ; `None` si le serveur ne le dit pas.
    fn demander_le_volume(
        &mut self,
        chemin: &[u8],
        jeton: &Jeton,
    ) -> Result<Option<Volume>, Panne> {
        if !self.sait_la_place {
            return Ok(None);
        }
        let demande = Demande::Etendue {
            nom: extension::PLACE,
            reste: &avec_des_textes(&[chemin]),
        };
        let dit = |octets: &[u8]| {
            Some(Volume {
                numero: volume(octets).ok()?,
                place: place(octets).ok()?,
            })
        };
        self.conduite
            .poser(&demande, jeton, |reponse| match reponse {
                Reponse::Etendue(octets) => Some(Some(dit(octets)?)),
                Reponse::Statut(statut::INCONNU | statut::ECHEC) => Some(None),
                _ => None,
            })
    }

    /// Le seul nom que porte la réponse.
    fn demander_un_nom(&mut self, demande: &Demande, jeton: &Jeton) -> Result<Vec<u8>, Panne> {
        self.conduite
            .poser(demande, jeton, |reponse| match reponse {
                Reponse::Noms(noms) => Some(noms.first()?.nom.to_vec()),
                _ => None,
            })
    }

    fn demander_un_chemin(&mut self, de: &[u8], jeton: &Jeton) -> Result<CheminDistant, Panne> {
        let nom = self.demander_un_nom(&Demande::CheminReel(de), jeton)?;
        CheminDistant::new(nom).ok_or(Panne::ReponseIllisible)
    }
}

struct Volume {
    numero: u64,
    place: Place,
}

/// Les octets d'un chemin, s'il n'est pas trop long pour se demander.
fn a_demander(chemin: &CheminDistant) -> Result<&[u8], Panne> {
    Some(chemin.octets())
        .filter(|octets| octets.len() <= CHEMIN_MAX)
        .ok_or(Panne::NomRefuse)
}

impl Lointain for SessionSftp {
    fn depart(&mut self, jeton: &Jeton) -> Result<CheminDistant, Panne> {
        self.faire(|s| s.demander_un_chemin(b".", jeton))
    }

    fn lister(
        &mut self,
        dossier: &CheminDistant,
        jeton: &Jeton,
        lot: &mut dyn FnMut(Vec<EntreeDistante>) -> ControlFlow<()>,
    ) -> Result<(), Panne> {
        self.faire(|s| s.parcourir(dossier, jeton, lot))
    }

    fn etat(&mut self, chemin: &CheminDistant, jeton: &Jeton) -> Result<Etat, Panne> {
        self.faire(|s| s.demander_l_etat(&Demande::Etat(a_demander(chemin)?), jeton))
    }

    fn etat_suivi(&mut self, chemin: &CheminDistant, jeton: &Jeton) -> Result<Etat, Panne> {
        self.faire(|s| s.suivre(a_demander(chemin)?, jeton))
    }

    fn chemin_reel(
        &mut self,
        chemin: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<CheminDistant, Panne> {
        self.faire(|s| {
            let octets = a_demander(chemin)?;
            // OpenSSH donne aussi le chemin de ce qui n'existe pas, si son dossier existe.
            s.suivre(octets, jeton)?;
            s.demander_un_chemin(octets, jeton)
        })
    }

    fn cible(&mut self, chemin: &CheminDistant, jeton: &Jeton) -> Result<Vec<u8>, Panne> {
        self.faire(|s| s.demander_un_nom(&Demande::Cible(a_demander(chemin)?), jeton))
    }

    fn lire(
        &mut self,
        chemin: &CheminDistant,
        au_plus: Option<u64>,
        jeton: &Jeton,
        bloc: &mut dyn FnMut(&[u8]) -> ControlFlow<()>,
    ) -> Result<u64, Panne> {
        self.faire(|s| {
            let chemin = a_demander(chemin)?;
            // Avant d'ouvrir : ouvrir un tube retiendrait le serveur jusqu'à ce que quelqu'un y écrive.
            let etat = s.suivre(chemin, jeton)?;
            match etat.genre {
                Genre::Fichier => {}
                // Un serveur qui ne dit pas le mode : ce peut être un tube.
                Genre::Illisible => return Err(Panne::NonPrisEnCharge),
                _ => return Err(Panne::PasUnFichier),
            }
            let demande = Demande::Ouvrir {
                chemin,
                acces: acces::LIRE,
                attributs: Attributs::default(),
            };
            s.avec_une_poignee(&demande, jeton, |s, poignee| {
                let lecture = Lecture {
                    conduite: &mut s.conduite,
                    poignee,
                    taille: etat.taille,
                    au_plus,
                    morceau: s.lecture,
                };
                lecture.mener(jeton, bloc)
            })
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
        self.faire(|s| s.ecrire(provisoire, source, taille, voulu, jeton, avance))
    }

    fn mettre_en_place(
        &mut self,
        provisoire: &CheminDistant,
        arrivee: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        un_provisoire(provisoire)?;
        self.faire(|s| {
            s.nommer(provisoire, arrivee, jeton)?;
            s.suivi.rayer(provisoire);
            s.lacher(provisoire)
        })
    }

    fn envoyer_ensemble(&mut self, petits: &[Petit], jeton: &Jeton) -> Envoyes {
        let mut sorts = vec![Sort::PasParti; petits.len()];
        let fait = self.faire(|s| {
            let (rendus, fait) = s.envoyer_tous(petits, jeton);
            sorts = rendus;
            fait
        });
        (sorts, fait)
    }

    fn remplacer(
        &mut self,
        provisoire: &CheminDistant,
        arrivee: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        un_provisoire(provisoire)?;
        self.faire(|s| {
            s.prendre_la_place(provisoire, arrivee, jeton)?;
            s.suivi.rayer(provisoire);
            s.lacher(provisoire)
        })
    }

    fn renommer(
        &mut self,
        de: &CheminDistant,
        vers: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        self.faire(|s| {
            let parti = s.permettre(de, vers, jeton)?;
            s.deplacer(de, vers, &parti, jeton)
        })
    }

    fn creer_dossier(&mut self, chemin: &CheminDistant, jeton: &Jeton) -> Result<(), Panne> {
        self.faire(|s| s.creer(chemin, jeton))
    }

    fn supprimer_fichier(&mut self, chemin: &CheminDistant, jeton: &Jeton) -> Result<(), Panne> {
        self.faire(|s| {
            s.effacer(chemin, jeton)?;
            s.suivi.rayer(chemin);
            Ok(())
        })
    }

    fn supprimer_dossier_vide(
        &mut self,
        chemin: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        self.faire(|s| s.effacer_un_dossier(chemin, jeton))
    }

    fn place(&mut self, dossier: &CheminDistant, jeton: &Jeton) -> Result<Option<Place>, Panne> {
        self.faire(|s| {
            let octets = a_demander(dossier)?;
            s.suivre(octets, jeton)?;
            Ok(s.demander_le_volume(octets, jeton)?
                .map(|volume| volume.place))
        })
    }

    fn volume(&mut self, dossier: &CheminDistant, jeton: &Jeton) -> Result<Option<u64>, Panne> {
        self.faire(|s| {
            let volume = s.demander_le_volume(a_demander(dossier)?, jeton)?;
            Ok(volume.map(|volume| volume.numero))
        })
    }
}

#[cfg(test)]
mod tests;
