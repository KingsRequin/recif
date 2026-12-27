//! La fiche d'une copie ouverte : ce que Récif sait d'un fichier d'ailleurs qu'il a ouvert sur ce PC, et qui survit à sa fermeture.
//! Sans elle, rien ne dirait plus d'où vient la copie, ni si l'utilisateur y a travaillé.

use serde::{Deserialize, Serialize};

use super::{LieuDistant, Original};

/// Le contenu d'une copie, et l'état de son fichier quand il a été lu.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Empreinte {
    /// SHA-256, en hexadécimal.
    pub contenu: String,
    pub taille: u64,
    /// Dernière modification, en unités de 100 ns de Windows.
    pub modifie: u64,
}

/// L'original, tel qu'on l'a lu.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lu {
    pub taille: u64,
    pub modifie: Option<i64>,
}

/// Celle des fiches qu'écrit ce Récif. À augmenter si un ancien Récif, qui lirait la nouvelle, pouvait se tromper sur ce qu'elle dit ; un
/// champ de plus porte seulement `#[serde(default)]`, et les anciennes fiches se lisent encore.
const VERSION: u32 = 1;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fiche {
    version: u32,
    /// Le vrai fichier, aucun lien suivi : c'est lui qui se remplacera.
    pub lieu: LieuDistant,
    /// Le nom de la copie sur ce PC.
    pub nom: String,
    /// `None` : la copie n'est pas encore entière, et rien n'a été ouvert.
    pub lu: Option<Lu>,
    /// Le contenu qui est aussi chez l'hôte ; `None` : on ne sait plus lequel il a, et la copie compte pour modifiée.
    pub empreinte: Option<Empreinte>,
    /// Quand elle s'est ouverte, rouverte ou renvoyée pour la dernière fois, en secondes Unix.
    pub ouverte: i64,
    /// Quand le ménage l'a effacée. La fiche reste un temps : un éditeur qui la montrait encore a pu l'enregistrer de nouveau.
    #[serde(default)]
    pub effacee: Option<i64>,
}

impl Fiche {
    /// Celle d'une copie de `lieu` qui se met en route.
    pub fn en_route(lieu: LieuDistant, nom: String, ouverte: i64) -> Self {
        Self {
            version: VERSION,
            lieu,
            nom,
            lu: None,
            empreinte: None,
            ouverte,
            effacee: None,
        }
    }

    /// Celle qu'un fichier porte ; `None` si elle ne se lit pas, ou si un Récif plus récent l'a écrite.
    pub fn lire(octets: &[u8]) -> Option<Self> {
        let fiche: Self = serde_json::from_slice(octets).ok()?;
        (fiche.version <= VERSION).then_some(fiche)
    }

    /// Ce qu'un renvoi doit retrouver là-bas pour le remplacer.
    pub fn attendu(&self) -> Option<Original> {
        let Lu { taille, modifie } = self.lu?;
        Some(Original {
            chemin: self.lieu.chemin.clone(),
            taille,
            modifie,
        })
    }

    /// Ce que l'hôte porte maintenant, et l'empreinte de la copie si c'est à coup sûr le même contenu.
    pub fn suivre(&mut self, vu: &Original, empreinte: Option<Empreinte>) {
        self.lieu.chemin = vu.chemin.clone();
        self.lu = Some(Lu {
            taille: vu.taille,
            modifie: vu.modifie,
        });
        self.empreinte = empreinte;
    }

    /// Vrai si une copie de ce contenu porte un travail que l'hôte n'a pas.
    pub fn est_modifiee(&self, copie: &Empreinte) -> bool {
        self.lu.is_some() && (self.empreinte.as_ref()).is_none_or(|e| e.contenu != copie.contenu)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::distant::{Alias, CheminDistant, Hote};

    /// Une fiche d'aujourd'hui se lira avec un champ de plus ; celle d'un Récif plus récent ne se devine pas.
    #[test]
    fn une_fiche_plus_recente_ne_se_devine_pas() {
        let lieu = LieuDistant {
            hote: Hote::Serveur(Alias::new("alpha").unwrap()),
            chemin: CheminDistant::new("/srv/notes.md").unwrap(),
        };
        let fiche = Fiche::en_route(lieu, "notes.md".into(), 17);
        let mut json = serde_json::to_value(&fiche).unwrap();
        let relue = |json: &serde_json::Value| Fiche::lire(json.to_string().as_bytes());
        json.as_object_mut().unwrap().remove("effacee");
        json["un_champ_de_demain"] = 1.into();
        assert!(relue(&json) == Some(fiche));
        json["version"] = (VERSION + 1).into();
        assert!(relue(&json).is_none());
    }
}
