//! Ce que les noms seuls séparent à tort entre un lieu distant et ce PC : un lien face au dossier où il mène peut-être, et un
//! élément face à sa copie, que Windows a obligée à changer de nom.

use std::collections::HashMap;

use super::profonde::Raison;
use super::{Difference, pas_comparable};
use crate::chemin::CleDeChemin;
use crate::distant::arrivee::noms_d_arrivee;
use crate::entree::Entree;

/// Un côté : ses entrées, et ce qui en est dit.
type Cote<'a> = (&'a [Entree], &'a mut [Difference]);

pub(super) fn rapprocher(mut a: Cote, mut b: Cote) {
    les_liens(&mut a, &mut b);
    les_copies(&mut a, &mut b);
    les_copies(&mut b, &mut a);
}

/// Le rang de chaque entrée seule, par son nom.
fn seules((entrees, dites): &Cote) -> HashMap<CleDeChemin, usize> {
    let dites = entrees.iter().zip(&**dites).enumerate();
    let seules = dites.filter(|(_, (_, dite))| **dite == Difference::Seul);
    seules
        .map(|(rang, (entree, _))| (CleDeChemin::de(&entree.nom), rang))
        .collect()
}

/// Un lien, ou un élément dont l'hôte ne dit pas le genre, face à un dossier du même nom.
fn les_liens(a: &mut Cote, b: &mut Cote) {
    let de_b = seules(b);
    for (nom, ici) in seules(a) {
        let Some(&la) = de_b.get(&nom) else {
            continue;
        };
        let raison = pas_comparable(&a.0[ici]).or_else(|| pas_comparable(&b.0[la]));
        if let Some(raison) = raison {
            (a.1[ici], b.1[la]) = (
                Difference::PasCompare(raison),
                Difference::PasCompare(raison),
            );
        }
    }
}

/// Un élément distant seul face à celui de ce PC, seul aussi, qui porte le nom de sa copie.
fn les_copies(la_bas: &mut Cote, ici: &mut Cote) {
    let distants = la_bas.0.iter().enumerate();
    let (rangs, noms): (Vec<_>, Vec<_>) = distants
        .filter_map(|(rang, e)| Some((rang, (e.ailleurs.as_ref()?.nom.clone(), e.est_dossier))))
        .unzip();
    if noms.is_empty() || ici.0.iter().any(|e| e.ailleurs.is_some()) {
        return;
    }
    let seules = seules(ici);
    for (rang, arrivant) in rangs.into_iter().zip(noms_d_arrivee(&noms)) {
        if !arrivant.corrige || la_bas.1[rang] != Difference::Seul {
            continue;
        }
        let copie = seules.get(&CleDeChemin::de(&arrivant.nom)).copied();
        if let Some(copie) = copie.filter(|&c| ici.0[c].est_dossier == la_bas.0[rang].est_dossier) {
            let corrige = Difference::PasCompare(Raison::NomCorrige);
            (la_bas.1[rang], ici.1[copie]) = (corrige, corrige);
        }
    }
}
