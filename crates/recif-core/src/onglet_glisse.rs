//! Où tombe un onglet qu'on glisse : dans une rangée, sur la carte d'en face, hors de la fenêtre,
//! ou nulle part (R625). Tout en pixels logiques de la fenêtre.

use crate::chrome::RectLogique;
use crate::disposition::Cote;

/// L'épaisseur du repère, qui tient entre deux onglets, et sa hauteur.
pub const REPERE: (f32, f32) = (2.0, 26.0);
/// Du haut de la bande au haut du repère, centré sur les languettes.
const HAUT_DU_REPERE: f32 = 10.0;

/// Un panneau qui se voit : la bande de ses onglets, ce qui se voit de chacun d'eux (vide pour
/// celui que la bande cache), et sa carte.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RangeeVisee {
    pub bande: RectLogique,
    pub onglets: Vec<RectLogique>,
    pub carte: RectLogique,
}

/// Où tomberait l'onglet lâché là.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chute {
    /// Dans la rangée de ce côté, avant l'onglet de ce rang ; au bout, leur nombre.
    Rang(Cote, usize),
    /// Hors de la fenêtre.
    Dehors,
    /// Là où rien ne le reçoit : il reste où il est.
    Nulle,
}

fn contient(r: &RectLogique, x: f32, y: f32) -> bool {
    (r.x..r.x + r.largeur).contains(&x) && (r.y..r.y + r.hauteur).contains(&y)
}

impl RangeeVisee {
    /// Le rang où s'insère un onglet lâché à l'abscisse `x` : il change au milieu d'un onglet.
    fn rang(&self, x: f32) -> usize {
        let passes = |o: &&RectLogique| o.x + o.largeur / 2.0 <= x;
        self.onglets.iter().take_while(passes).count()
    }

    /// Le coin haut gauche du repère de ce rang : juste avant son onglet, ou après le dernier, sans
    /// sortir de la bande.
    pub fn repere(&self, rang: usize) -> (f32, f32) {
        let x = match (self.onglets.get(rang), self.onglets.last()) {
            (Some(suivant), _) => suivant.x - REPERE.0,
            (None, Some(dernier)) => dernier.x + dernier.largeur,
            (None, None) => self.bande.x,
        };
        let bout = self.bande.x + self.bande.largeur - REPERE.0;
        (x.min(bout).max(self.bande.x), self.bande.y + HAUT_DU_REPERE)
    }
}

/// Où tomberait, au point (`x`, `y`) d'une fenêtre de taille `fenetre`, un onglet du panneau
/// `depuis`. `rangees` vont par le rang de leur côté ; aucune pour un panneau qui ne se voit pas.
/// La carte d'en face reçoit au bout de sa rangée ; la sienne, rien.
pub fn chute(
    rangees: &[Option<RangeeVisee>; 2],
    fenetre: (f32, f32),
    depuis: Cote,
    x: f32,
    y: f32,
) -> Chute {
    let entiere = RectLogique {
        largeur: fenetre.0,
        hauteur: fenetre.1,
        ..RectLogique::default()
    };
    if !contient(&entiere, x, y) {
        return Chute::Dehors;
    }
    for cote in Cote::TOUS {
        let Some(rangee) = &rangees[cote.rang()] else {
            continue;
        };
        if contient(&rangee.bande, x, y) {
            return Chute::Rang(cote, rangee.rang(x));
        }
        if cote != depuis && contient(&rangee.carte, x, y) {
            return Chute::Rang(cote, rangee.onglets.len());
        }
    }
    Chute::Nulle
}

#[cfg(test)]
mod tests {
    use super::*;

    const FENETRE: (f32, f32) = (1000.0, 600.0);

    fn rect(x: f32, y: f32, largeur: f32, hauteur: f32) -> RectLogique {
        RectLogique {
            x,
            y,
            largeur,
            hauteur,
        }
    }

