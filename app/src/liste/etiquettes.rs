//! Les étiquettes de couleur des éléments de la liste. Elles arrivent après les lignes : rien ne se relit, rien ne
//! bouge.

use std::collections::HashMap;
use std::ffi::OsString;
use std::mem;

use recif_core::etiquettes::Couleur;
use recif_core::selection::Selection;

use super::Liste;

/// Au-delà, l'étiquette commune à plusieurs éléments ne se cherche pas : le fil de l'interface n'en parcourt pas tant.
const A_PARCOURIR: usize = 10_000;

/// L'étiquette des entrées qui en ont une, par leur nom dans la liste.
pub type Etiquettes = HashMap<OsString, Couleur>;

/// Ce que dit de ses étiquettes ce qui est choisi.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EtiquetteDuChoix {
    /// La même partout, ou aucune.
    Commune(Option<Couleur>),
    /// Pas la même partout, ou plus d'étiquettes qu'il ne s'en parcourt.
    Melange,
}

impl Liste {
    /// Pose ces étiquettes à la place de celles d'avant : seules les lignes visibles dont la couleur change se
    /// refont.
    pub fn poser_les_etiquettes(&mut self, etiquettes: Etiquettes) {
        let avant = {
            let mut donnees = self.modele.donnees.borrow_mut();
            mem::replace(&mut donnees.etiquettes, etiquettes)
        };
        self.rafraichir(|d, _, e| d.etiquettes.get(&e.nom) != avant.get(&e.nom));
        self.dire_le_survol();
    }

    /// L'étiquette des éléments choisis. Ce sont les étiquettes qui se parcourent, pas le choix, qui peut être tout un
    /// disque.
    pub fn etiquette_du_choix(&self, selection: &Selection) -> EtiquetteDuChoix {
        etiquette_commune(&self.modele.donnees.borrow().etiquettes, selection)
    }
}

fn etiquette_commune(etiquettes: &Etiquettes, selection: &Selection) -> EtiquetteDuChoix {
    // Un seul élément se lit d'un coup, quel que soit leur nombre.
    if selection.bilan().0 == 1 {
        let seul = selection.noms().pop();
        return EtiquetteDuChoix::Commune(seul.and_then(|nom| etiquettes.get(&nom).copied()));
    }
    if etiquettes.len() > A_PARCOURIR {
        return EtiquetteDuChoix::Melange;
    }
    let choisies = etiquettes
        .iter()
        .filter(|(nom, _)| selection.est_choisi(nom));
    let mut commune = None;
    let mut nombre = 0;
    for (_, &couleur) in choisies {
        if commune.is_some_and(|commune| commune != couleur) {
            return EtiquetteDuChoix::Melange;
        }
        commune = Some(couleur);
        nombre += 1;
    }
    match nombre == 0 || nombre == selection.bilan().0 {
        true => EtiquetteDuChoix::Commune(commune),
        false => EtiquetteDuChoix::Melange,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_melange_n_a_pas_d_etiquette_commune() {
        let nommees = |couleurs: &[(&str, Couleur)]| -> Etiquettes {
            let couleurs = couleurs.iter();
            couleurs.map(|(nom, c)| (OsString::from(nom), *c)).collect()
        };
        let choix = |noms: &[&str]| Selection::de_noms(noms.iter().map(OsString::from));
        let [vert, bleu] = [Couleur::Vert, Couleur::Bleu];
        let table = nommees(&[("a", vert), ("b", vert), ("c", bleu), ("d", Couleur::Rose)]);
        for (noms, attendu) in [
            (&["a", "b"][..], EtiquetteDuChoix::Commune(Some(vert))),
            (&["c"], EtiquetteDuChoix::Commune(Some(bleu))),
            (&["x", "y"], EtiquetteDuChoix::Commune(None)),
            (&["a", "c"], EtiquetteDuChoix::Melange),
            (&["a", "b", "x"], EtiquetteDuChoix::Melange),
        ] {
            assert_eq!(etiquette_commune(&table, &choix(noms)), attendu, "{noms:?}");
        }
        // Plus d'étiquettes qu'il ne s'en parcourt : celle d'un élément seul se lit quand même.
        let mut table = table;
        table.extend((0..=A_PARCOURIR).map(|n| (OsString::from(format!("f{n}")), vert)));
        for (noms, attendu) in [
            (&["c"][..], EtiquetteDuChoix::Commune(Some(bleu))),
            (&["x"], EtiquetteDuChoix::Commune(None)),
            (&["a", "b"], EtiquetteDuChoix::Melange),
        ] {
            assert_eq!(etiquette_commune(&table, &choix(noms)), attendu, "{noms:?}");
        }
    }
}
