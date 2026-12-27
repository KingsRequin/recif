//! La vue d'un onglet (Détails, miniatures, liste compacte) et ce que chaque dossier retient de son
//! affichage (R807 à R809), dans `etat.json`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;

use crate::chemin::{self, CleDeChemin};
use crate::groupes::{Groupement, Jour};
use crate::noms_suivis::Deplacements;
use crate::session::CheminRetenu;
use crate::tri::{Colonne, Tri};

mod taille;

pub use taille::{Crans, MINI_AU_DEPART, MINI_MAX, MINI_MIN, apres_des_crans, borner_la_mini};

/// Au-delà, le dossier ouvert il y a le plus longtemps est oublié (R809).
const DOSSIERS_MAX: usize = 500;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GenreVue {
    #[default]
    Details,
    Miniatures,
    Compacte,
    /// Celle d'une page, et d'elle seule (R1204) : aucun dossier ne la retient.
    #[serde(skip)]
    Fiches,
    /// Celle de la page Jeux : des jaquettes.
    #[serde(skip)]
    Jeux,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Vue {
    pub genre: GenreVue,
    /// La largeur voulue des miniatures, gardée dans les autres vues : 96 à 260, 132 au départ.
    pub mini: u16,
}

impl Default for Vue {
    fn default() -> Self {
        Self {
            genre: GenreVue::default(),
            mini: MINI_AU_DEPART,
        }
    }
}

/// Tout ce qu'on règle de l'affichage d'un dossier (R808).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Affichage {
    pub vue: Vue,
    pub tri: Tri,
}

impl Affichage {
    /// Le même, vu de ce jour : celui de ses groupes par date.
    pub fn vu_de(self, jour: Jour) -> Self {
        let groupe = self.tri.groupe.vu_de(jour);
        Self {
            tri: Tri { groupe, ..self.tri },
            ..self
        }
    }
}

/// L'affichage des dossiers que l'utilisateur a réglés, du plus récent au plus ancien.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VuesRetenues {
    retenues: Vec<Retenue>,
    /// Celui de tous les autres (R2810). Il ne s'écrit pas ici.
    defaut: Affichage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Retenue {
    cle: CleDeChemin,
    dossier: PathBuf,
    affichage: Affichage,
}

impl Retenue {
    fn nouvelle(dossier: PathBuf, affichage: Affichage) -> Self {
        Self {
            cle: CleDeChemin::des_composants(&dossier),
            dossier,
            affichage,
        }
    }
}

impl VuesRetenues {
    /// Le défaut a pu changer : rien de retenu ne bouge.
    pub fn poser_le_defaut(&mut self, defaut: Affichage) {
        self.defaut = defaut;
    }

    pub fn est_vide(&self) -> bool {
        self.retenues.is_empty()
    }

    fn rang(&self, dossier: &Path) -> Option<usize> {
        if self.retenues.is_empty() {
            return None;
        }
        let cle = CleDeChemin::des_composants(dossier);
        self.retenues.iter().position(|r| r.cle == cle)
    }

    /// L'affichage de ce dossier ; le défaut s'il n'a jamais été réglé.
    pub fn de(&self, dossier: &Path) -> Affichage {
        self.rang(dossier)
            .map(|rang| self.retenues[rang].affichage)
            .unwrap_or(self.defaut)
    }

    /// Vrai si l'utilisateur a réglé ce dossier.
    pub fn est_regle(&self, dossier: &Path) -> bool {
        self.rang(dossier).is_some()
    }

    /// [`Self::de`], pour un dossier qui s'ouvre : il redevient le plus récent.
    pub fn ouvrir(&mut self, dossier: &Path) -> Affichage {
        let Some(rang) = self.rang(dossier) else {
            return self.defaut;
        };
        self.retenues[..=rang].rotate_right(1);
        self.retenues[0].affichage
    }

    /// Ce dossier s'affichera ainsi, quoi que devienne le défaut, et devient le plus récent. Au défaut, celui qui
    /// n'a jamais été réglé ne l'est toujours pas ; un autre y est remis exprès, et le reste (R2890). Le jour de ses
    /// groupes ne se retient pas. Vrai si ce qui s'écrit a changé.
    pub fn retenir(&mut self, dossier: &Path, affichage: &Affichage) -> bool {
        let affichage = affichage.vu_de(Jour::default());
        let rang = self.rang(dossier);
        if rang.is_none() && affichage == self.defaut {
            return false;
        }
        if rang == Some(0) && self.retenues[0].affichage == affichage {
            return false;
        }
        let retenue = match rang {
            Some(rang) => Retenue {
                affichage,
                ..self.retenues.remove(rang)
            },
            None => Retenue::nouvelle(dossier.to_path_buf(), affichage),
        };
        self.retenues.truncate(DOSSIERS_MAX - 1);
        self.retenues.insert(0, retenue);
        true
    }

    /// La surveillance a vu des dossiers renommés ou déplacés, chaque `(ancien, nouveau)` dans l'ordre : leur
    /// affichage et celui de leurs sous-dossiers les suivent. Vrai si l'un d'eux a changé.
    pub fn chemins_deplaces(&mut self, deplacements: &[(PathBuf, PathBuf)]) -> bool {
        // Une opération peut déplacer des milliers de fichiers : seul compte un chemin retenu, ou
        // l'un de ses parents.
        let mut concernes = self.dossiers_et_parents();
        let mut change = false;
        for (ancien, nouveau) in deplacements {
            if concernes.contains(&CleDeChemin::des_composants(ancien))
                && self.suivre(|dossier| chemin::deplace(dossier, ancien, nouveau))
            {
                change = true;
                concernes = self.dossiers_et_parents();
            }
        }
        change
    }

