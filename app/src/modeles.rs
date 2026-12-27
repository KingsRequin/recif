//! Les modèles de Slint que le Rust tient à jour (onglets, chemin, menu, disques).

use slint::{Model, VecModel};

/// Remplace le contenu d'un modèle ; à longueur égale, seules les lignes changées sont
/// réécrites (Slint garde les autres telles quelles, survol compris).
pub fn poser<T: Clone + PartialEq + 'static>(modele: &VecModel<T>, valeurs: Vec<T>) {
    if modele.row_count() != valeurs.len() {
        modele.set_vec(valeurs);
        return;
    }
    for (i, valeur) in valeurs.into_iter().enumerate() {
        if modele.row_data(i).as_ref() != Some(&valeur) {
            modele.set_row_data(i, valeur);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contenu(modele: &VecModel<i32>) -> Vec<i32> {
        modele.iter().collect()
    }

    #[test]
    fn modele_pose_a_longueur_egale_ou_non() {
        let modele = VecModel::from(vec![1, 2, 3]);
        poser(&modele, vec![1, 5, 3]);
        assert_eq!(contenu(&modele), [1, 5, 3]);
        poser(&modele, vec![4]);
        assert_eq!(contenu(&modele), [4]);
        poser(&modele, Vec::new());
        assert!(contenu(&modele).is_empty());
    }
}
