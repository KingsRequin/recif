//! Le choix d'un rectangle tiré à la souris (R832).

use super::{Selection, repere};
use crate::entree::Entree;
use crate::rectangle::{ModeRectangle, Touche};

impl Selection {
    /// Le choix que donne un rectangle qui touche ces éléments de `liste`, à partir de celui
    /// d'`avant` l'appui : reculer rend ce qu'il avait. L'ancre va à l'élément touché le plus
    /// proche du départ, le curseur au plus proche du pointeur ; sans élément touché, ils restent
    /// où ils étaient.
    pub fn appliquer_rectangle(
        &mut self,
        avant: &Selection,
        liste: &[Entree],
        touche: &Touche,
        mode: ModeRectangle,
    ) {
        self.clone_from(avant);
        if mode == ModeRectangle::Remplacer {
            self.vider();
        }
        for e in (touche.rangs.iter()).flat_map(|plage| {
            let fin = plage.end.min(liste.len());
            &liste[plage.start.min(fin)..fin]
        }) {
            if mode != ModeRectangle::Inverser || !self.oublier(&e.nom) {
                self.choisir(e);
            }
        }
        if let Some((depart, pointeur)) = touche.bouts
            && depart.max(pointeur) < liste.len()
        {
            self.ancre = Some(repere(liste, depart));
            self.curseur = Some(repere(liste, pointeur));
        }
    }
}

#[cfg(test)]
#[expect(
    clippy::single_range_in_vec_init,
    reason = "une zone touche souvent une seule plage"
)]
mod tests {
    use super::super::tests::{CTRL, RIEN, choisis, liste};
    use super::*;

    fn touche(rangs: &[std::ops::Range<usize>], bouts: (usize, usize)) -> Touche {
        Touche {
            rangs: rangs.to_vec(),
            bouts: Some(bouts),
        }
    }

    #[test]
    fn remplacer_inverser_ajouter() {
        let l = liste(&["a", "b", "c", "d", "e", "f"]);
        let mut avant = Selection::new();
        avant.cliquer(&l, 1, RIEN);
        avant.cliquer(&l, 5, CTRL);
        // Tiré de « e » vers « b », sans toucher « c ».
        let touche = touche(&[1..2, 3..5], (4, 1));
        for (mode, attendu) in [
            (ModeRectangle::Remplacer, vec!["b", "d", "e"]),
            (ModeRectangle::Inverser, vec!["d", "e", "f"]),
            (ModeRectangle::Ajouter, vec!["b", "d", "e", "f"]),
        ] {
            let mut s = avant.clone();
            s.appliquer_rectangle(&avant, &l, &touche, mode);
            assert_eq!(choisis(&s), attendu, "{mode:?}");
            assert_eq!(s.curseur(&l), Some(1), "{mode:?}");
            assert!(s.somme_coherente(), "{mode:?}");
            assert_ne!(s.revision(), avant.revision(), "{mode:?}");
            // L'ancre est au départ : Maj+flèche étend depuis là.
            s.aller_a(&l, 2, true);
            assert_eq!(choisis(&s), ["c", "d", "e"], "{mode:?}");
        }
    }

    #[test]
    #[ignore = "une mesure, pas une vérification"]
    fn dix_mille_elements() {
        use crate::grille::{Forme, Grille};
        use crate::rectangle::Rectangle;

        let l: Vec<Entree> = (0..10_000)
            .map(|i| Entree {
                nom: format!("Capture d'écran {i:05}.png").into(),
                ..Entree::default()
            })
            .collect();
        let mut avant = Selection::new();
        avant.tout(&l);
        for (vue, forme) in [
            ("Détails", Forme::details(1200.0)),
            ("miniatures", Forme::miniatures(1200.0, 132)),
        ] {
            let grille = Grille::nouvelle(forme, l.len(), &[]);
            for mode in [
                ModeRectangle::Remplacer,
                ModeRectangle::Inverser,
                ModeRectangle::Ajouter,
            ] {
                let mut s = avant.clone();
                let mut rectangle = Rectangle::commencer((10.0, 0.0), mode);
                // Tous touchés, moins une colonne de miniatures.
                rectangle.aller((1000.0, grille.hauteur()));
                let debut = std::time::Instant::now();
                for _ in 0..100 {
                    s.appliquer_rectangle(&avant, &l, &rectangle.touche(&grille), mode);
                }
                println!("{vue}, {mode:?} : {:?} par pas", debut.elapsed() / 100);
            }
        }
    }

    #[test]
    fn reculer_rend_le_choix_d_avant() {
        let l = liste(&["a", "b", "c", "d"]);
        let mut avant = Selection::new();
        avant.cliquer(&l, 0, RIEN);
        avant.cliquer(&l, 2, CTRL);
        for mode in [ModeRectangle::Inverser, ModeRectangle::Ajouter] {
            let mut s = avant.clone();
            s.appliquer_rectangle(&avant, &l, &touche(&[0..4], (0, 3)), mode);
            assert_eq!(s.curseur(&l), Some(3), "{mode:?}");
            s.appliquer_rectangle(&avant, &l, &touche(&[3..4], (3, 3)), mode);
            assert_eq!(choisis(&s), ["a", "c", "d"], "{mode:?}");
            s.appliquer_rectangle(&avant, &l, &Touche::default(), mode);
            assert!(s.meme_choix(&avant), "{mode:?}");
        }
        // Remplacer sans rien toucher vide le choix, le curseur où il était.
        let mut s = avant.clone();
        s.appliquer_rectangle(&avant, &l, &Touche::default(), ModeRectangle::Remplacer);
        assert_eq!((choisis(&s).len(), s.curseur(&l)), (0, Some(2)));
        // Des rangs d'une liste plus longue sont ignorés.
        s.appliquer_rectangle(
            &avant,
            &l,
            &touche(&[2..9], (2, 8)),
            ModeRectangle::Remplacer,
        );
        assert_eq!(choisis(&s), ["c", "d"]);
    }
}
