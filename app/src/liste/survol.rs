//! Le survol de la liste (R859) : l'élément sous le pointeur, que le pointeur ait bougé ou que la
//! liste ait défilé sous lui. Slint ne revoit ce qui est survolé qu'à un geste de la souris, et
//! laisserait le voile sur l'élément parti ; le Rust, lui, sait où est chacun.

use super::reserve::suivre_l_element;
use crate::contenu::Ecart;

/// L'élément survolé, celui que le pointeur vient de quitter, et si c'est lui qui a bougé.
#[derive(Debug, Default)]
pub struct Survol {
    rang: Option<usize>,
    quitte: Option<usize>,
    par_le_pointeur: bool,
}

impl Survol {
    /// L'élément de ce rang est maintenant sous le pointeur, qui a bougé (`par_le_pointeur`), ou
    /// sous lequel la liste a bougé. Rend les rangs dont l'aspect change.
    pub fn passer(&mut self, rang: Option<usize>, par_le_pointeur: bool) -> Vec<usize> {
        if rang == self.rang {
            return Vec::new();
        }
        let avant = std::mem::replace(&mut self.rang, rang);
        self.quitte = avant;
        self.par_le_pointeur = par_le_pointeur;
        avant.into_iter().chain(rang).collect()
    }

    /// Rejoue les changements des entrées : le survol suit son élément.
    pub fn rejouer(&mut self, ecarts: &[Ecart]) {
        self.rang = self.rang.and_then(|rang| suivre_l_element(rang, ecarts));
        self.quitte = None;
    }

    /// L'élément survolé.
    pub fn rang(&self) -> Option<usize> {
        self.rang
    }

    pub fn est_sur(&self, rang: usize) -> bool {
        self.rang == Some(rang)
    }

    /// Le voile de cet élément vient ou part en fondu : c'est le pointeur qui a bougé. Quand c'est la
    /// liste, il change d'un coup : aucun fondu ne commence, ni n'ajoute ses images à celles du
    /// défilement. Un fondu déjà parti finit ses 120 ms, même si sa cellule passe à un autre élément :
    /// Slint ne relit `enabled` que quand la couleur visée change.
    pub fn est_en_fondu(&self, rang: usize) -> bool {
        self.par_le_pointeur && (self.est_sur(rang) || self.quitte == Some(rang))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_pointeur_laisse_un_fondu_derriere_lui() {
        let mut s = Survol::default();
        assert_eq!(s.passer(Some(3), true), [3]);
        assert_eq!(s.passer(Some(4), true), [3, 4]);
        assert!(s.est_sur(4) && !s.est_sur(3));
        assert!(s.est_en_fondu(3) && s.est_en_fondu(4) && !s.est_en_fondu(5));
        // Sur le même élément, rien ne change.
        assert!(s.passer(Some(4), true).is_empty());
        assert_eq!(s.passer(None, true), [4]);
        assert!(!s.est_sur(4) && s.est_en_fondu(4));
    }

    #[test]
    fn un_defilement_change_le_voile_d_un_coup() {
        let mut s = Survol::default();
        s.passer(Some(3), true);
        assert_eq!(s.passer(Some(5), false), [3, 5]);
        assert!(s.est_sur(5) && !s.est_en_fondu(3) && !s.est_en_fondu(5));
        assert_eq!(s.passer(None, false), [5]);
        assert!(!s.est_en_fondu(5));
    }

    #[test]
    fn le_survol_suit_son_element() {
        let mut s = Survol::default();
        s.passer(Some(3), true);
        s.passer(Some(5), true);
        s.rejouer(&[Ecart::Ajoute(0), Ecart::Retire(2)]);
        assert!(s.est_sur(5) && !s.est_en_fondu(3));
        s.rejouer(&[Ecart::Ajoute(5)]);
        assert!(s.est_sur(6));
        s.rejouer(&[Ecart::Retire(6)]);
        assert!(!s.est_sur(6));
    }
}
