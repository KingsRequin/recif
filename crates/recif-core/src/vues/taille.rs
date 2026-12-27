//! La taille des miniatures, et la molette qui la change.

/// La largeur d'une miniature, en pixels logiques.
pub const MINI_MIN: u16 = 96;
pub const MINI_MAX: u16 = 260;
pub const MINI_AU_DEPART: u16 = 132;

/// Ce qu'un cran de Ctrl+molette ajoute à la largeur.
const PAS: i32 = 12;
/// Un cran de molette, en pixels logiques de défilement.
const CRAN: f32 = 60.0;

/// `mini`, dans ce que les miniatures permettent.
pub fn borner_la_mini(mini: u16) -> u16 {
    mini.clamp(MINI_MIN, MINI_MAX)
}

/// La largeur `mini` après des crans de molette (positifs : on agrandit).
pub fn apres_des_crans(mini: u16, crans: i32) -> u16 {
    let voulue = crans.saturating_mul(PAS).saturating_add(i32::from(mini));
    borner_la_mini(u16::try_from(voulue.max(0)).unwrap_or(u16::MAX))
}

/// Les crans d'une molette, ou d'un pavé tactile dont les petits pas s'ajoutent jusqu'à en faire un.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Crans {
    reste: f32,
}

impl Crans {
    /// La molette a tourné de `delta` pixels : les crans entiers que cela fait.
    pub fn ajouter(&mut self, delta: f32) -> i32 {
        if !delta.is_finite() {
            return 0;
        }
        let somme = self.reste + delta;
        let crans = (somme / CRAN).trunc();
        self.reste = somme - crans * CRAN;
        crans as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_molette_s_arrete_a_96_et_260() {
        assert_eq!(apres_des_crans(132, 1), 144);
        assert_eq!(apres_des_crans(132, -2), 108);
        assert_eq!(apres_des_crans(252, 1), 260);
        assert_eq!(apres_des_crans(260, 5), 260);
        assert_eq!(apres_des_crans(260, -1), 248);
        assert_eq!(apres_des_crans(100, -1), 96);
        assert_eq!(apres_des_crans(96, -400), 96);
        assert_eq!(apres_des_crans(96, i32::MAX), 260);
        assert_eq!(apres_des_crans(96, i32::MIN), 96);
        assert_eq!((borner_la_mini(0), borner_la_mini(1000)), (96, 260));
    }

    #[test]
    fn un_pave_tactile_cumule_ses_petits_pas() {
        let mut crans = Crans::default();
        let faits: Vec<i32> = (0..8).map(|_| crans.ajouter(15.0)).collect();
        assert_eq!(faits, [0, 0, 0, 1, 0, 0, 0, 1]);
        // Un pas qui dépasse garde son reste ; dans l'autre sens, il se rattrape d'abord.
        assert_eq!(crans.ajouter(70.0), 1);
        assert_eq!(crans.ajouter(-60.0), 0);
        assert_eq!(crans.ajouter(-10.0), -1);
        // Une molette qui en fait plusieurs d'un coup.
        assert_eq!(Crans::default().ajouter(-180.0), -3);
        assert_eq!(Crans::default().ajouter(f32::NAN), 0);
    }
}
