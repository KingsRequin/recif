//! Le repère d'une liste dont les éléments changent de place (R813) : un autre genre de vue, une autre
//! largeur. L'élément du curseur s'il se voit, sinon le premier visible, reste à la même hauteur à
//! l'écran.

use recif_core::grille::Grille;

/// L'élément qui reste en place, et sa hauteur dans la vue.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Repere {
    rang: usize,
    y: f32,
    /// Le curseur quand il a été pris, et le défilement qu'il a donné : tant que ni l'un ni l'autre
    /// n'a bougé, il resert. Revenir à la vue ou à la largeur d'avant ramène ainsi où l'on était.
    curseur: Option<usize>,
    haut: f32,
}

impl Repere {
    /// Celui d'une vue haute de `hauteur`, défilée à `haut`.
    pub fn nouveau(grille: &Grille, haut: f32, hauteur: f32, curseur: Option<usize>) -> Self {
        let visibles = grille.visibles(haut, hauteur);
        let rang = curseur
            .filter(|rang| visibles.contains(rang))
            .unwrap_or(visibles.start);
        Self {
            rang,
            y: grille.place(rang).y - haut,
            curseur,
            haut,
        }
    }

    /// Vrai si, depuis, rien d'autre que lui n'a fait défiler la vue, ni le curseur bougé.
    pub fn vaut_encore(&self, haut: f32, curseur: Option<usize>) -> bool {
        self.haut == haut && self.curseur == curseur
    }

    /// Le défilement qui le remet à sa hauteur, sans dépasser le contenu.
    pub fn reposer(&mut self, grille: &Grille, hauteur: f32) -> f32 {
        let haut = grille.place(self.rang).y - self.y;
        // Une place qui n'a pas bougé ne se borne pas : une fenêtre neuve se croit trop haute, et la
        // sienne se redonnera à la première image (R727).
        if haut != self.haut {
            self.haut = grille.borner(haut, hauteur);
        }
        self.haut
    }
}

#[cfg(test)]
mod tests {
    use recif_core::grille::Forme;

    use super::*;

    const HAUTEUR: f32 = 600.0;

    fn details() -> Grille {
        Grille::nouvelle(Forme::details(960.0), 1000, &[])
    }

    /// Quatre par rangée à 960 px, deux à 480 px.
    fn compacte(largeur: f32) -> Grille {
        Grille::nouvelle(Forme::compacte(largeur), 1000, &[])
    }

    #[test]
    fn le_curseur_visible_reste_a_sa_hauteur() {
        // La ligne 105, à 150 px du haut.
        let mut r = Repere::nouveau(&details(), 3000.0, HAUTEUR, Some(105));
        let haut = r.reposer(&compacte(960.0), HAUTEUR);
        assert_eq!(compacte(960.0).place(105).y - haut, 150.0);
    }

    #[test]
    fn sinon_le_premier_visible() {
        for curseur in [None, Some(3), Some(400)] {
            // La ligne 100, coupée de 10 px.
            let mut r = Repere::nouveau(&details(), 3010.0, HAUTEUR, curseur);
            let haut = r.reposer(&compacte(960.0), HAUTEUR);
            assert_eq!(compacte(960.0).place(100).y - haut, -10.0, "{curseur:?}");
        }
    }

    #[test]
    fn aux_bords_la_vue_reste_dans_le_contenu() {
        let mut haut = Repere::nouveau(&details(), 0.0, HAUTEUR, Some(15));
        assert_eq!(haut.reposer(&compacte(960.0), HAUTEUR), 0.0);
        let fin = details().borner(f32::INFINITY, HAUTEUR);
        let mut bas = Repere::nouveau(&details(), fin, HAUTEUR, Some(985));
        let compacte = compacte(960.0);
        let place = bas.reposer(&compacte, HAUTEUR);
        assert!(place <= compacte.hauteur() - HAUTEUR);
    }

    #[test]
    fn revenir_a_la_largeur_d_avant_ramene_ou_l_on_etait() {
        let (large, etroite) = (compacte(960.0), compacte(480.0));
        let depart = 26.0 * 20.0 + 5.0;
        let mut r = Repere::nouveau(&large, depart, HAUTEUR, Some(83));
        let mut haut = depart;
        for _ in 0..10 {
            haut = r.reposer(&etroite, HAUTEUR);
            assert!(r.vaut_encore(haut, Some(83)));
            haut = r.reposer(&large, HAUTEUR);
        }
        assert_eq!(haut, depart);
        // La molette ou un autre curseur en demandent un autre.
        assert!(!r.vaut_encore(haut + 48.0, Some(83)));
        assert!(!r.vaut_encore(haut, Some(84)));
    }

    #[test]
    fn en_details_la_largeur_ne_change_rien() {
        // Même hors de portée d'une vue qui se croit trop haute.
        let mut r = Repere::nouveau(&details(), 29_900.0, HAUTEUR, None);
        let plus_etroite = Grille::nouvelle(Forme::details(500.0), 1000, &[]);
        assert_eq!(r.reposer(&plus_etroite, HAUTEUR), 29_900.0);
    }
}
