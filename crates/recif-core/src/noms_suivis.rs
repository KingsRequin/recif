//! Les noms d'une liste après des déplacements : dans une recherche, un nom est un chemin, entier ou depuis
//! le dossier montré.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use crate::chemin::{CleDeChemin, ClesDesAncetres, rebaser};

#[cfg(test)]
thread_local! {
    /// Combien de noms ont été suivis (essais).
    pub(crate) static EXAMINES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Ce que devient un nom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Suivi {
    Reste,
    Devient(OsString),
    /// Il n'est plus dans le dossier d'où partent les noms.
    Sort,
}

/// Ce qu'une opération a déplacé ou renommé, dans l'ordre. Suivre un chemin ne dépend pas de leur nombre.
pub struct Deplacements<'a> {
    paires: Cow<'a, [(PathBuf, PathBuf)]>,
    /// Le premier rang de chaque chemin parti.
    rangs: HashMap<CleDeChemin, usize>,
    /// De chaque rang, le suivant du même chemin.
    suivants: Vec<Option<usize>>,
    /// Les dossiers dont quelque chose est parti, à toute profondeur.
    touches: HashSet<CleDeChemin>,
}

impl<'a> Deplacements<'a> {
    pub fn de(paires: impl Into<Cow<'a, [(PathBuf, PathBuf)]>>) -> Self {
        let paires = paires.into();
        let mut rangs = HashMap::with_capacity(paires.len());
        let mut suivants = vec![None; paires.len()];
        let mut touches = HashSet::new();
        for (rang, (ancien, _)) in paires.iter().enumerate().rev() {
            let cles = ClesDesAncetres::de(ancien);
            let mut dossiers = cles.iter();
            if let Some(cle) = dossiers.next() {
                suivants[rang] = rangs.insert(CleDeChemin::from(cle), rang);
            }
            for dossier in dossiers {
                // Déjà vu, ceux d'au-dessus le sont aussi.
                if touches.contains(dossier) {
                    break;
                }
                touches.insert(CleDeChemin::from(dossier));
            }
        }
        Self {
            paires,
            rangs,
            suivants,
            touches,
        }
    }

    pub fn nombre(&self) -> usize {
        self.paires.len()
    }

    /// Le premier déplacement, à partir du rang `des`, du chemin de cette clé lui-même.
    fn rang(&self, cle: &[u8], des: usize) -> Option<usize> {
        let mut rang = self.rangs.get(cle).copied();
        while let Some(avant) = rang.filter(|&rang| rang < des) {
            rang = self.suivants[avant];
        }
        rang
    }

    /// Où mène `chemin` maintenant ; `None` s'il s'écrit comme avant.
    pub fn suivre_chemin(&self, chemin: &Path) -> Option<PathBuf> {
        self.suivre_avec(chemin, ClesDesAncetres::de(chemin))
    }

    /// Chaque `(ancien, nouveau)`, dans l'ordre.
    pub fn paires(&self) -> &[(PathBuf, PathBuf)] {
        &self.paires
    }

    /// Où mène `chemin` si tous ces déplacements se sont faits ensemble, comme ceux d'une seule opération : un nom
    /// peut y passer d'un élément à l'autre, et aucun ne suit deux fois. Celui de l'élément lui-même l'emporte sur
    /// celui d'un dossier qui le contient. `None` s'il s'écrit comme avant.
    pub fn suivre_d_un_bloc(&self, chemin: &Path) -> Option<PathBuf> {
        let cles = ClesDesAncetres::de(chemin);
        let rang = cles.iter().find_map(|cle| self.rang(cle, 0))?;
        let (ancien, nouveau) = &self.paires[rang];
        rebaser(chemin, ancien, nouveau).filter(|suivi| suivi.as_os_str() != chemin.as_os_str())
    }

    /// Voir [`Self::suivre_chemin`] ; `cles` sont celles de `chemin`.
    fn suivre_avec(&self, chemin: &Path, mut cles: ClesDesAncetres) -> Option<PathBuf> {
        let mut suivi = Cow::Borrowed(chemin);
        let mut des = 0;
        loop {
            let partis = (cles.iter()).filter_map(|cle| self.rang(cle, des));
            let Some(rang) = partis.min() else {
                break;
            };
            let (ancien, nouveau) = &self.paires[rang];
            suivi = Cow::Owned(rebaser(&suivi, ancien, nouveau)?);
            cles = ClesDesAncetres::de(&suivi);
            des = rang + 1;
        }
        (suivi.as_os_str() != chemin.as_os_str()).then(|| suivi.into_owned())
    }

    /// Vrai si l'un de ces éléments est `chemin`, ou un dossier qui le contient.
    pub fn concerne(&self, chemin: &Path) -> bool {
        let cles = ClesDesAncetres::de(chemin);
        cles.iter().any(|cle| self.rang(cle, 0).is_some())
    }

