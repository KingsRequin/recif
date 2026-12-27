//! Les groupes d'une liste (R823, R824) : par type, ou par date de modification. Leur ordre est fixe,
//! quel que soit le sens du tri ; le tri range à l'intérieur de chacun.

use std::borrow::Cow;

use crate::entree::{DateLocale, Entree};
use crate::famille::famille_de;
use crate::requete::Endroit;
use crate::tri::Tri;

/// Les titres des types, dans l'ordre des familles.
const TYPES: [&str; 11] = [
    "Dossiers",
    "Images",
    "Vidéos",
    "Sons",
    "Documents",
    "Code",
    "Archives",
    "Programmes",
    "Jeux",
    "Modèles 3D",
    "Autres",
];
const DATES: [&str; 6] = [
    "Aujourd'hui",
    "Hier",
    "Cette semaine",
    "Ce mois-ci",
    "Cette année",
    "Plus ancien",
];

/// Un jour du calendrier grégorien.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Jour {
    pub annee: u16,
    pub mois: u8,
    pub jour: u8,
}

/// Comment la liste se regroupe.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Groupement {
    #[default]
    Aucun,
    Type,
    /// Par date, vue de ce jour.
    Date(Jour),
}

impl Groupement {
    /// Le même, vu de ce jour.
    pub fn vu_de(self, jour: Jour) -> Self {
        match self {
            Self::Date(_) => Self::Date(jour),
            autre => autre,
        }
    }
}

/// Un groupe de la liste : son ordre parmi les autres, et ses éléments, qui se suivent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Groupe {
    pub endroit: Endroit,
    pub ordre: u8,
    pub debut: usize,
    pub nombre: usize,
    /// Son titre se montre au-dessus de lui.
    pub entete: bool,
}

impl Groupe {
    /// Son titre, quand la liste se regroupe selon `g` : son étage, puis son groupe à l'intérieur.
    pub fn titre(&self, g: Groupement) -> Cow<'static, str> {
        match (titre_de_l_etage(self.endroit), titre(g, self.ordre)) {
            (None, groupe) => groupe.into(),
            (Some(etage), "") => etage.into(),
            (Some(etage), groupe) => format!("{etage} · {groupe}").into(),
        }
    }
}

impl Jour {
    pub fn de(date: &DateLocale) -> Self {
        Self {
            annee: date.annee,
            mois: date.mois,
            jour: date.jour,
        }
    }

    /// Les jours écoulés depuis le 1er janvier 1970.
    pub fn numero(self) -> i64 {
        // L'année commence en mars : le 29 février en est le dernier jour.
        let (annee, mois) = (i64::from(self.annee), i64::from(self.mois));
        let annee = if mois > 2 { annee } else { annee - 1 };
        let bissextiles = annee.div_euclid(4) - annee.div_euclid(100) + annee.div_euclid(400);
        let avant_le_mois = (153 * ((mois + 9) % 12) + 2) / 5;
        365 * annee + bissextiles + avant_le_mois + i64::from(self.jour) - 719_469
    }

    /// Le lundi de sa semaine.
    fn lundi(self) -> i64 {
        // Le 1er janvier 1970 était un jeudi.
        self.numero() - (self.numero() + 3).rem_euclid(7)
    }
}

/// L'étage et le groupe de `e`, dans l'ordre où ils se suivent ; les mêmes pour tous si `tri` ne
/// sépare rien.
pub(crate) fn etage_et_groupe(e: &Entree, tri: &Tri) -> (Endroit, u8) {
    let endroit = match tri.par_endroit {
        true => e.endroit,
        false => Endroit::default(),
    };
    (endroit, groupe_de(e, tri.groupe))
}

/// L'ordre du groupe de `e` ; 0 pour tous sans regroupement.
fn groupe_de(e: &Entree, g: Groupement) -> u8 {
    match g {
        Groupement::Aucun => 0,
        Groupement::Type => famille_de(&e.nom_affiche(), e.est_dossier) as u8,
        Groupement::Date(aujourd_hui) => anciennete(Jour::de(e.jour_du_groupe()), aujourd_hui),
    }
}

/// Le rang dans [`DATES`] d'une date vue d'`aujourd_hui`.
fn anciennete(date: Jour, aujourd_hui: Jour) -> u8 {
    let (numero, ici) = (date.numero(), aujourd_hui.numero());
    if numero >= ici {
        0
    } else if numero == ici - 1 {
        1
    } else if numero >= aujourd_hui.lundi() {
        2
    } else if (date.annee, date.mois) == (aujourd_hui.annee, aujourd_hui.mois) {
        3
    } else if date.annee == aujourd_hui.annee {
        4
    } else {
        5
    }
}

/// Le titre d'un étage ; aucun pour celui qui se montre en premier.
fn titre_de_l_etage(endroit: Endroit) -> Option<&'static str> {
    match endroit {
        Endroit::Dossier | Endroit::Courant => None,
        Endroit::SousDossiers => Some("Dans les sous-dossiers"),
        Endroit::Technique => Some("Windows, programmes et dossiers techniques"),
    }
}

/// Le titre du groupe de cet ordre.
fn titre(g: Groupement, ordre: u8) -> &'static str {
    let titres: &[&str] = match g {
        Groupement::Aucun => &[],
        Groupement::Type => &TYPES,
        Groupement::Date(_) => &DATES,
    };
    titres.get(usize::from(ordre)).copied().unwrap_or_default()
}

/// Les groupes d'`entrees`, triées selon `tri` ; aucun sans étages ni regroupement. Sans regroupement,
/// le premier étage n'a pas d'en-tête : rien ne descend quand un autre arrive.
pub fn groupes(entrees: &[Entree], tri: &Tri) -> Vec<Groupe> {
    let regroupee = tri.groupe != Groupement::Aucun;
    let mut groupes = Vec::new();
    if !regroupee && !tri.par_endroit {
        return groupes;
    }
    let mut debut = 0;
    while let Some(premiere) = entrees.get(debut) {
        let cle = etage_et_groupe(premiere, tri);
        let nombre = entrees[debut..].partition_point(|e| etage_et_groupe(e, tri) <= cle);
        // Un au moins : des entrées mal triées ne font pas tourner en rond.
        let nombre = nombre.max(1);
        let (endroit, ordre) = cle;
        groupes.push(Groupe {
            endroit,
            ordre,
            debut,
            nombre,
            entete: regroupee || titre_de_l_etage(endroit).is_some(),
        });
        debut += nombre;
    }
    groupes
}

#[cfg(test)]
mod tests;
