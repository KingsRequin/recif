//! Le sujet de l'aperçu : ce que la sélection de l'onglet montré donne à voir (R262).

use std::cmp::Reverse;
use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};

use super::genre::{Genre, genre_de};
use crate::distant::EntreeDistante;
use crate::entree::{DateLocale, Entree, Provenance};
use crate::famille::{Famille, famille_de};
use crate::selection::Selection;

/// Combien de vignettes montre le résumé de plusieurs éléments (R284).
const PREMIERS_MAX: usize = 9;

/// Un élément choisi, avec ce que la liste en sait déjà.
#[derive(Clone, PartialEq, Eq)]
pub struct Element {
    pub chemin: PathBuf,
    /// Le nom tel que Windows le donne, unités isolées comprises.
    pub nom: OsString,
    pub est_dossier: bool,
    pub taille: u64,
    /// La date montrée, à la minute.
    pub modifie: DateLocale,
    /// La date de modification exacte, en millisecondes Unix : jamais montrée, elle fait voir
    /// un fichier réécrit à la même taille dans la même minute (R307).
    pub modifie_ms: i64,
    pub famille: Famille,
    /// D'un élément de la corbeille : `chemin` est alors celui de son contenu, et sa date est inconnue.
    pub jete: Option<Box<Provenance>>,
    /// Faux pour un élément d'une page que son disque n'a pas dit présent, et pour un élément distant : rien ne le lit.
    pub present: bool,
    /// D'un élément distant, ce que son hôte en dit ; `chemin` est alors vide.
    pub ailleurs: Option<Box<EntreeDistante>>,
}

/// Plusieurs éléments choisis : tout se calcule sans lecture, depuis la liste (R284).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plusieurs {
    pub nombre: usize,
    /// La taille de leurs fichiers et de leurs dossiers mesurés, si elle est connue (celle de
    /// `Selection::bilan`).
    pub taille: Option<u64>,
    /// Combien de leurs dossiers cette taille compte.
    pub dossiers_mesures: usize,
    /// Le compte par famille, du plus nombreux au moins nombreux (à égalité, dans l'ordre fixe
    /// des familles, celui de [`Famille`], R316).
    pub familles: Vec<(Famille, usize)>,
    /// Les 9 premiers, dans l'ordre de la liste.
    pub premiers: Vec<Element>,
}

/// Ce que l'aperçu montre.
#[derive(Debug, Clone, PartialEq)]
pub enum Sujet {
    Rien,
    Fichier {
        element: Element,
        genre: Genre,
    },
    Dossier(Element),
    Plusieurs(Plusieurs),
    /// Un élément seul qui n'est pas là, et ce qui s'en dit (vide tant qu'on ne sait rien) : rien ne se lit.
    Absent {
        element: Element,
        etat: &'static str,
    },
}

impl Sujet {
    /// Le même, où rien ne lit les éléments absents : `absent` dit l'état de ceux qui le sont.
    pub fn sans_lire_les_absents(self, absent: impl Fn(&Path) -> Option<&'static str>) -> Self {
        let seul = match &self {
            Self::Fichier { element, .. } | Self::Dossier(element) => absent(&element.chemin),
            _ => None,
        };
        match (self, seul) {
            (Self::Fichier { element, .. } | Self::Dossier(element), Some(etat)) => Self::Absent {
                element: Element {
                    present: false,
                    ..element
                },
                etat,
            },
            (Self::Plusieurs(mut plusieurs), _) => {
                for element in &mut plusieurs.premiers {
                    element.present =
                        element.ailleurs.is_none() && absent(&element.chemin).is_none();
                }
                Self::Plusieurs(plusieurs)
            }
            (sujet, _) => sujet,
        }
    }

    /// Vrai si `autre` n'en diffère que par des tailles de dossiers, et par le total : de plusieurs éléments,
    /// un fichier au-delà des premiers a pu grandir aussi.
    pub fn ne_differe_que_de_tailles_de_dossiers(&self, autre: &Sujet) -> bool {
        match (self, autre) {
            (Sujet::Dossier(a), Sujet::Dossier(b)) => a.est_le_meme_a_la_taille_pres(b),
            (Sujet::Plusieurs(a), Sujet::Plusieurs(b)) => {
                let mut paires = a.premiers.iter().zip(&b.premiers);
                a.nombre == b.nombre
                    && a.familles == b.familles
                    && a.premiers.len() == b.premiers.len()
                    && paires.all(|(a, b)| a == b || a.est_le_meme_a_la_taille_pres(b))
            }
            _ => false,
        }
    }
}