    /// [`Self::chemins_deplaces`], pour ce que Récif vient de faire d'un bloc.
    pub fn deplaces_ensemble(&mut self, suivis: &Deplacements) -> bool {
        self.suivre(|dossier| suivis.suivre_d_un_bloc(dossier))
    }

    fn dossiers_et_parents(&self) -> HashSet<CleDeChemin> {
        (self.retenues.iter())
            .flat_map(|retenue| retenue.dossier.ancestors())
            .map(CleDeChemin::des_composants)
            .collect()
    }

    /// `ou_mene` dit où est maintenant un dossier, s'il a changé de chemin.
    fn suivre(&mut self, ou_mene: impl Fn(&Path) -> Option<PathBuf>) -> bool {
        let mut arrives = HashSet::new();
        let suivis: Vec<bool> = (self.retenues.iter_mut())
            .map(|retenue| {
                let suivi = ou_mene(&retenue.dossier);
                let a_suivi = suivi.is_some();
                if let Some(dossier) = suivi {
                    *retenue = Retenue::nouvelle(dossier, retenue.affichage);
                    arrives.insert(retenue.cle.clone());
                }
                a_suivi
            })
            .collect();
        // Un dossier arrivé à la place d'un autre garde son affichage, pas celui du parti.
        let mut suivi = suivis.into_iter();
        self.retenues
            .retain(|r| suivi.next() == Some(true) || !arrives.contains(&r.cle));
        !arrives.is_empty()
    }

    /// Les vues du champ d'un état, et le nombre d'éléments illisibles, écartés (un champ qui n'est
    /// pas une liste en vaut un). Un élément en double n'y est pas non plus, sans compter.
    pub(crate) fn lire(champ: Value) -> (Self, usize) {
        let Value::Array(elements) = champ else {
            return (Self::default(), 1);
        };
        let nombre = elements.len();
        let lisibles: Vec<Retenue> = (elements.into_iter())
            .filter_map(|element| serde_json::from_value::<Ecrite>(element).ok())
            .map(Retenue::from)
            .filter(|r| r.dossier.is_absolute())
            .collect();
        let illisibles = nombre - lisibles.len();
        let mut vus = HashSet::new();
        let lues = (lisibles.into_iter()).filter(|r| vus.insert(r.cle.clone()));
        let lues = Self {
            retenues: lues.take(DOSSIERS_MAX).collect(),
            ..Self::default()
        };
        (lues, illisibles)
    }
}

/// Un dossier dans `etat.json`.
#[derive(Serialize, Deserialize)]
struct Ecrite {
    dossier: CheminRetenu,
    #[serde(default, skip_serializing_if = "est_le_defaut")]
    genre: GenreVue,
    #[serde(
        default = "mini_au_depart",
        skip_serializing_if = "est_la_mini_de_depart"
    )]
    mini: u16,
    #[serde(default, skip_serializing_if = "est_le_defaut")]
    colonne: Colonne,
    #[serde(default, skip_serializing_if = "est_le_defaut")]
    decroissant: bool,
    #[serde(default, skip_serializing_if = "est_le_defaut")]
    groupe: GroupeEcrit,
    #[serde(default, skip_serializing_if = "est_le_defaut")]
    dossiers_melanges: bool,
}

/// Un regroupement, sans son jour.
#[derive(Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum GroupeEcrit {
    #[default]
    Aucun,
    Type,
    Date,
}

fn est_le_defaut<T: Default + PartialEq>(valeur: &T) -> bool {
    *valeur == T::default()
}

fn mini_au_depart() -> u16 {
    MINI_AU_DEPART
}

fn est_la_mini_de_depart(mini: &u16) -> bool {
    *mini == MINI_AU_DEPART
}

impl From<&Retenue> for Ecrite {
    fn from(retenue: &Retenue) -> Self {
        let Affichage { vue, tri } = retenue.affichage;
        Self {
            dossier: retenue.dossier.as_path().into(),
            genre: vue.genre,
            mini: vue.mini,
            // Un dossier n'a pas les colonnes de la corbeille ni des Récents.
            colonne: match tri.colonne.est_d_un_lieu() {
                true => Colonne::default(),
                false => tri.colonne,
            },
            decroissant: !tri.croissant,
            groupe: match tri.groupe {
                Groupement::Aucun => GroupeEcrit::Aucun,
                Groupement::Type => GroupeEcrit::Type,
                Groupement::Date(_) => GroupeEcrit::Date,
            },
            dossiers_melanges: !tri.dossiers_d_abord,
        }
    }
}

impl From<Ecrite> for Retenue {
    fn from(ecrite: Ecrite) -> Self {
        let affichage = Affichage {
            vue: Vue {
                genre: ecrite.genre,
                mini: borner_la_mini(ecrite.mini),
            },
            tri: Tri {
                par_endroit: false,
                groupe: match ecrite.groupe {
                    GroupeEcrit::Aucun => Groupement::Aucun,
                    GroupeEcrit::Type => Groupement::Type,
                    GroupeEcrit::Date => Groupement::Date(Jour::default()),
                },
                colonne: ecrite.colonne,
                croissant: !ecrite.decroissant,
                dossiers_d_abord: !ecrite.dossiers_melanges,
            },
        };
        Self::nouvelle((&ecrite.dossier).into(), affichage)
    }
}

impl Serialize for VuesRetenues {
    fn serialize<S: Serializer>(&self, sortie: S) -> Result<S::Ok, S::Error> {
        sortie.collect_seq(self.retenues.iter().map(Ecrite::from))
    }
}

#[cfg(test)]
mod tests;
