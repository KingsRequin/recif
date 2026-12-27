//! Prendre des clés et les rendre comme elles étaient.
//!
//! Le retour ne touche qu'aux valeurs encore à nous, remet celles d'avant, puis enlève une à une les clés que nous
//! avions créées, si elles sont vides : jamais un arbre. Chaque clé créée porte une note qui dit combien de ses
//! niveaux l'ont été : le retour est exact même sans la sauvegarde, là où rien n'existait.

use std::io;
use std::path::Path;

use recif_core::stockage;

use crate::cles::{Brut, Cle, Valeur, meme_nom};
use crate::registre::RegistreEcrit;
use crate::sauvegarde::{self, Avant, Fichier, Sauvee, Sauvegarde};

/// La note des clés créées : une valeur de plus, que Windows ne lit pas.
const NOTE: &str = "Recif.ClesCreees";

/// Des clés prises ensemble, et le fichier qui garde ce qu'elles étaient.
pub struct Pose<'a> {
    pub cles: &'a [Cle],
    pub sauvegarde: &'a Path,
}

/// Toujours relu au registre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Etat {
    Eteint,
    Allume,
    /// Un autre logiciel a changé une de nos valeurs, ou elles datent d'une autre porte.
    EnPartie,
    /// Des clés sont à nous, et la porte qu'elles visent n'est plus là : aucun dossier ne s'ouvre. Seul
    /// [`crate::explorateur::Interrupteur`] le dit.
    SansPorte,
}

impl Etat {
    fn de(jugees: &[Jugee]) -> Self {
        let en_place = |j: &Jugee| j.a_nous && j.actuelle.as_ref() == Some(j.voulue);
        if jugees.iter().all(en_place) {
            Self::Allume
        } else if jugees.iter().any(|j| j.a_nous) {
            Self::EnPartie
        } else {
            Self::Eteint
        }
    }
}

/// Une valeur de la liste, telle que le registre la tient.
struct Jugee<'a> {
    valeur: Valeur,
    voulue: &'a Brut,
    actuelle: Option<Brut>,
    a_nous: bool,
}

/// Une valeur à changer : `de` ce qu'elle est à ce qu'elle devient. Changée entre-temps, elle reste.
struct Changement {
    valeur: Valeur,
    de: Option<Brut>,
    en: Option<Brut>,
}

impl Changement {
    fn inverse(self) -> Self {
        Self {
            de: self.en,
            en: self.de,
            ..self
        }
    }

    fn faire(&self, registre: &dyn RegistreEcrit) -> io::Result<()> {
        if registre.lire(&self.valeur)? != self.de {
            return Ok(());
        }
        match &self.en {
            Some(brut) => registre.ecrire(&self.valeur, brut)?,
            None => registre.supprimer(&self.valeur)?,
        }
        if registre.lire(&self.valeur)? == self.en {
            Ok(())
        } else {
            Err(io::Error::other("Windows n'a pas gardé l'écriture"))
        }
    }
}