/// D'un élément distant, sans son nom.
impl fmt::Debug for Element {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if let Some(ailleurs) = &self.ailleurs {
            return write!(f, "Element({ailleurs:?})");
        }
        f.debug_struct("Element")
            .field("chemin", &self.chemin)
            .field("nom", &self.nom)
            .field("est_dossier", &self.est_dossier)
            .field("taille", &self.taille)
            .field("modifie", &self.modifie)
            .field("modifie_ms", &self.modifie_ms)
            .field("famille", &self.famille)
            .field("jete", &self.jete)
            .field("present", &self.present)
            .finish()
    }
}

impl Element {
    /// Le même dossier, dont la taille est peut-être arrivée ou a changé.
    fn est_le_meme_a_la_taille_pres(&self, autre: &Element) -> bool {
        self.est_dossier
            && *self
                == Element {
                    taille: self.taille,
                    ..autre.clone()
                }
    }
}

fn element_de(dossier: &Path, entree: &Entree) -> Element {
    let (chemin, nom) = match entree.ailleurs {
        // Le nom entier, tel quel : jamais passé par une chaîne Unicode.
        None => (dossier.join(&entree.nom), entree.nom_seul().to_os_string()),
        // Joint, son nom ferait un chemin relatif, que Windows chercherait dans son dossier courant.
        Some(_) => (PathBuf::new(), entree.nom_affiche().into_owned().into()),
    };
    Element {
        chemin,
        nom,
        est_dossier: entree.est_dossier,
        taille: entree.taille,
        modifie: entree.modifie,
        modifie_ms: entree.modifie_ms,
        famille: famille_de_l_entree(entree),
        jete: entree.jete.clone(),
        present: entree.ailleurs.is_none(),
        ailleurs: entree.ailleurs.clone(),
    }
}

fn famille_de_l_entree(entree: &Entree) -> Famille {
    famille_de(&entree.nom_affiche(), entree.est_dossier)
}

/// Le sujet de l'aperçu pour la sélection `selection` de la liste `liste` du dossier `dossier`, vide pour une page ou un
/// lieu distant, dont aucun élément n'a de chemin.
pub fn sujet_de(dossier: &Path, liste: &[Entree], selection: &Selection) -> Sujet {
    let (nombre, taille) = selection.bilan();
    match nombre {
        0 => Sujet::Rien,
        1 => match selection.choisies(liste).next() {
            None => Sujet::Rien,
            Some(entree) if entree.ailleurs.is_some() => Sujet::Absent {
                element: element_de(dossier, entree),
                etat: "",
            },
            Some(entree) if entree.est_dossier => Sujet::Dossier(element_de(dossier, entree)),
            Some(entree) => Sujet::Fichier {
                element: element_de(dossier, entree),
                genre: genre_de(entree.nom_seul()),
            },
        },
        _ => {
            let mut familles: Vec<(Famille, usize)> = Vec::new();
            for entree in selection.choisies(liste) {
                let famille = famille_de_l_entree(entree);
                match familles.iter_mut().find(|(f, _)| *f == famille) {
                    Some((_, compte)) => *compte += 1,
                    None => familles.push((famille, 1)),
                }
            }
            // À égalité, l'ordre fixe des familles (R316) : il ne dépend pas de la liste.
            familles.sort_by_key(|&(famille, n)| (Reverse(n), famille));
            Sujet::Plusieurs(Plusieurs {
                nombre,
                taille,
                dossiers_mesures: selection.dossiers_mesures(),
                familles,
                premiers: premiers_de(dossier, liste, selection),
            })
        }
    }
}

/// Le résumé de plusieurs éléments après un changement de la liste seule (un lot, une salve, un
/// tri), le choix restant celui d'`ancien` (même [`Selection::revision`]) : rend ce que rendrait
/// [`sujet_de`] sans recompter les familles, dont les comptes ne dépendent que des noms choisis
/// et de ce que chacun est, et l'ordre que de leurs comptes et de l'ordre fixe des familles
/// (R316). Seuls le bilan et les premiers se refont : la liste n'est parcourue que jusqu'au
/// neuvième élément choisi (Ctrl+A sur 10 000 éléments d'un dossier actif, R315).
pub fn plusieurs_a_jour(
    dossier: &Path,
    liste: &[Entree],
    selection: &Selection,
    ancien: &Plusieurs,
) -> Plusieurs {
    let (nombre, taille) = selection.bilan();
    Plusieurs {
        nombre,
        taille,
        dossiers_mesures: selection.dossiers_mesures(),
        familles: ancien.familles.clone(),
        premiers: premiers_de(dossier, liste, selection),
    }
}

/// Les premiers éléments choisis, dans l'ordre de la liste : l'élément entier (son chemin) ne
/// se construit que pour eux.
fn premiers_de(dossier: &Path, liste: &[Entree], selection: &Selection) -> Vec<Element> {
    selection
        .choisies(liste)
        .take(PREMIERS_MAX)
        .map(|entree| element_de(dossier, entree))
        .collect()
}
