//! Où en est la mise en réserve d'une fenêtre (voir `Vie::mettre_en_reserve`).

use recif_core::place::Rect;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reserve {
    /// Aucune en cours.
    Aucune,
    /// Fermée, cachée comme toute fenêtre : la transition de Windows joue (voir
    /// `fenetres::ATTENTE_TRANSITION`). Une demande la montre telle quelle.
    Attendue,
    /// Discrète et rapetissée, elle attend sa peinture ; le rectangle à lui rendre une fois
    /// cachée. Les demandes attendent.
    EnCours(Rect),
}

impl Reserve {
    /// Vrai si les demandes attendent la fin de la réserve : la fenêtre se peint rapetissée et
    /// sera resservie. Pendant la transition de fermeture, une demande la montre telle quelle.
    pub(super) fn retient_les_demandes(self) -> bool {
        matches!(self, Reserve::EnCours(_))
    }

    /// Sort de l'attente de la transition de fermeture : vrai si la fenêtre y était. Montrée par
    /// une demande, sa réserve est abandonnée (et sa minuterie à arrêter) ; à la fin de la
    /// transition, sa réserve commence. Faux si une demande l'a déjà montrée.
    pub(super) fn sortir_de_l_attente(&mut self) -> bool {
        let attendue = *self == Reserve::Attendue;
        if attendue {
            *self = Reserve::Aucune;
        }
        attendue
    }

    /// La fenêtre rapetissée s'est peinte, ou le délai est passé : le rectangle à lui rendre,
    /// une seule fois (la peinture et la minuterie peuvent arriver toutes deux).
    pub(super) fn finir(&mut self) -> Option<Rect> {
        let Reserve::EnCours(rect) = *self else {
            return None;
        };
        *self = Reserve::Aucune;
        Some(rect)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserve_demande_pendant_l_attente_de_la_transition() {
        // Fermée, la dernière fenêtre attend la fin de la transition : une demande ne l'attend
        // pas, la montre telle quelle et abandonne sa réserve ; la fin de la transition n'y
        // fait plus rien.
        let mut reserve = Reserve::Attendue;
        assert!(!reserve.retient_les_demandes());
        assert!(reserve.sortir_de_l_attente(), "montrée par la demande");
        assert_eq!(reserve, Reserve::Aucune);
        assert!(
            !reserve.sortir_de_l_attente(),
            "fin de la transition sans effet"
        );
        assert_eq!(reserve.finir(), None);
    }

    #[test]
    fn reserve_fermeture_puis_fin_de_la_reserve() {
        let rect = Rect {
            gauche: -1947,
            haut: -2111,
            droite: 1915,
            bas: 11,
        };
        // Fermée : la transition joue, puis la réserve commence.
        let mut reserve = Reserve::Attendue;
        assert!(reserve.sortir_de_l_attente(), "fin de la transition");
        reserve = Reserve::EnCours(rect);
        // Rapetissée, elle se peint : les demandes attendent, et ne la montrent pas.
        assert!(reserve.retient_les_demandes());
        assert!(!reserve.sortir_de_l_attente());
        assert_eq!(reserve, Reserve::EnCours(rect));
        // Peinte : son rectangle lui est rendu une seule fois, même si la minuterie suit.
        assert_eq!(reserve.finir(), Some(rect));
        assert_eq!(reserve, Reserve::Aucune);
        assert!(!reserve.retient_les_demandes());
        assert_eq!(reserve.finir(), None);
    }
}
