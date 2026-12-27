//! Lire un fichier ouvert, en rafale : plusieurs morceaux demandés d'avance, remis dans l'ordre des octets.

use std::collections::VecDeque;
use std::ops::ControlFlow;

use recif_core::apercu::Jeton;
use recif_core::distant::Panne;
use recif_core::distant::sftp::{Demande, Reponse, panne, statut};

use super::conduite::{Conduite, EN_VOL_MAX};

/// Un morceau demandé, dont le début a pu arriver.
struct Morceau {
    /// Celui de sa dernière demande.
    numero: u32,
    /// Où commence ce qui manque encore.
    position: u64,
    manque: usize,
    /// Arrivé, et pas encore remis.
    recu: Vec<u8>,
    /// Le fichier finit dans ce morceau.
    dernier: bool,
}

pub struct Lecture<'a> {
    pub conduite: &'a mut Conduite,
    pub poignee: &'a [u8],
    /// Celle que le serveur a dite : elle règle la rafale, pas la fin, que lui seul annonce.
    pub taille: u64,
    pub au_plus: Option<u64>,
    /// Ce que porte une lecture.
    pub morceau: u32,
}

impl Lecture<'_> {
    fn demander(&mut self, position: u64, manque: usize, jeton: &Jeton) -> Result<u32, Panne> {
        let demande = Demande::Lire {
            poignee: self.poignee,
            position,
            taille: manque as u32,
        };
        self.conduite.demander(&demande, jeton)
    }

    /// Remet tout, et rend combien d'octets.
    pub fn mener(
        mut self,
        jeton: &Jeton,
        bloc: &mut dyn FnMut(&[u8]) -> ControlFlow<()>,
    ) -> Result<u64, Panne> {
        let borne = self.au_plus.unwrap_or(u64::MAX);
        let mut remis = 0;
        let mut remettre = |octets: &[u8]| {
            remis += octets.len() as u64;
            match octets.is_empty() || bloc(octets).is_continue() {
                true => Ok(()),
                false => Err(Panne::Arretee),
            }
        };
        let mut file: VecDeque<Morceau> = VecDeque::new();
        let mut demandes = 0;
        loop {
            // Au-delà de la taille dite, un morceau à la fois : le fichier a pu grandir, ou n'en dire aucune (`/proc`).
            while file.len() < EN_VOL_MAX
                && demandes < borne
                && (demandes < self.taille || file.is_empty())
            {
                let manque = (borne - demandes).min(self.morceau.into());
                file.push_back(Morceau {
                    numero: self.demander(demandes, manque as usize, jeton)?,
                    position: demandes,
                    manque: manque as usize,
                    recu: Vec::new(),
                    dernier: false,
                });
                demandes += manque;
            }
            if file.is_empty() {
                return Ok(remis);
            }
            let (numero, corps) = self.conduite.recevoir(jeton)?;
            let (_, reponse) = Reponse::lire(&corps).map_err(|_| Panne::ReponseIllisible)?;
            let rang = file.iter().position(|m| m.numero == numero);
            let rang = rang.ok_or(Panne::ReponseIllisible)?;
            let morceau = &mut file[rang];
            match reponse {
                Reponse::Donnees(octets) if (1..=morceau.manque).contains(&octets.len()) => {
                    morceau.position += octets.len() as u64;
                    morceau.manque -= octets.len();
                    match rang {
                        0 => remettre(octets)?,
                        _ => morceau.recu.extend(octets),
                    }
                    // Une réponse peut être courte sans que le fichier finisse là.
                    if morceau.manque > 0 {
                        let (position, manque) = (morceau.position, morceau.manque);
                        file[rang].numero = self.demander(position, manque, jeton)?;
                    }
                }
                Reponse::Statut(statut::FIN) => {
                    morceau.manque = 0;
                    morceau.dernier = true;
                }
                Reponse::Statut(statut) => return Err(panne(statut)),
                _ => return Err(Panne::ReponseIllisible),
            }
            while let Some(premier) = file.front_mut() {
                remettre(&std::mem::take(&mut premier.recu))?;
                if premier.manque > 0 {
                    break;
                }
                if !premier.dernier {
                    file.pop_front();
                    continue;
                }
                // Des octets viennent d'après cette fin : le fichier a grandi entre-temps, ou le serveur ment.
                return match file.iter().any(|morceau| !morceau.recu.is_empty()) {
                    true => Err(Panne::AChange),
                    false => Ok(remis),
                };
            }
        }
    }
}
