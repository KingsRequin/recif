//! Mettre un envoi à la place d'un fichier, sans jamais risquer l'ancien.
//!
//! `mv -f` vide l'arrivée dès que `rename` refuse, et rien ne dit d'avance qu'il refusera : un dossier sorti de chez une appli
//! (`Android/media/…`) garde sa marque où qu'il soit. Le nouveau change donc d'abord de nom dans le même dossier : `rename` y répond
//! de même, et l'ancien n'y risque rien. Reste ce que MediaProvider changerait entre les deux : l'ancien se relit après.

use recif_core::apercu::Jeton;
use recif_core::distant::commande::Commande;
use recif_core::distant::{CheminDistant, Etat, Genre, Panne};

use super::gestes::le_meme;
use super::{SessionAdb, garde};
use crate::provisoire::jumeau;

impl SessionAdb {
    /// Met le provisoire à la place du fichier auquel mène `arrivee`, avec ses droits (R2215). `shell` ne donne rien à un autre
    /// compte : un fichier qui ne serait plus au même ne se remplace pas.
    pub(super) fn prendre_la_place(
        &mut self,
        provisoire: &CheminDistant,
        arrivee: &CheminDistant,
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        let demande = jumeau(provisoire).ok_or(Panne::Interne)?;
        // Jugés sous leurs vrais chemins, plus longs que ceux de `/sdcard` : ce sont eux qui se relisent ensuite.
        let provisoire = self.situer(provisoire, jeton)?;
        let neuf = self.present(&provisoire, jeton)?;
        let ancien = self.suivre(arrivee, jeton)?;
        if neuf.etat.genre != Genre::Fichier || ancien.etat.genre != Genre::Fichier {
            return Err(Panne::PasUnFichier);
        }
        let vrai = self.demander_le_vrai(arrivee, jeton)?;
        let avant = self.present(&vrai, jeton)?.etat;
        if provisoire.parent() != vrai.parent() {
            return Err(Panne::Interne);
        }
        garde::permettre(&provisoire, &vrai)?;
        if neuf.volume != ancien.volume {
            return Err(Panne::AutreVolume);
        }
        let siens = |etat: &Etat| (etat.proprietaire, etat.groupe);
        if siens(&neuf.etat) != siens(&ancien.etat) {
            return Err(Panne::ProprietaireRefuse);
        }
        if neuf.etat.droits != ancien.etat.droits {
            let droits = ancien.etat.droits.ok_or(Panne::ProprietaireRefuse)?;
            let commande = Commande::Droits(droits, &provisoire);
            self.commander(&commande, jeton, |s, _, jeton| {
                Ok(match s.present(&provisoire, jeton)?.etat.droits {
                    relus if relus == Some(droits) => Ok(()),
                    _ => Err(Panne::ProprietaireRefuse),
                })
            })?;
        }
        let second = jumeau(&provisoire).ok_or(Panne::Interne)?;
        if self.voir(&second, jeton)?.is_some() {
            return Err(Panne::Autre);
        }
        // Comme le premier, sous le nom que connaît l'appelant : c'est là que l'envoi suivant le cherchera.
        self.suivi.noter(&demande);
        let essaye = self.changer_de_nom(&provisoire, &second, &neuf.etat, jeton);
        let (fait, libre) = match essaye {
            Ok(()) => match self.remplacer_par(&second, &vrai, &neuf.etat, avant, jeton) {
                // L'appelant le retrouve sous son nom, même après un arrêt.
                Err(refus) if !refus.ferme_la_session() => {
                    self.relire(jeton, |s, jeton| {
                        s.rendre_son_nom(&second, &provisoire, &neuf.etat, jeton)
                    })?;
                    (Err(refus), true)
                }
                fait => (fait, fait.is_ok()),
            },
            // Rien n'a approché de l'ancien. Reste le fichier vide que `mv` a créé ; s'il résiste, sa note aussi.
            Err(Panne::NonPrisEnCharge) => {
                let ote = self.relire(jeton, |s, jeton| s.oter(&second, jeton));
                match ote {
                    Err(panne) if panne.ferme_la_session() && panne != Panne::Incertaine => {
                        return Err(panne);
                    }
                    ote => (essaye, ote.is_ok()),
                }
            }
            Err(panne) => (essaye, !panne.ferme_la_session()),
        };
        if libre {
            self.suivi.rayer(&demande);
        }
        fait
    }

    /// `mv -n` d'un provisoire vers un autre nom provisoire. Là où `rename` refuse, `mv` en crée un double vide, puis meurt :
    /// [`Panne::NonPrisEnCharge`], et le double est à effacer.
    fn changer_de_nom(
        &mut self,
        de: &CheminDistant,
        vers: &CheminDistant,
        parti: &Etat,
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        let commande = Commande::Renommer { de, vers };
        self.commander(&commande, jeton, |s, refus, jeton| {
            let reste = s.voir(de, jeton)?.map(|vu| vu.etat);
            let la = s.voir(vers, jeton)?.map(|vu| vu.etat);
            let vide = |la: Etat| la.genre == Genre::Fichier && la.taille == 0;
            Ok(match (reste, la) {
                (None, Some(la)) if le_meme(&la, parti) => Ok(()),
                (Some(_), None) => Err(refus.unwrap_or(Panne::Autre)),
                (Some(_), Some(la)) if refus.is_some() && vide(la) => Err(Panne::NonPrisEnCharge),
                // Pris à l'instant par un autre : `mv -n` n'y a pas touché.
                (Some(_), Some(_)) if refus.is_none() => Err(Panne::Autre),
                _ => Err(Panne::Incertaine),
            })
        })
    }

    /// Défait [`Self::changer_de_nom`]. Un fichier qui n'est plus là n'a pas de nom à retrouver ; un autre échec le laisse là où
    /// l'appelant ne le cherchera pas.
    fn rendre_son_nom(
        &mut self,
        second: &CheminDistant,
        provisoire: &CheminDistant,
        neuf: &Etat,
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        let rendu = match self.voir(second, jeton) {
            Ok(None) => Ok(()),
            Ok(Some(_)) => self.changer_de_nom(second, provisoire, neuf, jeton),
            Err(panne) => Err(panne),
        };
        rendu.map_err(|panne| match panne.ferme_la_session() {
            true => panne,
            false => Panne::Incertaine,
        })
    }

    /// `mv -f`, une fois [essayé](Self::changer_de_nom) que `rename` accepte ce fichier dans ce dossier.
    fn remplacer_par(
        &mut self,
        provisoire: &CheminDistant,
        vrai: &CheminDistant,
        neuf: &Etat,
        avant: Etat,
        jeton: &Jeton,
    ) -> Result<(), Panne> {
        let commande = Commande::Remplacer {
            de: provisoire,
            vers: vrai,
        };
        // Le provisoire encore là ne prouve rien de l'ancien : si `rename` a refusé quand même, `mv` l'a vidé avant de mourir.
        self.commander(&commande, jeton, |s, refus, jeton| {
            let reste = s.voir(provisoire, jeton)?.is_some();
            let la = s.voir(vrai, jeton)?.map(|vu| vu.etat);
            let intact = la == Some(avant);
            Ok(match refus {
                // Parti, il a pris la place, quoi qu'un autre en fasse ensuite.
                None if !reste => Ok(()),
                Some(_) if !reste && !intact && la.is_some_and(|la| le_meme(&la, neuf)) => Ok(()),
                _ if intact => Err(refus.unwrap_or(Panne::Autre)),
                _ => Err(Panne::Incertaine),
            })
        })
    }
}
