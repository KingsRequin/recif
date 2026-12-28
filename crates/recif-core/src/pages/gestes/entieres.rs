//! Créer, retoucher et supprimer une page entière. Ce qu'elle réunit ne bouge jamais du disque (R1201).

use super::super::{Couleur, Element, IdPage, Page, Pages, Picto, nom_de_page};
use crate::chemin::CleDeChemin;
use crate::citation::citer;

/// La longueur, en caractères, du plus long nom qui se donne à une page.
pub const NOM_DE_PAGE_MAX: usize = 60;

/// Ce que l'utilisateur choisit d'une page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Apparence {
    pub nom: String,
    pub picto: Picto,
    pub couleur: Couleur,
}

impl From<&Page> for Apparence {
    fn from(page: &Page) -> Self {
        Self {
            nom: page.nom.clone(),
            picto: page.picto,
            couleur: page.couleur,
        }
    }
}

/// Pourquoi un nom ne va pas à une page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NomRefuse {
    Vide,
    TropLong,
    /// Par une page qui s'écrit ainsi.
    DejaPris(String),
}

impl NomRefuse {
    pub fn texte(&self) -> String {
        match self {
            Self::Vide => "Donnez un nom à la page.".to_owned(),
            Self::TropLong => {
                format!("Ce nom est trop long : {NOM_DE_PAGE_MAX} caractères au plus.")
            }
            Self::DejaPris(nom) => format!("La page {} existe déjà.", citer(nom)),
        }
    }
}

/// La page que [`Pages::fonder`] a créée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Creation {
    pub(super) page: IdPage,
    pub(super) nom: String,
    /// Ce qu'elle a reçu en naissant.
    pub(super) elements: Vec<CleDeChemin>,
}

impl Creation {
    pub fn page(&self) -> &IdPage {
        &self.page
    }
}

/// Ce que [`Pages::retoucher`] a changé.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Modification {
    pub(super) page: IdPage,
    pub(super) avant: Apparence,
}

/// La page que [`Pages::effacer`] a supprimée, et son rang.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suppression {
    pub(super) rang: usize,
    pub(super) page: Page,
}

impl Pages {
    /// La page, autre que `soi`, qui a ce nom, sans regarder la casse.
    fn prise_par(&self, nom: &str, soi: Option<&IdPage>) -> Option<&Page> {
        let minuscules = nom.to_lowercase();
        let mut autres = self.pages.iter().filter(|page| Some(&page.id) != soi);
        autres.find(|page| page.nom.to_lowercase() == minuscules)
    }

    /// Le nom que Ctrl+Z rend à la page `soi`, suivi d'un numéro si une autre l'a pris depuis.
    pub(super) fn nom_libre(&self, nom: String, soi: &IdPage) -> String {
        let libre = |nom: &String| self.prise_par(nom, Some(soi)).is_none();
        if libre(&nom) {
            return nom;
        }
        let mut numerotes = (2..).map(|n: usize| format!("{nom} ({n})"));
        numerotes.find(libre).unwrap_or_default()
    }

    /// `voulue`, son nom sans caractère de contrôle ni espace autour, si une page peut le prendre. Celui de
    /// `soi`, qui le garde, convient toujours.
    fn accepter(&self, voulue: &Apparence, soi: Option<&IdPage>) -> Result<Apparence, NomRefuse> {
        let nom: String = voulue.nom.chars().filter(|c| !c.is_control()).collect();
        let nom = nom_de_page(&nom).ok_or(NomRefuse::Vide)?.to_owned();
        let garde = (soi.and_then(|id| self.page(id))).is_some_and(|page| page.nom == nom);
        if !garde {
            if nom.chars().count() > NOM_DE_PAGE_MAX {
                return Err(NomRefuse::TropLong);
            }
            if let Some(prise) = self.prise_par(&nom, soi) {
                return Err(NomRefuse::DejaPris(prise.nom.clone()));
            }
        }
        Ok(Apparence {
            nom,
            ..voulue.clone()
        })
    }

    /// Une page de plus, la dernière, avec ces éléments.
    pub fn fonder(
        &mut self,
        voulue: &Apparence,
        elements: impl IntoIterator<Item = Element>,
    ) -> Result<Creation, NomRefuse> {
        let Apparence {
            nom,
            picto,
            couleur,
        } = self.accepter(voulue, None)?;
        let page = (self.creer(&nom, picto, couleur)).ok_or(NomRefuse::Vide)?;
        let ajout = self.ajouter(&page, elements);
        Ok(Creation {
            page,
            nom,
            elements: ajout.map(|ajout| ajout.arrives).unwrap_or_default(),
        })
    }

    /// Un autre nom, un autre pictogramme, une autre couleur, pour Projets et Jeux aussi. `None` si rien ne
    /// change, ou si la page n'existe plus.
    pub fn retoucher(
        &mut self,
        id: &IdPage,
        voulue: &Apparence,
    ) -> Result<Option<Modification>, NomRefuse> {
        let voulue = self.accepter(voulue, Some(id))?;
        let avant = self.page(id).map(Apparence::from);
        let Some(avant) = avant.filter(|avant| *avant != voulue) else {
            return Ok(None);
        };
        self.modifier(id, &voulue.nom, voulue.picto, voulue.couleur);
        Ok(Some(Modification {
            page: id.clone(),
            avant,
        }))
    }

    /// Retire et rend la page sans retenir sa place.
    pub fn supprimer(&mut self, id: &IdPage) -> Option<Page> {
        self.effacer(id).map(|suppression| suppression.page)
    }

    /// Supprime la page sans toucher aux fichiers et garde sa place pour l'annulation.
    pub fn effacer(&mut self, id: &IdPage) -> Option<Suppression> {
        let rang = self.pages.iter().position(|page| page.id == *id)?;
        let page = self.pages.remove(rang);
        Some(Suppression { rang, page })
    }
}