    /// Une rangée d'onglets de 100 px tous les 102 px, à partir de `x`, sur sa carte.
    fn rangee(x: f32, combien: usize) -> Option<RangeeVisee> {
        let onglet = |i| rect(x + 102.0 * i as f32, 6.0, 100.0, 34.0);
        Some(RangeeVisee {
            bande: rect(x, 0.0, 450.0, 40.0),
            onglets: (0..combien).map(onglet).collect(),
            carte: rect(x, 40.0, 450.0, 550.0),
        })
    }

    /// Trois onglets à gauche, deux à droite ; celui qu'on glisse est à gauche.
    fn lache(x: f32, y: f32) -> Chute {
        let rangees = [rangee(20.0, 3), rangee(500.0, 2)];
        chute(&rangees, FENETRE, Cote::Premier, x, y)
    }

    #[test]
    fn le_rang_tourne_au_milieu_d_un_onglet() {
        let premier = |rang| Chute::Rang(Cote::Premier, rang);
        assert_eq!(lache(20.0, 20.0), premier(0));
        assert_eq!(lache(69.9, 20.0), premier(0));
        assert_eq!(lache(70.0, 20.0), premier(1));
        assert_eq!(lache(171.9, 39.9), premier(1));
        assert_eq!(lache(172.0, 0.0), premier(2));
        // Après le dernier, jusqu'au bout de la bande.
        assert_eq!(lache(469.0, 20.0), premier(3));
        assert_eq!(lache(500.0, 20.0), Chute::Rang(Cote::Second, 0));
    }

    #[test]
    fn les_onglets_que_la_bande_cache_gardent_leur_rang() {
        // Le premier a glissé à gauche de la bande, le dernier est au-delà de son bout.
        let onglets = vec![
            rect(20.0, 6.0, 0.0, 34.0),
            rect(20.0, 6.0, 60.0, 34.0),
            rect(90.0, 6.0, 0.0, 34.0),
        ];
        let visee = RangeeVisee {
            bande: rect(20.0, 0.0, 65.0, 40.0),
            onglets,
            carte: RectLogique::default(),
        };
        let a = |x| {
            chute(
                &[Some(visee.clone()), None],
                FENETRE,
                Cote::Premier,
                x,
                20.0,
            )
        };
        assert_eq!(a(20.0), Chute::Rang(Cote::Premier, 1));
        assert_eq!(a(84.0), Chute::Rang(Cote::Premier, 2));
        // Le repère reste dans la bande.
        assert_eq!(visee.repere(0).0, 20.0);
        assert_eq!(visee.repere(3).0, 83.0);
    }

    #[test]
    fn sur_la_carte_d_en_face_au_bout() {
        assert_eq!(lache(700.0, 300.0), Chute::Rang(Cote::Second, 2));
    }

    #[test]
    fn sur_sa_propre_carte_rien() {
        assert_eq!(lache(200.0, 300.0), Chute::Nulle);
        // Entre les deux panneaux, sous eux, et dans la barre latérale non plus.
        assert_eq!(lache(480.0, 300.0), Chute::Nulle);
        assert_eq!(lache(200.0, 595.0), Chute::Nulle);
        assert_eq!(lache(5.0, 300.0), Chute::Nulle);
        // Un panneau qui ne se voit pas ne reçoit rien.
        let seul = [rangee(20.0, 1), None];
        let a_droite = chute(&seul, FENETRE, Cote::Premier, 700.0, 300.0);
        assert_eq!(a_droite, Chute::Nulle);
    }

    #[test]
    fn hors_de_la_fenetre_dehors() {
        for (x, y) in [(-1.0, 20.0), (20.0, -1.0), (1000.0, 20.0), (200.0, 600.0)] {
            assert_eq!(lache(x, y), Chute::Dehors, "({x}, {y})");
        }
        assert_ne!(lache(0.0, 0.0), Chute::Dehors);
    }

    #[test]
    fn le_repere_se_tient_entre_deux_onglets() {
        let visee = rangee(20.0, 3).unwrap();
        assert_eq!(visee.repere(0), (20.0, 10.0), "au bord de la bande");
        assert_eq!(visee.repere(1), (120.0, 10.0));
        assert_eq!(visee.repere(3), (324.0, 10.0), "après le dernier");
        assert_eq!(rangee(20.0, 0).unwrap().repere(0), (20.0, 10.0));
    }
}