    /// De quoi suivre, d'un bloc, les noms d'une liste, écrits depuis `dossier`, ou entiers sans lui.
    pub fn dans<'b>(&'b self, dossier: Option<&'b Path>) -> NomsSuivis<'b> {
        let arrivee = dossier.and_then(|dossier| self.suivre_d_un_bloc(dossier));
        let touches = |d| self.touches.contains(&CleDeChemin::des_composants(d));
        NomsSuivis {
            deplacements: self,
            dossier,
            touche: arrivee.is_some() || dossier.is_none_or(touches),
            arrivee,
        }
    }
}

/// Ce qu'une salve de la surveillance d'un dossier a vu bouger, sans ce qu'un autre a remplacé à la fin : par un autre
/// déplacement, ou par un des `crees`. Beaucoup enregistrent, ou se mettent à jour, en écartant l'ancien sous un autre
/// nom : qui gardait son chemin veut le neuf (R1226).
pub fn sans_les_remplaces(
    deplacements: &[(PathBuf, PathBuf)],
    crees: &[PathBuf],
) -> Vec<(PathBuf, PathBuf)> {
    // Vrai : un autre y est arrivé. Une casse qui change ne libère rien.
    let mut pris: HashMap<CleDeChemin, bool> = HashMap::new();
    for (ancien, nouveau) in deplacements {
        let nouveau = CleDeChemin::des_composants(nouveau);
        let ancien = CleDeChemin::des_composants(ancien);
        if ancien != nouveau {
            pris.insert(ancien, false);
            pris.entry(nouveau).and_modify(|pris| *pris = true);
        }
    }
    let crees: HashSet<_> = crees
        .iter()
        .map(|c| CleDeChemin::des_composants(c))
        .collect();
    let remplace =
        |cle: CleDeChemin| pris.get(&cle).copied().unwrap_or_default() || crees.contains(&cle);
    (deplacements.iter())
        .filter(|(ancien, _)| !remplace(CleDeChemin::des_composants(ancien)))
        .cloned()
        .collect()
}

/// Voir [`Deplacements::dans`].
pub struct NomsSuivis<'a> {
    deplacements: &'a Deplacements<'a>,
    dossier: Option<&'a Path>,
    /// Le dossier, s'il s'est déplacé.
    arrivee: Option<PathBuf>,
    /// Un de ces noms a pu changer.
    touche: bool,
}

impl NomsSuivis<'_> {
    /// Ce que devient `nom`. Quand le dossier lui-même est déplacé, ce qui en part garde son nom.
    pub fn suivre(&self, nom: &OsStr) -> Suivi {
        if !self.touche {
            return Suivi::Reste;
        }
        #[cfg(test)]
        EXAMINES.set(EXAMINES.get() + 1);
        let deplacements = self.deplacements;
        let nom = Path::new(nom);
        let Some(dossier) = self.dossier else {
            return match deplacements.suivre_d_un_bloc(nom) {
                Some(nouveau) => Suivi::Devient(nouveau.into()),
                None => Suivi::Reste,
            };
        };
        let entier = dossier.join(nom);
        let cles = ClesDesAncetres::de(&entier);
        let dessous = nom.components().count();
        let deplace = |cle: &[u8]| deplacements.rang(cle, 0).is_some();
        if self.arrivee.is_none() && !cles.iter().take(dessous).any(deplace) {
            return Suivi::Reste;
        }
        let entier = deplacements.suivre_d_un_bloc(&entier).unwrap_or(entier);
        match depuis(self.arrivee.as_deref().unwrap_or(dossier), &entier) {
            Some(suivi) if suivi.as_os_str() == nom.as_os_str() => Suivi::Reste,
            Some(suivi) => Suivi::Devient(suivi.into()),
            None => Suivi::Sort,
        }
    }

    /// Fait suivre chacun de ces noms ; vrai si l'un d'eux a changé ou s'en va.
    pub fn suivre_tous(&self, noms: &mut Vec<OsString>) -> bool {
        let mut change = false;
        noms.retain_mut(|nom| match self.suivre(nom) {
            Suivi::Reste => true,
            Suivi::Devient(nouveau) => {
                *nom = nouveau;
                change = true;
                true
            }
            Suivi::Sort => {
                change = true;
                false
            }
        });
        change
    }
}

