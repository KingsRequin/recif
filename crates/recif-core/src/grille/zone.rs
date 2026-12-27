//! Ce qu'une zone touche d'une grille : le rectangle de sélection à la souris.

use std::ops::Range;

use super::Grille;
use crate::chrome::RectLogique;

impl Grille {
    /// Les rangs que cette zone touche, une plage par rangée, celles qui se suivent réunies. Un écart,
    /// un en-tête et une zone sans largeur ou sans hauteur ne touchent rien ; un bord commun non plus.
    pub fn dans(&self, zone: &RectLogique) -> Vec<Range<usize>> {
        let (gauche, droite) = (zone.x, zone.x + zone.largeur);
        let (haut, bas) = (zone.y, zone.y + zone.hauteur);
        let mut plages: Vec<Range<usize>> = Vec::new();
        if !(gauche < droite && haut < bas) {
            return plages;
        }
        let colonnes = cases(gauche, droite, self.pas_x, self.largeur, self.colonnes);
        if colonnes.is_empty() {
            return plages;
        }
        let premier = self.blocs.partition_point(|bloc| bloc.y <= haut);
        for bloc in &self.blocs[premier.saturating_sub(1)..] {
            if bloc.y >= bas {
                break;
            }
            let rangees = bloc.rangees(self.colonnes);
            for rangee in cases(
                haut - bloc.y,
                bas - bloc.y,
                self.pas_y,
                self.hauteur,
                rangees,
            ) {
                let rang = |colonne: usize| {
                    (bloc.debut + rangee * self.colonnes + colonne).min(bloc.fin())
                };
                let plage = rang(colonnes.start)..rang(colonnes.end);
                match plages.last_mut() {
                    _ if plage.is_empty() => {}
                    Some(derniere) if derniere.end == plage.start => derniere.end = plage.end,
                    _ => plages.push(plage),
                }
            }
        }
        plages
    }

    /// De ces rangs, celui dont la place est la plus proche du point ; le premier, à distance égale.
    pub fn le_plus_proche(&self, rangs: &[Range<usize>], (x, y): (f32, f32)) -> Option<usize> {
        // Du point au segment de `debut` à `fin`.
        let ecart = |v: f32, debut: f32, fin: f32| (debut - v).max(v - fin).max(0.0);
        let distance = |rang: usize| {
            let place = self.place(rang);
            let dx = ecart(x, place.x, place.x + place.largeur);
            let dy = ecart(y, place.y, place.y + place.hauteur);
            dx * dx + dy * dy
        };
        (rangs.iter().cloned().flatten())
            .map(|rang| (rang, distance(rang)))
            .min_by(|(_, a), (_, b)| a.total_cmp(b))
            .map(|(rang, _)| rang)
    }
}

/// Parmi `nombre` cases de `taille`, qui commencent tous les `pas`, celles que touche l'intervalle de
/// `debut` à `fin`.
fn cases(debut: f32, fin: f32, pas: f32, taille: f32, nombre: usize) -> Range<usize> {
    if pas <= 0.0 {
        return 0..0;
    }
    // Un nombre négatif devient zéro.
    let mut premiere = (debut / pas).floor() as usize;
    if debut - premiere as f32 * pas >= taille {
        premiere += 1;
    }
    let derniere = ((fin / pas).ceil() as usize).min(nombre);
    premiere.min(derniere)..derniere
}

#[cfg(test)]
#[expect(
    clippy::single_range_in_vec_init,
    reason = "une zone touche souvent une seule plage"
)]
mod tests {
    use super::super::tests::{details, details_groupes, groupee, rect, tuiles};
    use super::*;

    #[test]
    fn la_zone_touche_des_plages_par_rangee() {
        // Une colonne : une seule plage, de la première ligne touchée à la dernière.
        let g = details(10_000);
        assert_eq!(g.dans(&rect(100.0, 45.0, 1.0, 50.0)), [1..4]);
        assert_eq!(g.dans(&rect(0.0, 60.0, 5.0, 30.0)), [2..3]);
        assert_eq!(g.dans(&rect(0.0, 299_990.0, 5.0, 500.0)), [9_999..10_000]);
        // Quatre tuiles de 123 px tous les 129 px : les colonnes 1 et 2 des rangées 0 et 1.
        let g = tuiles(10);
        assert_eq!(g.dans(&rect(200.0, 100.0, 100.0, 100.0)), [1..3, 5..7]);
        // Toutes les colonnes : les plages se suivent, et la dernière rangée est plus courte.
        assert_eq!(g.dans(&rect(0.0, 100.0, 510.0, 900.0)), [0..10]);
        assert_eq!(g.dans(&rect(260.0, 160.0, 50.0, 300.0)), [6..7]);
        // Commencée à gauche et au-dessus des éléments.
        assert_eq!(g.dans(&rect(-50.0, -50.0, 60.0, 60.0)), [0..1]);
    }

    #[test]
    fn une_zone_vide_ne_touche_rien() {
        let g = tuiles(10);
        assert_eq!(g.dans(&rect(10.0, 10.0, 0.0, 50.0)), []);
        assert_eq!(g.dans(&rect(10.0, 10.0, 50.0, 0.0)), []);
        assert_eq!(g.dans(&rect(f32::NAN, 10.0, 50.0, 50.0)), []);
        // Dans l'écart de deux colonnes, de deux rangées, à droite et sous les éléments.
        assert_eq!(g.dans(&rect(124.0, 10.0, 4.0, 500.0)), []);
        assert_eq!(g.dans(&rect(0.0, 151.0, 500.0, 4.0)), []);
        assert_eq!(g.dans(&rect(511.0, 0.0, 90.0, 900.0)), []);
        assert_eq!(g.dans(&rect(0.0, 470.0, 500.0, 50.0)), []);
        // Le bord commun ne touche pas.
        assert_eq!(g.dans(&rect(123.0, 0.0, 6.0, 50.0)), []);
        assert_eq!(Grille::default().dans(&rect(0.0, 0.0, 50.0, 50.0)), []);
        // Sans ces refus, les mêmes places comptent.
        assert_eq!(g.dans(&rect(122.0, 0.0, 8.0, 50.0)), [0..2]);
    }

    #[test]
    fn un_groupe_traverse_ne_compte_pas_son_en_tete() {
        // En-têtes à 0, 130 et 200 px, lignes à partir de 32 (trois), 162 (une) et 232 (six).
        let g = details_groupes();
        assert_eq!(g.dans(&rect(0.0, 131.0, 50.0, 30.0)), []);
        assert_eq!(g.dans(&rect(0.0, 100.0, 50.0, 140.0)), [2..5]);
        assert_eq!(g.dans(&rect(0.0, 0.0, 50.0, 412.0)), [0..10]);
        // Quatre colonnes ; la deuxième est vide dans le groupe d'un seul élément.
        let g = groupee();
        assert_eq!(g.dans(&rect(240.0, 40.0, 10.0, 130.0)), [1..2, 5..6]);
    }

    #[test]
    fn le_plus_proche_du_point() {
        let g = tuiles(10);
        let touches = [1..3, 5..7];
        assert_eq!(g.le_plus_proche(&touches, (0.0, 0.0)), Some(1));
        assert_eq!(g.le_plus_proche(&touches, (300.0, 200.0)), Some(6));
        assert_eq!(g.le_plus_proche(&touches, (0.0, 900.0)), Some(5));
        assert_eq!(g.le_plus_proche(&touches, (900.0, 10.0)), Some(2));
        assert_eq!(g.le_plus_proche(&[], (0.0, 0.0)), None);
    }
}
