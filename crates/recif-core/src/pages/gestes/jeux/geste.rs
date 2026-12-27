//! Ce qu'un geste sur la page Jeux retient : ce qu'il a fait, et la page d'avant et d'après.

use std::collections::HashMap;

use super::super::PasFait;
use crate::annulation::{Article, Libelle};
use crate::chemin::CleDeChemin;
use crate::citation::citer;
use crate::format::{accorder, elements};
use crate::pages::jeux::{CleDeJeu, OrdreDesFiches};
use crate::pages::{Element, Page};

/// Un geste fait sur la page Jeux.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GesteDeJeux {
    pub(super) quoi: Quoi,
    pub(super) avant: Etat,
    pub(super) apres: Etat,
    /// Les éléments qu'il a gardés sous une autre identité : celle d'avant, celle d'après.
    pub(super) remplaces: Vec<(Identite, Identite)>,
    /// Au clavier seulement.
    pub(in crate::pages::gestes) pas: Option<PasFait>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Quoi {
    Ajout(usize),
    /// Combien se masquent, et combien, ajoutés à la main, quittent la page.
    Ecart {
        masques: usize,
        retires: usize,
    },
    Retour(usize),
    Nom(String),
    Ordre,
    Tri,
    Programme(String),
    Sauvegardes(String),
    Image(String),
}

/// La page Jeux à un moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Etat {
    pub elements: Vec<Element>,
    pub ordre: OrdreDesFiches,
}

impl Etat {
    pub fn de(page: &Page) -> Self {
        Self {
            elements: page.elements.clone(),
            ordre: page.ordre,
        }
    }

    pub fn par_identite(&self) -> HashMap<Identite, &Element> {
        let elements = self.elements.iter();
        elements.map(|e| (Identite::de(e), e)).collect()
    }
}

/// Ce qui distingue un élément de la page Jeux d'un autre.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(in crate::pages) enum Identite {
    Ajoute(CleDeChemin),
    Trouve(CleDeJeu),
}

impl Identite {
    pub fn de(element: &Element) -> Self {
        match &element.jeu.trouve {
            Some(jeu) => Self::Trouve(jeu.clone()),
            None => Self::Ajoute(element.cle()),
        }
    }
}

impl GesteDeJeux {
    /// Combien de jeux se sont masqués, et combien ont quitté la page.
    pub fn ecartes(&self) -> (usize, usize) {
        match self.quoi {
            Quoi::Ecart { masques, retires } => (masques, retires),
            _ => (0, 0),
        }
    }

    /// Combien de jeux masqués se montrent de nouveau.
    pub fn revenus(&self) -> usize {
        match self.quoi {
            Quoi::Retour(combien) => combien,
            _ => 0,
        }
    }

    /// Combien d'éléments sont arrivés sur la page.
    pub fn arrives(&self) -> usize {
        match self.quoi {
            Quoi::Ajout(combien) => combien,
            _ => 0,
        }
    }

    pub(in crate::pages::gestes) fn libelle(&self) -> Libelle {
        let jeux = |n: usize| format!("{n} {}", accorder(n as u64, "jeu", "jeux"));
        let (article, nom) = match &self.quoi {
            Quoi::Ajout(n) => (
                Article::Elide,
                format!("ajout de {} à une page", elements(*n)),
            ),
            Quoi::Ecart {
                masques: 0,
                retires,
            } => (
                Article::Le,
                format!("retrait de {} de la page", elements(*retires)),
            ),
            Quoi::Ecart { masques, retires } => (
                Article::Le,
                format!("masquage de {}", jeux(masques + retires)),
            ),
            Quoi::Retour(n) => {
                let masques = accorder(*n as u64, "masqué", "masqués");
                (Article::Le, format!("retour de {} {masques}", jeux(*n)))
            }
            Quoi::Nom(jeu) => (
                Article::Le,
                format!("nouveau nom de {} sur la page", citer(jeu)),
            ),
            Quoi::Ordre => (Article::Le, "nouvel ordre de la page".to_owned()),
            Quoi::Tri => (Article::Le, "tri de la page".to_owned()),
            Quoi::Programme(jeu) => (Article::Le, format!("choix du programme de {}", citer(jeu))),
            Quoi::Sauvegardes(jeu) => (
                Article::Le,
                format!("choix du dossier des sauvegardes de {}", citer(jeu)),
            ),
            Quoi::Image(jeu) => (Article::Le, format!("choix de l'image de {}", citer(jeu))),
        };
        Libelle { article, nom }
    }
}
