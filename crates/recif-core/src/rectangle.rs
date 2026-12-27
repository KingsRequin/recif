//! Le rectangle de sélection à la souris (R832 à R834) : son départ, son pointeur, ce qu'il touche
//! d'une grille, et ce dont la liste défile quand il atteint le bord de la vue.
//!
//! Les points sont en pixels logiques, dans le repère du contenu, celui de
//! [`Grille`](crate::grille::Grille).

use std::ops::Range;

use crate::chrome::RectLogique;
use crate::depot::{BANDE_DE_DEFILEMENT, PAS_DE_DEFILEMENT};
use crate::grille::Grille;

/// Ce dont la liste défile au plus à chaque tic, le pointeur loin hors de la vue.
const PAS_LE_PLUS_GRAND: f32 = 60.0;

/// Ce que le rectangle fait des éléments touchés, toujours à partir du choix d'avant l'appui (R832).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModeRectangle {
    /// Eux seuls sont choisis.
    Remplacer,
    /// Ils quittent le choix d'avant, ou y entrent (Ctrl).
    Inverser,
    /// Ils s'ajoutent au choix d'avant (Maj).
    Ajouter,
}

impl ModeRectangle {
    /// Celui des touches tenues à l'appui ; Maj l'emporte sur Ctrl, comme au clic.
    pub fn des_touches(ctrl: bool, maj: bool) -> Self {
        match (ctrl, maj) {
            (_, true) => Self::Ajouter,
            (true, false) => Self::Inverser,
            (false, false) => Self::Remplacer,
        }
    }
}

/// Un rectangle en cours.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rectangle {
    depart: (f32, f32),
    pointeur: (f32, f32),
    mode: ModeRectangle,
}

/// Ce qu'un rectangle touche.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Touche {
    /// Les rangs, une plage par rangée ([`Grille::dans`]).
    pub rangs: Vec<Range<usize>>,
    /// Les éléments touchés les plus proches du départ et du pointeur ; `None` si rien n'est touché.
    pub bouts: Option<(usize, usize)>,
}

impl Rectangle {
    pub fn commencer(point: (f32, f32), mode: ModeRectangle) -> Self {
        Self {
            depart: point,
            pointeur: point,
            mode,
        }
    }

    pub fn mode(&self) -> ModeRectangle {
        self.mode
    }

    /// Le pointeur est maintenant à ce point.
    pub fn aller(&mut self, point: (f32, f32)) {
        self.pointeur = point;
    }

    /// Le contenu a glissé de `dy` vers le bas sous le rectangle : le départ le suit.
    pub fn decaler_le_depart(&mut self, dy: f32) {
        self.depart.1 += dy;
    }

    /// Sa place. Tiré tout droit, il garde 1 px d'épaisseur : il touche ce qu'il traverse.
    pub fn zone(&self) -> RectLogique {
        let (x, largeur) = etendue(self.depart.0, self.pointeur.0);
        let (y, hauteur) = etendue(self.depart.1, self.pointeur.1);
        RectLogique {
            x,
            y,
            largeur,
            hauteur,
        }
    }

    pub fn touche(&self, grille: &Grille) -> Touche {
        let rangs = grille.dans(&self.zone());
        let bouts = (grille.le_plus_proche(&rangs, self.depart))
            .zip(grille.le_plus_proche(&rangs, self.pointeur));
        Touche { rangs, bouts }
    }
}

impl Touche {
    pub fn contient(&self, rang: usize) -> bool {
        self.rangs.iter().any(|plage| plage.contains(&rang))
    }
}

/// Le début et la longueur de ce qui va de `a` à `b`, d'au moins 1 px.
fn etendue(a: f32, b: f32) -> (f32, f32) {
    (a.min(b), (a - b).abs().max(1.0))
}

