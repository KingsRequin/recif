//! La liste pendant qu'un rectangle s'y tire, et ce qui éteint le survol.

use super::Liste;

impl Liste {
    /// Son défilement.
    pub fn haut(&self) -> f32 {
        self.haut
    }

    /// Refait les cellules des éléments dont `change` désigne le rang.
    pub fn rafraichir_les_rangs(&self, change: impl Fn(usize) -> bool) {
        let a_refaire: Vec<usize> = {
            let d = self.modele.donnees.borrow();
            let montree = |&i: &usize| d.reserve.rang(i).is_some_and(&change);
            (0..d.reserve.taille()).filter(montree).collect()
        };
        for i in a_refaire {
            self.modele.notify.row_changed(i);
        }
    }

    /// Rien n'est survolé tant que le fond est tenu, qu'un rectangle se tire, ou qu'un menu couvre la
    /// liste (faux) ; puis l'élément sous le pointeur l'est de nouveau (vrai).
    pub fn laisser_survoler(&mut self, oui: bool) {
        self.sans_survol = !oui;
        self.survoler();
    }
}