/// `chemin` écrit depuis `dossier` ; `None` s'il n'est pas dessous.
pub fn depuis(dossier: &Path, chemin: &Path) -> Option<PathBuf> {
    rebaser(chemin, dossier, Path::new("")).filter(|reste| !reste.as_os_str().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn suivre(dossier: Option<&str>, paires: &[(&str, &str)], nom: &str) -> Suivi {
        let paires: Vec<_> = paires.iter().map(|(a, b)| (a.into(), b.into())).collect();
        (Deplacements::de(&paires).dans(dossier.map(Path::new))).suivre(OsStr::new(nom))
    }

    #[test]
    fn un_nom_suit_ce_qui_le_contient() {
        let devient = |nom: &str| Suivi::Devient(nom.into());
        let paires = [(r"D:\a\vieux", r"D:\a\neuf")];
        assert_eq!(
            suivre(None, &paires, r"D:\a\VIEUX\x.txt"),
            devient(r"D:\a\neuf\x.txt")
        );
        assert_eq!(suivre(None, &paires, r"D:\a\vieux"), devient(r"D:\a\neuf"));
        assert_eq!(suivre(None, &paires, r"D:\a\vieux 2\x.txt"), Suivi::Reste);
        assert_eq!(
            suivre(Some(r"D:\a"), &paires, r"vieux\x.txt"),
            devient(r"neuf\x.txt")
        );
        // Le dossier montré se renomme : ses noms en partent toujours.
        assert_eq!(
            suivre(Some(r"D:\a\vieux"), &paires, r"s\x.txt"),
            Suivi::Reste
        );
        let dehors = [(r"D:\a\vieux", r"E:\vieux")];
        assert_eq!(suivre(Some(r"D:\a"), &dehors, r"vieux\x.txt"), Suivi::Sort);
    }

    #[test]
    fn des_deplacements_se_suivent_dans_l_ordre() {
        let suivre = |paires: &[(&str, &str)], chemin: &str| {
            let paires: Vec<_> = paires.iter().map(|(a, b)| (a.into(), b.into())).collect();
            Deplacements::de(&paires).suivre_chemin(Path::new(chemin))
        };
        let paires = [
            (r"D:\a", r"D:\b"),
            (r"D:\b\x", r"D:\b\y"),
            (r"D:\a", r"D:\c"),
        ];
        assert_eq!(suivre(&paires, r"D:\a\x"), Some(r"D:\b\y".into()));
        let echange = [(r"D:\a", r"D:\b"), (r"D:\b", r"D:\a")];
        assert_eq!(suivre(&echange, r"D:\a"), None);
        // Revenu, il repart.
        let retour = [echange[0], echange[1], (r"D:\a", r"D:\c")];
        assert_eq!(suivre(&retour, r"D:\a"), Some(r"D:\c".into()));
    }

    /// Un lot échange des noms, les décale, ou fond un dossier dans un autre.
    #[test]
    fn d_un_bloc_un_chemin_ne_suit_qu_une_fois() {
        let suivre = |paires: &[(&str, &str)], chemin: &str| {
            let paires: Vec<_> = paires.iter().map(|(a, b)| (a.into(), b.into())).collect();
            Deplacements::de(&paires).suivre_d_un_bloc(Path::new(chemin))
        };
        let echange = [(r"D:\a", r"D:\b"), (r"D:\b", r"D:\a")];
        assert_eq!(suivre(&echange, r"D:\a"), Some(r"D:\b".into()));
        assert_eq!(suivre(&echange, r"D:\B\x"), Some(r"D:\a\x".into()));
        let chaine = [(r"D:\a", r"D:\b"), (r"D:\b", r"D:\c")];
        assert_eq!(suivre(&chaine, r"D:\a"), Some(r"D:\b".into()));
        assert_eq!(suivre(&chaine, r"D:\c"), None);
        let fondu = [(r"D:\a", r"D:\z\a"), (r"D:\a\x", r"D:\z\a\x (2)")];
        assert_eq!(suivre(&fondu, r"D:\a\x"), Some(r"D:\z\a\x (2)".into()));
        assert_eq!(suivre(&fondu, r"D:\a\y"), Some(r"D:\z\a\y".into()));
    }

    /// Le dossier d'où partent les noms change dans le même lot que ce qu'il contient.
    #[test]
    fn un_nom_suit_aussi_son_dossier() {
        let fondu = [(r"D:\a", r"D:\z\a"), (r"D:\a\x", r"D:\z\a\x")];
        assert_eq!(suivre(Some(r"D:\a"), &fondu, "x"), Suivi::Reste);
        // Un échange des deux dossiers : les noms en partent toujours. De deux noms : chacun prend l'autre.
        let dossiers = [(r"D:\a", r"D:\b"), (r"D:\b", r"D:\a")];
        assert_eq!(suivre(Some(r"D:\a"), &dossiers, "x"), Suivi::Reste);
        let noms = [(r"D:\a\x", r"D:\a\y"), (r"D:\a\y", r"D:\a\x")];
        assert_eq!(
            suivre(Some(r"D:\a"), &noms, "x"),
            Suivi::Devient("y".into())
        );
    }
}
