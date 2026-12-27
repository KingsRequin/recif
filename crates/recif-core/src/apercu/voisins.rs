//! Le fichier voisin de la vue en grand (R286) : les flèches y passent d'un fichier à l'autre dans
//! l'ordre de la liste montrée (triée, filtrée).

use crate::entree::Entree;

/// Le rang du fichier voisin de `courant` dans `liste`, après lui (`pas` positif) ou avant : les
/// dossiers sont sautés, on boucle au bout. `None` s'il n'y a pas d'autre fichier.
pub fn voisin(liste: &[Entree], courant: usize, pas: isize) -> Option<usize> {
    let n = liste.len();
    if courant >= n {
        return None;
    }
    (1..n)
        .map(|ecart| match pas {
            1.. => (courant + ecart) % n,
            _ => (courant + n - ecart) % n,
        })
        .find(|&i| !liste[i].est_dossier)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Une liste dont chaque lettre est un élément : `D` un dossier, une autre un fichier.
    fn liste(elements: &str) -> Vec<Entree> {
        elements
            .char_indices()
            .map(|(i, c)| Entree {
                nom: format!("{i}-{c}").into(),
                est_dossier: c == 'D',
                ..Entree::default()
            })
            .collect()
    }

    #[test]
    fn voisin_saute_les_dossiers_et_boucle() {
        let l = liste("DaDbc");
        assert_eq!(voisin(&l, 1, 1), Some(3));
        assert_eq!(voisin(&l, 3, 1), Some(4));
        assert_eq!(voisin(&l, 4, 1), Some(1));
        assert_eq!(voisin(&l, 1, -1), Some(4));
        assert_eq!(voisin(&l, 3, -1), Some(1));
    }

    #[test]
    fn voisin_seul_fichier() {
        let l = liste("Da");
        assert_eq!(voisin(&l, 1, 1), None);
        assert_eq!(voisin(&l, 1, -1), None);
        // Un rang hors de la liste (elle a changé) n'a pas de voisin.
        assert_eq!(voisin(&liste("ab"), 2, 1), None);
        assert_eq!(voisin(&[], 0, 1), None);
    }
}
