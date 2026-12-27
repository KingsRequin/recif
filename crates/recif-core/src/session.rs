//! La session retenue dans `etat.json` : les fenêtres, leur place, leurs panneaux et le dossier ou la
//! page de chaque onglet (R626, R1203). Ni tri, ni historique, ni choix.
//!
//! Elle est lue à part ([`lire`]) : illisible, elle vaut « aucune session », et le reste de l'état
//! tient (R631). Rien ici ne touche au disque : un dossier absent garde son onglet.

use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::chemin::meme_chemin;
use crate::disposition::Arrangement;
use crate::distant::LieuDistant;
use crate::noms_suivis::Deplacements;
use crate::pages::IdPage;
use crate::place::PlaceRetenue;

/// Au-delà, les plus anciennes fenêtres de la session sont oubliées (R635).
pub const FENETRES_EN_ATTENTE: usize = 8;
/// Au-delà, une rangée perd ses premiers onglets, jamais celui qui se montre : un fichier abîmé ou
/// démesuré ne retarde pas la fenêtre.
const ONGLETS_MAX: usize = 200;

/// Des fenêtres, dans l'ordre où elles se rouvrent.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub fenetres: Vec<FenetreRetenue>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FenetreRetenue {
    pub place: Option<PlaceRetenue>,
    /// Le second panneau est ouvert ; refermé, il garde sa rangée.
    pub double: bool,
    pub second_actif: bool,
    /// L'arrangement demandé par Ctrl+F10.
    pub force: Option<Arrangement>,
    /// Le premier panneau, puis le second.
    pub rangees: Vec<RangeeRetenue>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "RangeeEcrite")]
pub struct RangeeRetenue {
    pub onglets: Vec<OngletRetenu>,
    /// Le rang de l'onglet qui se montre.
    pub actif: usize,
}

/// Une rangée telle que le fichier la donne : un onglet d'une forme inconnue, venu d'une version suivante, s'y perd seul (R3118).
#[derive(Default, Deserialize)]
#[serde(default)]
struct RangeeEcrite {
    onglets: Vec<OngletEcrit>,
    actif: usize,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum OngletEcrit {
    Connu(OngletRetenu),
    Inconnu(IgnoredAny),
}

impl From<RangeeEcrite> for RangeeRetenue {
    /// `actif` suit son onglet.
    fn from(ecrite: RangeeEcrite) -> Self {
        let connu = |onglet| match onglet {
            OngletEcrit::Connu(onglet) => Some(onglet),
            OngletEcrit::Inconnu(_) => None,
        };
        let avant = ecrite.onglets.iter().take(ecrite.actif);
        let perdus = avant.filter(|onglet| matches!(onglet, OngletEcrit::Inconnu(_)));
        Self {
            actif: ecrite.actif - perdus.count(),
            onglets: ecrite.onglets.into_iter().filter_map(connu).collect(),
        }
    }
}

/// Ce que montre un onglet : la page s'écrit `{ "page": … }`, un lieu distant `{ "ailleurs": … }`, un dossier comme avant
/// les pages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum OngletRetenu {
    Page { page: IdPage },
    Ailleurs { ailleurs: LieuDistant },
    Dossier(CheminRetenu),
}

impl From<&Path> for OngletRetenu {
    fn from(dossier: &Path) -> Self {
        Self::Dossier(dossier.into())
    }
}

impl OngletRetenu {
    /// `None` pour une page et un lieu distant.
    pub fn dossier(&self) -> Option<PathBuf> {
        match self {
            Self::Page { .. } | Self::Ailleurs { .. } => None,
            Self::Dossier(chemin) => Some(chemin.into()),
        }
    }

    fn est_le_meme(&self, autre: &Self) -> bool {
        let dossiers = self.dossier().zip(autre.dossier());
        self == autre || dossiers.is_some_and(|(a, b)| meme_chemin(a, b))
    }
}

/// Un chemin tel qu'il s'écrit en JSON : son texte, ou ses unités UTF-16 s'il n'est pas de
/// l'Unicode valide.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CheminRetenu {
    Texte(String),
    Unites(Vec<u16>),
}

impl From<&Path> for CheminRetenu {
    fn from(chemin: &Path) -> Self {
        match chemin.to_str() {
            Some(texte) => Self::Texte(texte.to_owned()),
            None => Self::Unites(chemin.as_os_str().encode_wide().collect()),
        }
    }
}

