//! Un disque en mémoire, que des gestes tirés au sort changent, et qui dit ses changements comme Windows :
//! un renommage dans le même dossier en est un, un déplacement ailleurs est un départ puis une arrivée, un
//! dossier qui bouge ne dit rien de ce qu'il contient.

use std::collections::{BTreeMap, BTreeSet};

use essais_par_regles::prelude::*;

use super::*;

/// Peu de noms, les mêmes pour les fichiers et les dossiers : ils se reprennent souvent.
pub(super) const NOMS: [&str; 3] = ["a", "b", "c"];

/// Un geste d'un autre programme. Les éléments et les dossiers se désignent par un rang, pris au tour
/// parmi ceux qui sont là.
#[derive(Clone, Debug)]
pub(super) enum Geste {
    Cree {
        dans: usize,
        nom: usize,
        dossier: bool,
    },
    Ecrit(usize),
    /// `en_bloc` : jeté à la corbeille ; sinon, son contenu est effacé d'abord, un par un.
    Part {
        quoi: usize,
        en_bloc: bool,
    },
    Deplace {
        quoi: usize,
        dans: usize,
        nom: usize,
    },
    /// Le seul nom change : le cas le plus courant.
    Renomme {
        quoi: usize,
        nom: usize,
    },
}

pub(super) fn geste() -> impl Strategy<Value = Geste> {
    let (quoi, nom) = (0..12_usize, 0..NOMS.len());
    prop_oneof![
        3 => (quoi.clone(), nom.clone(), any::<bool>())
            .prop_map(|(dans, nom, dossier)| Geste::Cree { dans, nom, dossier }),
        2 => quoi.clone().prop_map(Geste::Ecrit),
        2 => (quoi.clone(), any::<bool>()).prop_map(|(quoi, en_bloc)| Geste::Part { quoi, en_bloc }),
        2 => (quoi.clone(), quoi.clone(), nom.clone())
            .prop_map(|(quoi, dans, nom)| Geste::Deplace { quoi, dans, nom }),
        3 => (quoi, nom).prop_map(|(quoi, nom)| Geste::Renomme { quoi, nom }),
    ]
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Noeud {
    Dossier,
    /// Quel fichier c'est, et ce qu'il contient : sa taille, jamais deux fois la même.
    Fichier {
        lequel: u64,
        taille: u64,
    },
}

/// Ce qu'il y a sous le dossier montré, par chemin depuis lui.
#[derive(Clone, Debug, Default)]
pub(super) struct Disque {
    pub(super) noeuds: BTreeMap<String, Noeud>,
    dernier: u64,
}

pub(super) fn parent(nom: &str) -> &str {
    nom.rsplit_once('\\').map_or("", |(dossier, _)| dossier)
}

pub(super) fn dedans(nom: &str, dossier: &str) -> bool {
    nom.strip_prefix(dossier)
        .is_some_and(|reste| reste.starts_with('\\'))
}

impl Disque {
    fn neuf(&mut self) -> u64 {
        self.dernier += 1;
        self.dernier
    }

    fn element(&self, rang: usize) -> Option<String> {
        let combien = self.noeuds.len().max(1);
        self.noeuds.keys().nth(rang % combien).cloned()
    }

    /// Le chemin de `NOMS[nom]` dans l'un des dossiers, celui montré compris.
    fn place(&self, dans: usize, nom: usize) -> String {
        let dossiers = (self.noeuds.iter()).filter(|(_, n)| **n == Noeud::Dossier);
        let mut dossiers: Vec<&str> = dossiers.map(|(nom, _)| nom.as_str()).collect();
        dossiers.push("");
        match dossiers[dans % dossiers.len()] {
            "" => NOMS[nom].to_owned(),
            dossier => format!(r"{dossier}\{}", NOMS[nom]),
        }
    }

    /// Fait ce geste, s'il est possible, et rend ce qu'en dirait la surveillance.
    pub(super) fn faire(&mut self, geste: &Geste) -> Vec<Changement> {
        let mut dits = Vec::new();
        match *geste {
            Geste::Cree { dans, nom, dossier } => {
                let ici = self.place(dans, nom);
                if self.noeuds.contains_key(&ici) {
                    return dits;
                }
                let noeud = if dossier {
                    Noeud::Dossier
                } else {
                    let lequel = self.neuf();
                    Noeud::Fichier {
                        lequel,
                        taille: lequel,
                    }
                };
                self.noeuds.insert(ici.clone(), noeud);
                dits.push(Changement::Ajoute(ici.clone().into()));
                if !dossier {
                    dits.push(Changement::Modifie(ici.clone().into()));
                }
                self.dossier_touche(&ici, &mut dits);
            }
            Geste::Ecrit(quoi) => {
                let neuf = self.neuf();
                if let Some(nom) = self.element(quoi)
                    && let Some(Noeud::Fichier { taille, .. }) = self.noeuds.get_mut(&nom)
                {
                    *taille = neuf;
                    dits.push(Changement::Modifie(nom.into()));
                }
            }
            Geste::Part { quoi, en_bloc } => {
                let Some(nom) = self.element(quoi) else {
                    return dits;
                };
                let contenu = self.noeuds.keys().filter(|n| dedans(n, &nom)).cloned();
                // Le plus profond d'abord.
                for n in contenu.collect::<Vec<_>>().into_iter().rev() {
                    self.noeuds.remove(&n);
                    if !en_bloc {
                        dits.push(Changement::Supprime(n.into()));
                    }
                }
                self.noeuds.remove(&nom);
                dits.push(Changement::Supprime(nom.clone().into()));
                self.dossier_touche(&nom, &mut dits);
            }
            Geste::Deplace { quoi, dans, nom } => {
                let vers = self.place(dans, nom);
                self.deplacer(quoi, |_| vers, &mut dits);
            }
            Geste::Renomme { quoi, nom } => {
                let vers = |de: &str| match parent(de) {
                    "" => NOMS[nom].to_owned(),
                    dossier => format!(r"{dossier}\{}", NOMS[nom]),
                };
                self.deplacer(quoi, vers, &mut dits);
            }
        }
        dits
    }

    fn deplacer(
        &mut self,
        quoi: usize,
        vers: impl FnOnce(&str) -> String,
        dits: &mut Vec<Changement>,
    ) {
        let Some(de) = self.element(quoi) else {
            return;
        };
        let vers = vers(&de);
        let fichier = |noeud: Option<&Noeud>| matches!(noeud, Some(Noeud::Fichier { .. }));
        let pris = self.noeuds.get(&vers);
        // Un fichier en remplace un autre, comme un programme qui enregistre ; un dossier, jamais.
        let remplace = fichier(pris) && fichier(self.noeuds.get(&de));
        if vers == de || dedans(&vers, &de) || (pris.is_some() && !remplace) {
            return;
        }
        if remplace {
            dits.push(Changement::Supprime(vers.clone().into()));
        }
        let partis: Vec<String> = (self.noeuds.keys())
            .filter(|n| **n == de || dedans(n, &de))
            .cloned()
            .collect();
        for n in partis {
            let noeud = self.noeuds.remove(&n).unwrap();
            self.noeuds
                .insert(format!("{vers}{}", &n[de.len()..]), noeud);
        }
        if parent(&de) == parent(&vers) {
            dits.push(renomme(&de, &vers));
        } else {
            dits.push(Changement::Supprime(de.clone().into()));
            dits.push(Changement::Ajoute(vers.clone().into()));
            self.dossier_touche(&de, dits);
        }
        self.dossier_touche(&vers, dits);
    }

    /// Windows dit aussi que le dossier de `nom` a changé.
    fn dossier_touche(&self, nom: &str, dits: &mut Vec<Changement>) {
        if !parent(nom).is_empty() {
            dits.push(Changement::Modifie(parent(nom).into()));
        }
    }

    fn entree(&self, nom: &str) -> Option<Entree> {
        let (est_dossier, taille) = match self.noeuds.get(nom)? {
            Noeud::Dossier => (true, 0),
            Noeud::Fichier { taille, .. } => (false, *taille),
        };
        Some(Entree {
            nom: nom.into(),
            est_dossier,
            taille,
            ..Entree::default()
        })
    }

    /// Une lecture complète : les fichiers, et les dossiers lus.
    pub(super) fn lecture(&self) -> (Vec<Entree>, BTreeSet<OsString>) {
        let entrees = self.noeuds.keys().filter_map(|nom| self.entree(nom));
        let (dossiers, fichiers): (Vec<Entree>, _) = entrees.partition(|e| e.est_dossier);
        let mut dossiers: BTreeSet<OsString> = dossiers.into_iter().map(|e| e.nom).collect();
        dossiers.insert(OsString::new());
        (fichiers, dossiers)
    }

    /// Ce que l'ouvrier relit des noms qu'une salve signale.
    pub(super) fn relire(&self, changements: &[Changement]) -> HashMap<OsString, Entree> {
        let arrives = changements.iter().filter_map(|c| match c {
            Changement::Ajoute(nom) | Changement::Modifie(nom) => Some(nom),
            Changement::Renomme { nouveau, .. } => Some(nouveau),
            _ => None,
        });
        arrives
            .filter_map(|nom| Some((nom.clone(), self.entree(nom.to_str()?)?)))
            .collect()
    }

    pub(super) fn fichier(&self, nom: &str) -> Option<u64> {
        match self.noeuds.get(nom)? {
            Noeud::Dossier => None,
            Noeud::Fichier { lequel, .. } => Some(*lequel),
        }
    }
}
