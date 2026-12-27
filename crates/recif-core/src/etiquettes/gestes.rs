//! Poser une étiquette, l'ôter, et rendre ce qu'il y avait avant.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};

use super::{Cible, Couleur, Etiquette, Etiquettes, Place, Sorts, cle_de, relier};
use crate::annulation::{Article, Libelle};
use crate::format::elements;

/// Ce qu'un geste a changé aux étiquettes, et que Ctrl+Z rend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Retrait {
    /// Deux gestes peuvent changer la même chose : chacun a le sien.
    numero: u64,
    changements: Vec<Changement>,
    a_ecrire: bool,
}

/// Un élément, et sa couleur avant et après le geste.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Changement {
    cible: Cible,
    avant: Option<Couleur>,
    apres: Option<Couleur>,
}

impl Retrait {
    fn de(changements: Vec<Changement>, a_ecrire: bool) -> Self {
        static PROCHAIN: AtomicU64 = AtomicU64::new(0);
        Self {
            numero: PROCHAIN.fetch_add(1, Ordering::Relaxed),
            changements,
            a_ecrire,
        }
    }

    /// Vrai si le geste a changé les étiquettes, même sans changer une couleur : l'une peut avoir appris qu'un autre
    /// fichier a son nom.
    pub fn a_ecrire(&self) -> bool {
        self.a_ecrire
    }

    /// Combien d'éléments ont changé d'étiquette. À 0, il n'y a rien à annuler.
    pub fn combien(&self) -> usize {
        self.changements.len()
    }

    /// « l'étiquette de 3 éléments ».
    pub fn libelle(&self) -> Libelle {
        Libelle {
            article: Article::Elide,
            nom: format!("étiquette de {}", elements(self.combien())),
        }
    }
}

impl Etiquettes {
    /// Donne `couleur` à ces éléments, lus à l'instant ; `None` ôte la leur. Rend ce qui a vraiment changé.
    pub fn poser(
        &mut self,
        cibles: &[Cible],
        couleur: Option<Couleur>,
        maintenant: i64,
    ) -> Retrait {
        // Un fichier à plusieurs noms (des liens physiques) n'a qu'une étiquette.
        let (mut chemins, mut identites) = (HashSet::new(), HashSet::new());
        let cibles: Vec<Cible> = (cibles.iter())
            .filter(|c| chemins.insert(cle_de(c)) & c.identite.is_none_or(|i| identites.insert(i)))
            .cloned()
            .collect();
        let mut changements = Vec::new();
        let mut otees = HashSet::new();
        let mut neuves = Vec::new();
        let mut nouveaux = Vec::new();
        let mut change = false;
        for (lien, cible) in relier(&self.toutes, &cibles, &Sorts::new())
            .iter()
            .zip(cibles)
        {
            if lien.is_none() {
                nouveaux.push(cible.clone());
            }
            let avant = lien.map(|rang| self.toutes[rang].couleur);
            match (lien, couleur) {
                (Some(rang), Some(couleur)) => {
                    let etiquette = &mut self.toutes[*rang];
                    etiquette.couleur = couleur;
                    change |= etiquette.attacher(&cible, maintenant);
                }
                (Some(rang), None) => {
                    otees.insert(*rang);
                }
                (None, Some(couleur)) => {
                    neuves.push(Etiquette::nouvelle(couleur, &cible, maintenant));
                }
                (None, None) => {}
            }
            if avant != couleur {
                changements.push(Changement {
                    cible,
                    avant,
                    apres: couleur,
                });
            }
        }
        self.oter(&otees);
        change |= self.ceder_le_nom(&nouveaux);
        self.ajouter(neuves);
        change |= !changements.is_empty();
        Retrait::de(changements, change)
    }

    /// Un geste vient de dire la couleur de ces éléments, ou qu'ils n'en ont pas : l'ancien fichier de leur nom ne leur
    /// donnera plus la sienne. Vrai si l'un d'eux aurait pu la prendre.
    fn ceder_le_nom(&mut self, nouveaux: &[Cible]) -> bool {
        let mut change = false;
        let volumes = nouveaux
            .iter()
            .map(|c| (cle_de(c), c.identite.map(|i| i.0)));
        let volumes: HashMap<_, _> = volumes.collect();
        for etiquette in &mut self.toutes {
            if let Some(&volume) = volumes.get(&etiquette.cle())
                && etiquette.tient_a_son_numero(volume)
            {
                change |= etiquette.place != Place::Prise;
                etiquette.place = Place::Prise;
            }
        }
        change
    }

    /// Un numéro n'a qu'une étiquette.
    fn ajouter(&mut self, neuves: Vec<Etiquette>) {
        let repris: HashSet<_> = neuves.iter().filter_map(|e| e.identite).collect();
        (self.toutes).retain(|e| {
            e.identite
                .is_none_or(|identite| !repris.contains(&identite))
        });
        self.toutes.extend(neuves);
    }

    /// Rend à chaque élément la couleur d'avant le geste. Celui qui en a changé depuis garde la sienne. Faux s'il n'y
    /// a plus rien à rendre.
    pub fn rendre(&mut self, retrait: &Retrait, maintenant: i64) -> bool {
        let mut otees = HashSet::new();
        let mut neuves = Vec::new();
        let mut rendues = 0;
        for Changement {
            cible,
            avant,
            apres,
        } in &retrait.changements
        {
            let rang = self.celle_de(cible);
            if rang.map(|rang| self.toutes[rang].couleur) != *apres {
                continue;
            }
            match (rang, *avant) {
                (Some(rang), Some(couleur)) => self.toutes[rang].couleur = couleur,
                (Some(rang), None) => {
                    otees.insert(rang);
                }
                (None, Some(couleur)) => {
                    neuves.push(Etiquette::nouvelle(couleur, cible, maintenant));
                }
                (None, None) => continue,
            }
            rendues += 1;
        }
        self.oter(&otees);
        self.ajouter(neuves);
        rendues > 0
    }

    /// L'étiquette de `cible`, lue au moment du geste : son étiquette a pu en apprendre plus depuis.
    fn celle_de(&self, cible: &Cible) -> Option<usize> {
        let du_numero = |e: &Etiquette| e.identite.is_some() && e.identite == cible.identite;
        let cle = cle_de(cible);
        let volume = cible.identite.map(|(volume, _)| volume);
        // À ce chemin, celle d'un fichier d'un autre disque n'est pas la sienne.
        let du_chemin = |e: &Etiquette| {
            let sienne = e.creation == cible.creation
                || e.place == Place::Donnee
                || e.tient_a_son_numero(volume);
            sienne && e.place != Place::Prise && e.cle() == cle
        };
        let du_jour = |e: &Etiquette| e.creation == cible.creation && du_chemin(e);
        let rang = |sienne: &dyn Fn(&Etiquette) -> bool| self.toutes.iter().position(sienne);
        rang(&du_numero)
            .or_else(|| rang(&du_jour))
            .or_else(|| rang(&du_chemin))
    }
}