impl From<&CheminRetenu> for PathBuf {
    fn from(retenu: &CheminRetenu) -> Self {
        match retenu {
            CheminRetenu::Texte(texte) => texte.into(),
            CheminRetenu::Unites(unites) => OsString::from_wide(unites).into(),
        }
    }
}

impl RangeeRetenue {
    /// Sans les chemins relatifs, qui ne disent aucun dossier ; `actif` suit son onglet.
    fn nettoyer(mut self) -> Self {
        let montre = self.actif;
        let mut rang = 0;
        self.onglets.retain(|onglet| {
            // Ce qui remplace une page disparue, seul l'onglet le sait ; un lieu distant, il le garde (R2223).
            let garde = onglet.dossier().is_none_or(|dossier| dossier.is_absolute());
            if !garde && rang < montre {
                self.actif -= 1;
            }
            rang += 1;
            garde
        });
        self.actif = self.actif.min(self.onglets.len().saturating_sub(1));
        let premier = (self.onglets.len().saturating_sub(ONGLETS_MAX)).min(self.actif);
        self.onglets.drain(..premier);
        self.onglets.truncate(ONGLETS_MAX);
        self.actif -= premier;
        self
    }

    fn a_les_memes_onglets(&self, autre: &Self) -> bool {
        let mut paires = self.onglets.iter().zip(&autre.onglets);
        self.onglets.len() == autre.onglets.len() && paires.all(|(a, b)| a.est_le_meme(b))
    }
}

impl FenetreRetenue {
    /// `None` si aucun onglet n'y reste.
    fn nettoyer(mut self) -> Option<Self> {
        self.rangees.truncate(2);
        self.rangees = (self.rangees.into_iter())
            .map(RangeeRetenue::nettoyer)
            .filter(|rangee| !rangee.onglets.is_empty())
            .collect();
        self.double &= self.rangees.len() == 2;
        self.second_actif &= self.double;
        (!self.rangees.is_empty()).then_some(self)
    }

    /// Les mêmes panneaux et les mêmes onglets, où que soit la fenêtre et quoi qu'elle montre.
    fn double_de(&self, autre: &Self) -> bool {
        self.double == autre.double
            && self.rangees.len() == autre.rangees.len()
            && (self.rangees.iter().zip(&autre.rangees)).all(|(a, b)| a.a_les_memes_onglets(b))
    }
}

impl Session {
    pub fn est_vide(&self) -> bool {
        self.fenetres.is_empty()
    }

    /// Ce qui peut se rouvrir : ni onglet sans dossier, ni panneau ou fenêtre vide, ni double (le
    /// plus récent reste), et les [`FENETRES_EN_ATTENTE`] dernières fenêtres (R635).
    pub fn nettoyer(self) -> Self {
        let mut gardees: Vec<FenetreRetenue> = Vec::new();
        for fenetre in self.fenetres.into_iter().rev() {
            if gardees.len() == FENETRES_EN_ATTENTE {
                break;
            }
            if let Some(fenetre) = fenetre.nettoyer()
                && !gardees.iter().any(|gardee| gardee.double_de(&fenetre))
            {
                gardees.push(fenetre);
            }
        }
        gardees.reverse();
        Self { fenetres: gardees }
    }

    /// Récif a renommé ou déplacé des éléments : chaque onglet suit, comme ceux des fenêtres ouvertes.
    /// Vrai si l'un d'eux a changé.
    pub fn chemins_deplaces(&mut self, suivis: &Deplacements) -> bool {
        let mut change = false;
        let rangees = self.fenetres.iter_mut().flat_map(|f| &mut f.rangees);
        for onglet in rangees.flat_map(|r| &mut r.onglets) {
            if let Some(dossier) = onglet.dossier()
                && let Some(suivi) = suivis.suivre_d_un_bloc(&dossier)
            {
                *onglet = suivi.as_path().into();
                change = true;
            }
        }
        change
    }
}

/// La session du champ d'un état, nettoyée ; `None` si elle est vide.
pub(crate) fn lire(champ: Value) -> serde_json::Result<Option<Session>> {
    let session = serde_json::from_value::<Session>(champ)?.nettoyer();
    Ok(Some(session).filter(|session| !session.est_vide()))
}

#[cfg(test)]
mod tests;