impl Pose<'_> {
    pub fn etat(&self, registre: &dyn RegistreEcrit) -> io::Result<Etat> {
        let fichier = Fichier::lire(self.sauvegarde)?;
        let jugees = self.juger(registre, fichier.sauvegarde.as_ref())?;
        Ok(Etat::de(&jugees))
    }

    /// Prend les clés, après avoir sauvegardé ce qu'elles sont. En erreur, tout est comme avant ; si même cela
    /// n'a pas pu se faire, la sauvegarde reste et [`Pose::rendre`] finira.
    pub fn prendre(&self, registre: &dyn RegistreEcrit) -> io::Result<()> {
        let fichier = Fichier::lire(self.sauvegarde)?;
        let ancienne = fichier.sauvegarde.as_ref();
        let jugees = self.juger(registre, ancienne)?;
        if Etat::de(&jugees) == Etat::Allume {
            return Ok(());
        }
        let absentes = self.absentes(registre)?;
        let mut creees = self.creees(registre, ancienne)?;
        ajouter(&mut creees, absentes.iter().cloned());
        let changements = self.changements(registre, &jugees, &creees)?;

        if fichier.abime() {
            stockage::mettre_de_cote(self.sauvegarde)?;
        }
        let avant_nous = |jugee: Jugee| {
            let connue = ancienne.and_then(|ancienne| ancienne.de(&jugee.valeur));
            let mut poses = connue.map_or_else(Vec::new, |connue| connue.poses.clone());
            if !poses.contains(jugee.voulue) {
                poses.push(jugee.voulue.clone());
            }
            Sauvee {
                avant: match connue {
                    // Notre propre valeur ne se sauvegarde jamais.
                    Some(connue) if jugee.a_nous => connue.avant.clone(),
                    None if jugee.a_nous => Avant::Absente,
                    _ => jugee.actuelle.into(),
                },
                poses,
                valeur: jugee.valeur,
            }
        };
        let valeurs = jugees.into_iter().map(avant_nous).collect();
        let neuve = Sauvegarde::nouvelle(valeurs, creees);
        let octets = fichier.octets.as_deref();
        if let Err(echec) = neuve.ecrire(self.sauvegarde) {
            return Err(match sauvegarde::remettre(self.sauvegarde, octets) {
                Ok(()) => echec,
                Err(suite) => double(&echec, &suite),
            });
        }

        let pris = changements.iter().try_for_each(|c| c.faire(registre));
        let pris = pris.and_then(|()| match self.etat(registre)? {
            Etat::Allume => Ok(()),
            _ => Err(io::Error::other("les clés ne se relisent pas")),
        });
        let Err(echec) = pris else {
            return Ok(());
        };
        let retours = changements.into_iter().rev().map(Changement::inverse);
        let rendu = remettre_les_valeurs(registre, retours)
            .and(enlever_les_cles(registre, absentes))
            .and_then(|()| sauvegarde::remettre(self.sauvegarde, octets));
        Err(match rendu {
            Ok(()) => echec,
            Err(suite) => double(&echec, &suite),
        })
    }

    /// Rend ce qui est encore à nous ; ce qu'un autre a changé reste. En erreur, le reste est rendu, et la
    /// sauvegarde attend la fois suivante.
    pub fn rendre(&self, registre: &dyn RegistreEcrit) -> io::Result<()> {
        let fichier = Fichier::lire(self.sauvegarde)?;
        let sauvee = fichier.sauvegarde.as_ref();
        let jugees = self.juger(registre, sauvee)?;
        let creees = self.creees(registre, sauvee)?;
        let mut retours = Vec::new();
        for cle in self.cles {
            // Enlevée la dernière de sa clé : coupé avant, le retour la relira.
            let note = cle.note();
            if let Some(notee) = registre.lire(&note)? {
                retours.push(Changement {
                    valeur: note,
                    de: Some(notee),
                    en: None,
                });
            }
            let ici = |j: &&Jugee| j.a_nous && j.valeur.cle == cle.chemin;
            for jugee in jugees.iter().filter(ici) {
                let connue = sauvee.and_then(|sauvee| sauvee.de(&jugee.valeur));
                retours.push(Changement {
                    valeur: jugee.valeur.clone(),
                    de: jugee.actuelle.clone(),
                    en: connue.and_then(|connue| match &connue.avant {
                        Avant::Absente => None,
                        Avant::Presente(brut) => Some(brut.clone()),
                    }),
                });
            }
        }
        remettre_les_valeurs(registre, retours.into_iter().rev())
            .and(enlever_les_cles(registre, creees))?;
        if fichier.abime() {
            stockage::mettre_de_cote(self.sauvegarde)?;
        }
        sauvegarde::remettre(self.sauvegarde, None)
    }

    /// Chaque valeur de la liste, et si elle est encore à nous : celle que nous mettons ou mettions, celle que la
    /// sauvegarde dit avoir mise, ou une qui vise une porte. Les valeurs d'une commande la suivent : à un autre si
    /// elle l'est ; si elle manque, à nous quand la sauvegarde ou la note de la clé le dit.
    fn juger(
        &self,
        registre: &dyn RegistreEcrit,
        sauvee: Option<&Sauvegarde>,
    ) -> io::Result<Vec<Jugee<'_>>> {
        let mut toutes = Vec::new();
        for cle in self.cles {
            let commande_absente = match cle.commande() {
                Some(commande) => registre.lire(&commande)?.is_none(),
                None => false,
            };
            let creee = registre.lire(&cle.note())?.is_some();
            let debut = toutes.len();
            for (nom, voulue) in &cle.valeurs {
                let valeur = Valeur::nouvelle(&cle.chemin, nom);
                let actuelle = registre.lire(&valeur)?;
                let posee = sauvee.and_then(|sauvee| sauvee.de(&valeur));
                let a_nous = actuelle.as_ref().is_some_and(|actuelle| {
                    let ancienne = |(place, brut): &(_, Brut)| place == nom && brut == actuelle;
                    let connue = actuelle == voulue || cle.anciennes.iter().any(ancienne);
                    actuelle.vise_la_porte()
                        || posee.is_some_and(|posee| posee.poses.contains(actuelle))
                        || connue && (creee || !commande_absente)
                });
                toutes.push(Jugee {
                    valeur,
                    voulue,
                    actuelle,
                    a_nous,
                });
            }
            let d_ici = &mut toutes[debut..];
            let commande = cle.commande();
            let commande_d_un_autre = |j: &Jugee| {
                commande.as_ref() == Some(&j.valeur) && j.actuelle.is_some() && !j.a_nous
            };
            if d_ici.iter().any(commande_d_un_autre) {
                d_ici.iter_mut().for_each(|jugee| jugee.a_nous = false);
            }
        }
        Ok(toutes)
    }

    /// Ce que la pose change, dans l'ordre de la liste ; la note d'une clé avant ses valeurs.
    fn changements(
        &self,
        registre: &dyn RegistreEcrit,
        jugees: &[Jugee],
        creees: &[String],
    ) -> io::Result<Vec<Changement>> {
        let mut changements = Vec::new();
        for cle in self.cles {
            let est_creee = |niveau: &&str| creees.iter().any(|creee| meme_nom(creee, niveau));
            let niveaux = cle.niveaux().filter(est_creee).count();
            let note = cle.note();
            if niveaux > 0 {
                changements.push(Changement {
                    de: registre.lire(&note)?,
                    en: Some(Brut::nombre(niveaux as u32)),
                    valeur: note,
                });
            }
            for jugee in jugees.iter().filter(|j| j.valeur.cle == cle.chemin) {
                changements.push(Changement {
                    valeur: jugee.valeur.clone(),
                    de: jugee.actuelle.clone(),
                    en: Some(jugee.voulue.clone()),
                });
            }
        }
        changements.retain(|c| c.de != c.en);
        Ok(changements)
    }

    /// Les clés de la liste, et celles qui les portent, qui n'existent pas.
    fn absentes(&self, registre: &dyn RegistreEcrit) -> io::Result<Vec<String>> {
        let mut absentes = Vec::new();
        for niveau in self.cles.iter().flat_map(Cle::niveaux) {
            if registre.sous_cles(niveau)?.is_none() {
                ajouter(&mut absentes, [niveau.to_owned()]);
            }
        }
        Ok(absentes)
    }

    /// Les clés de la liste, et celles qui les portent, que nous avons créées : d'après la sauvegarde et les notes.
    fn creees(
        &self,
        registre: &dyn RegistreEcrit,
        sauvee: Option<&Sauvegarde>,
    ) -> io::Result<Vec<String>> {
        let sauvees = sauvee.map_or(&[][..], |sauvee| &sauvee.cles_creees);
        let mut creees = Vec::new();
        for cle in self.cles {
            let note = registre.lire(&cle.note())?;
            let notes = note.and_then(|note| note.en_nombre()).unwrap_or(0);
            let est_creee = |(rang, niveau): &(usize, &str)| {
                *rang < notes as usize || sauvees.iter().any(|creee| meme_nom(creee, niveau))
            };
            let niveaux = cle.niveaux().enumerate().filter(est_creee);
            ajouter(&mut creees, niveaux.map(|(_, niveau)| niveau.to_owned()));
        }
        Ok(creees)
    }
}

