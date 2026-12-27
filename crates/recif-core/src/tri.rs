//! Tri des entrées : ordre naturel des noms et tri par colonne.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::entree::Entree;
use crate::famille::nom_de_type;
use crate::groupes::{Groupement, etage_et_groupe};
use crate::requete::Endroit;

mod naturel;

pub use naturel::comparer_naturel;
use naturel::{CleNaturelle, comparer_cles};

/// Colonne de tri.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Colonne {
    #[default]
    Nom,
    Modifie,
    Type,
    Taille,
    /// Où est un élément des Récents, ou d'où vient un élément de la corbeille. Eux seuls ont cette colonne et
    /// les suivantes : aucun dossier ne les retient.
    #[serde(skip)]
    Origine,
    /// Quand un élément de la corbeille a été jeté.
    #[serde(skip)]
    Supprime,
    /// Quand un élément des Récents a servi.
    #[serde(skip)]
    Ouvert,
}

impl Colonne {
    /// Vrai si seuls la corbeille ou les Récents se trient ainsi.
    pub fn est_d_un_lieu(self) -> bool {
        matches!(self, Self::Origine | Self::Supprime | Self::Ouvert)
    }
}

/// Réglage du tri de la liste.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tri {
    /// Les étages d'une recherche se suivent (R1002), avant tout le reste ; `groupe` range l'intérieur
    /// de chacun.
    pub par_endroit: bool,
    /// Le groupe passe avant la colonne, toujours dans le même ordre (R824).
    pub groupe: Groupement,
    pub colonne: Colonne,
    pub croissant: bool,
    pub dossiers_d_abord: bool,
}

impl Default for Tri {
    fn default() -> Self {
        Self {
            par_endroit: false,
            groupe: Groupement::Aucun,
            colonne: Colonne::Nom,
            croissant: true,
            dossiers_d_abord: true,
        }
    }
}

impl Tri {
    /// Ce tri après un clic sur `colonne` : la colonne déjà triée change de sens, une autre part du
    /// croissant.
    pub fn par(self, colonne: Colonne) -> Self {
        Self {
            colonne,
            croissant: self.colonne != colonne || !self.croissant,
            ..self
        }
    }
}

/// Nom de type servant de clé de tri : « Fichier XYZ » pour une extension inconnue,
/// « Fichier » sans extension.
fn cle_de_type(e: &Entree) -> Cow<'static, str> {
    let nom = e.nom_affiche();
    if let Some(type_) = nom_de_type(&nom, e.est_dossier) {
        return Cow::Borrowed(type_);
    }
    match nom.rsplit_once('.') {
        Some((_, extension)) if !extension.is_empty() => {
            Cow::Owned(format!("Fichier {}", extension.to_uppercase()))
        }
        _ => Cow::Borrowed("Fichier"),
    }
}

fn comparer_colonne(colonne: Colonne, a: &Entree, b: &Entree) -> Ordering {
    match colonne {
        Colonne::Nom => comparer_naturel(&a.nom_affiche(), &b.nom_affiche()),
        Colonne::Modifie => a.modifie_ms.cmp(&b.modifie_ms),
        Colonne::Type => comparer_naturel(&cle_de_type(a), &cle_de_type(b)),
        // Un dossier sans taille connue compte pour 0.
        Colonne::Taille => a.taille.cmp(&b.taille),
        Colonne::Origine => comparer_origines(a, b),
        Colonne::Supprime => {
            let quand = |e: &Entree| e.jete.as_ref().map(|jete| jete.supprime_ms);
            quand(a).cmp(&quand(b))
        }
        Colonne::Ouvert => {
            let depuis = |e: &Entree| e.recent.as_ref().map(|recent| recent.depuis);
            depuis(b).cmp(&depuis(a))
        }
    }
}

fn comparer_origines(a: &Entree, b: &Entree) -> Ordering {
    match (a.emplacement(), b.emplacement()) {
        (Some(a), Some(b)) => comparer_naturel(&a.to_string_lossy(), &b.to_string_lossy()),
        (a, b) => a.is_some().cmp(&b.is_some()),
    }
}

/// L'ordre de deux entrées selon `tri`. Leur étage d'abord, puis leur groupe ; les dossiers restent en tête de leur
/// groupe quand `dossiers_d_abord` est vrai ; décroissant inverse la colonne. À valeur égale de la
/// colonne, le nom en ordre naturel départage, toujours en croissant : seule la colonne Nom inverse
/// les noms. À noms égaux (une vue à plat, la corbeille), le sous-dossier ou le dossier d'origine.
pub fn comparer(a: &Entree, b: &Entree, tri: &Tri) -> Ordering {
    let groupes = etage_et_groupe(a, tri).cmp(&etage_et_groupe(b, tri));
    if groupes != Ordering::Equal {
        return groupes;
    }
    if tri.dossiers_d_abord && a.est_dossier != b.est_dossier {
        return b.est_dossier.cmp(&a.est_dossier);
    }
    let colonne = comparer_colonne(tri.colonne, a, b);
    let colonne = if tri.croissant {
        colonne
    } else {
        colonne.reverse()
    };
    colonne
        .then_with(|| comparer_naturel(&a.nom_affiche(), &b.nom_affiche()))
        .then_with(|| comparer_sous_dossiers(a, b))
}