/// Ce dont la liste défile à chaque tic (R834), le pointeur à `y` dans une vue haute de `hauteur` :
/// négatif vers le haut, zéro hors des bandes du bord. Hors de la vue, 1 px de plus par 2 px d'écart.
pub fn pas_au_bord(y: f32, hauteur: f32) -> f32 {
    if hauteur <= 0.0 {
        return 0.0;
    }
    let pas = |dehors: f32| (PAS_DE_DEFILEMENT + dehors.max(0.0) / 2.0).min(PAS_LE_PLUS_GRAND);
    let bande = BANDE_DE_DEFILEMENT.min(hauteur / 2.0);
    if y < bande {
        -pas(-y)
    } else if y >= hauteur - bande {
        pas(y - hauteur)
    } else {
        0.0
    }
}

#[cfg(test)]
#[expect(
    clippy::single_range_in_vec_init,
    reason = "une zone touche souvent une seule plage"
)]
mod tests {
    use super::*;
    use crate::grille::Forme;

    fn zone(r: &Rectangle) -> (f32, f32, f32, f32) {
        let z = r.zone();
        (z.x, z.y, z.largeur, z.hauteur)
    }

    #[test]
    fn la_zone_va_du_depart_au_pointeur() {
        let mut r = Rectangle::commencer((100.0, 200.0), ModeRectangle::Remplacer);
        r.aller((150.0, 230.0));
        assert_eq!(zone(&r), (100.0, 200.0, 50.0, 30.0));
        r.aller((60.0, 190.0));
        assert_eq!(zone(&r), (60.0, 190.0, 40.0, 10.0));
        // Tout droit : 1 px d'épaisseur.
        r.aller((160.0, 200.0));
        assert_eq!(zone(&r), (100.0, 200.0, 60.0, 1.0));
        // Le contenu a poussé : le départ suit, le pointeur reste.
        r.aller((150.0, 260.0));
        r.decaler_le_depart(30.0);
        assert_eq!(zone(&r), (100.0, 230.0, 50.0, 30.0));
    }

    #[test]
    fn les_bouts_vont_du_depart_au_pointeur() {
        let grille = Grille::nouvelle(Forme::details(400.0), 10, &[]);
        let mut r = Rectangle::commencer((10.0, 200.0), ModeRectangle::Remplacer);
        r.aller((50.0, 70.0));
        let touche = r.touche(&grille);
        assert_eq!(touche.rangs, [2..7]);
        assert_eq!(touche.bouts, Some((6, 2)));
        r.aller((600.0, 200.0));
        let mut dehors = Rectangle::commencer((10.0, 400.0), ModeRectangle::Remplacer);
        dehors.aller((50.0, 500.0));
        assert_eq!(dehors.touche(&grille), Touche::default());
    }

    #[test]
    fn les_touches_disent_le_mode() {
        let mode = ModeRectangle::des_touches;
        assert_eq!(mode(false, false), ModeRectangle::Remplacer);
        assert_eq!(mode(true, false), ModeRectangle::Inverser);
        assert_eq!(mode(false, true), ModeRectangle::Ajouter);
        assert_eq!(mode(true, true), ModeRectangle::Ajouter);
    }

    #[test]
    fn le_pas_au_bord() {
        // Vue de 400 px : rien au milieu, 10 px dans les bandes de 30.
        assert_eq!(pas_au_bord(200.0, 400.0), 0.0);
        assert_eq!(pas_au_bord(30.0, 400.0), 0.0);
        assert_eq!(pas_au_bord(29.0, 400.0), -10.0);
        assert_eq!(pas_au_bord(0.0, 400.0), -10.0);
        assert_eq!(pas_au_bord(369.0, 400.0), 0.0);
        assert_eq!(pas_au_bord(370.0, 400.0), 10.0);
        // Dehors, de plus en plus vite, 60 px au plus.
        assert_eq!(pas_au_bord(-20.0, 400.0), -20.0);
        assert_eq!(pas_au_bord(420.0, 400.0), 20.0);
        assert_eq!(pas_au_bord(-300.0, 400.0), -60.0);
        assert_eq!(pas_au_bord(700.0, 400.0), 60.0);
        // Une vue plus basse que deux bandes se partage en son milieu ; sans hauteur, rien.
        assert_eq!(pas_au_bord(19.0, 40.0), -10.0);
        assert_eq!(pas_au_bord(20.0, 40.0), 10.0);
        assert_eq!(pas_au_bord(5.0, 0.0), 0.0);
    }
}