impl Cle {
    fn note(&self) -> Valeur {
        Valeur::nouvelle(&self.chemin, NOTE)
    }

    /// La valeur qui lance la porte, si la clé en a une.
    fn commande(&self) -> Option<Valeur> {
        let lance = |(nom, voulue): &&(&str, Brut)| nom.is_empty() && voulue.vise_la_porte();
        let (nom, _) = self.valeurs.iter().find(lance)?;
        Some(Valeur::nouvelle(&self.chemin, nom))
    }
}

/// Fait chaque changement, même après un échec, sauf dans la clé où il est tombé : sa commande, qui vient la
/// dernière, reste avec les valeurs qui l'accompagnent. Rend le premier échec.
fn remettre_les_valeurs(
    registre: &dyn RegistreEcrit,
    changements: impl Iterator<Item = Changement>,
) -> io::Result<()> {
    let mut issue = Ok(());
    let mut arretees: Vec<String> = Vec::new();
    for changement in changements {
        if arretees.contains(&changement.valeur.cle) {
            continue;
        }
        if let Err(echec) = changement.faire(registre) {
            arretees.push(changement.valeur.cle);
            issue = issue.and(Err(echec));
        }
    }
    issue
}

/// Enlève celles de ces clés qui sont vides, les plus profondes d'abord. Rend le premier échec.
fn enlever_les_cles(registre: &dyn RegistreEcrit, mut cles: Vec<String>) -> io::Result<()> {
    cles.sort_by_key(|cle| std::cmp::Reverse(cle.matches('\\').count()));
    let enlever = |cle: &String| registre.supprimer_cle_vide(cle);
    cles.iter().map(enlever).fold(Ok(()), io::Result::and)
}

fn ajouter(cles: &mut Vec<String>, neuves: impl IntoIterator<Item = String>) {
    for neuve in neuves {
        if !cles.iter().any(|cle| meme_nom(cle, &neuve)) {
            cles.push(neuve);
        }
    }
}

fn double(echec: &io::Error, suite: &io::Error) -> io::Error {
    io::Error::other(format!(
        "{echec} ; puis, en remettant tout comme avant : {suite}"
    ))
}

#[cfg(test)]
mod tests;