/// Deux fichiers du même nom d'une vue à plat : leurs sous-dossiers, toujours en croissant.
fn comparer_sous_dossiers(a: &Entree, b: &Entree) -> Ordering {
    let chemin = |e: &Entree| (e.sous_dossier()).map(|sous| sous.to_string_lossy().into_owned());
    match (chemin(a), chemin(b)) {
        (Some(a), Some(b)) => comparer_naturel(&a, &b),
        (None, None) => comparer_origines(a, b),
        (a, b) => a.is_some().cmp(&b.is_some()),
    }
}

/// Les clés de tri d'une entrée, calculées une fois : son étage et son groupe, son nom, et le texte
/// de la colonne quand c'en est un autre : le type, ou l'origine (`None` sans).
struct Cles<'a> {
    groupe: (Endroit, u8),
    nom: CleNaturelle<'a>,
    texte: Option<CleNaturelle<'a>>,
}

impl<'a> Cles<'a> {
    fn de(e: &'a Entree, tri: &Tri) -> Self {
        let texte = match tri.colonne {
            Colonne::Type => Some(cle_de_type(e)),
            Colonne::Origine => e.emplacement().map(Path::to_string_lossy),
            _ => None,
        };
        Self {
            groupe: etage_et_groupe(e, tri),
            nom: CleNaturelle::new(e.nom_affiche()),
            texte: texte.map(CleNaturelle::new),
        }
    }
}

/// [`comparer`], avec les clés déjà calculées.
fn comparer_avec_cles(a: (&Entree, &Cles), b: (&Entree, &Cles), tri: &Tri) -> Ordering {
    let ((ea, ca), (eb, cb)) = (a, b);
    if ca.groupe != cb.groupe {
        return ca.groupe.cmp(&cb.groupe);
    }
    if tri.dossiers_d_abord && ea.est_dossier != eb.est_dossier {
        return eb.est_dossier.cmp(&ea.est_dossier);
    }
    let colonne = match (tri.colonne, &ca.texte, &cb.texte) {
        (Colonne::Nom, _, _) => comparer_cles(&ca.nom, &cb.nom),
        (Colonne::Type | Colonne::Origine, Some(ta), Some(tb)) => comparer_cles(ta, tb),
        (colonne, _, _) => comparer_colonne(colonne, ea, eb),
    };
    let colonne = if tri.croissant {
        colonne
    } else {
        colonne.reverse()
    };
    colonne
        .then_with(|| comparer_cles(&ca.nom, &cb.nom))
        .then_with(|| comparer_sous_dossiers(ea, eb))
}

/// Trie en place (tri stable), dans l'ordre de [`comparer`]. Les noms, les types et les origines sont
/// découpés et repliés une fois par entrée, pas à chaque comparaison : 10 000 fichiers se
/// trient sur le fil de l'interface. Une liste déjà rangée ne coûte qu'un parcours.
pub fn trier(entrees: &mut [Entree], tri: &Tri) {
    if entrees.is_sorted_by(|a, b| comparer(a, b, tri) != Ordering::Greater) {
        return;
    }
    let ordre: Vec<usize> = {
        let cles: Vec<Cles> = entrees.iter().map(|e| Cles::de(e, tri)).collect();
        let mut ordre: Vec<usize> = (0..entrees.len()).collect();
        ordre.sort_by(|&i, &j| {
            comparer_avec_cles((&entrees[i], &cles[i]), (&entrees[j], &cles[j]), tri)
        });
        ordre
    };
    let triees: Vec<Entree> = ordre
        .into_iter()
        .map(|i| std::mem::take(&mut entrees[i]))
        .collect();
    for (place, entree) in entrees.iter_mut().zip(triees) {
        *place = entree;
    }
}

/// Range dans `liste`, déjà triée selon `tri`, un `lot` trié lui aussi : la liste reste triée,
/// en un seul passage (un dossier lu par lots ne se retrie pas en entier à chaque lot). À
/// égalité, ce qui était déjà dans la liste passe d'abord. Un petit lot ne se compare qu'à peu
/// d'éléments d'une longue liste.
pub fn fusionner(liste: &mut Vec<Entree>, lot: Vec<Entree>, tri: &Tri) {
    if liste.is_empty() {
        *liste = lot;
        return;
    }
    let mut rang = 0;
    let rangs: Vec<usize> = lot
        .iter()
        .map(|entree| {
            rang += place_dans(&liste[rang..], entree, tri);
            rang
        })
        .collect();
    let ancienne = std::mem::take(liste);
    liste.reserve(ancienne.len() + lot.len());
    let mut ancienne = ancienne.into_iter();
    let mut pris = 0;
    for (entree, rang) in lot.into_iter().zip(rangs) {
        liste.extend(ancienne.by_ref().take(rang - pris));
        pris = rang;
        liste.push(entree);
    }
    liste.extend(ancienne);
}

/// Combien d'éléments de `liste`, triée, passent avant `entree` ou à égalité avec elle : cherché de
/// plus en plus loin, puis par moitiés.
fn place_dans(liste: &[Entree], entree: &Entree, tri: &Tri) -> usize {
    let passe = |e: &Entree| comparer(e, entree, tri) != Ordering::Greater;
    let mut debut = 0;
    let mut pas = 1;
    while let Some(e) = liste.get(debut + pas - 1) {
        if !passe(e) {
            break;
        }
        debut += pas;
        pas *= 2;
    }
    let fin = liste.len().min(debut + pas - 1);
    debut + liste[debut..fin].partition_point(passe)
}

#[cfg(test)]
mod regles;
#[cfg(test)]
mod tests;
