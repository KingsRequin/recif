//! Les onglets d'un panneau : une rangée ordonnée, jamais vide, dont un seul est actif.

/// Une rangée d'onglets. Elle n'est jamais vide : le dernier onglet ne se ferme pas ici, c'est
/// la fenêtre qui se ferme à sa place.
#[derive(Debug, Clone)]
pub struct Onglets<T> {
    elements: Vec<T>,
    actif: usize,
}

impl<T> Onglets<T> {
    /// Une rangée d'un seul onglet, actif.
    pub fn new(premier: T) -> Self {
        Self {
            elements: vec![premier],
            actif: 0,
        }
    }

    /// Le nombre d'onglets (au moins un).
    pub fn nombre(&self) -> usize {
        self.elements.len()
    }

    /// Le rang de l'onglet actif.
    pub fn actif(&self) -> usize {
        self.actif
    }

    pub fn courant(&self) -> &T {
        &self.elements[self.actif]
    }

    pub fn courant_mut(&mut self) -> &mut T {
        &mut self.elements[self.actif]
    }

    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.elements.iter()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.elements.iter_mut()
    }

    /// Ajoute un onglet au bout de la rangée et l'active (Ctrl+T, « + »).
    pub fn ouvrir(&mut self, onglet: T) {
        self.elements.push(onglet);
        self.actif = self.elements.len() - 1;
    }

    /// Pose `onglet` au rang `rang`, ou au bout s'il est au-delà, et l'active (un onglet rouvert,
    /// ou venu d'ailleurs).
    pub fn inserer(&mut self, rang: usize, onglet: T) {
        let rang = rang.min(self.elements.len());
        self.elements.insert(rang, onglet);
        self.actif = rang;
    }

    /// Met l'onglet de rang `de` au rang `vers`, ou au bout s'il est au-delà ; l'actif reste le même
    /// onglet. Un onglet qui n'existe pas ne bouge pas.
    pub fn deplacer(&mut self, de: usize, vers: usize) {
        if de >= self.elements.len() {
            return;
        }
        let vers = vers.min(self.elements.len() - 1);
        let onglet = self.elements.remove(de);
        self.elements.insert(vers, onglet);
        self.actif = match self.actif {
            actif if actif == de => vers,
            actif => {
                let sans_lui = actif - usize::from(actif > de);
                sans_lui + usize::from(sans_lui >= vers)
            }
        };
    }

    /// La rangée disparaît ; reste son onglet actif.
    pub fn en_courant(mut self) -> T {
        self.elements.swap_remove(self.actif)
    }

    /// Active l'onglet de rang `i` ; un rang hors de la rangée ne change rien.
    pub fn activer(&mut self, i: usize) {
        if i < self.elements.len() {
            self.actif = i;
        }
    }

    /// Ferme l'onglet de rang `i` et le rend. Fermer l'onglet actif active son voisin de
    /// droite, ou de gauche s'il était le dernier (comme Chrome). Rend `None`, sans rien
    /// fermer, pour un rang hors de la rangée ou pour le seul onglet.
    pub fn fermer(&mut self, i: usize) -> Option<T> {
        if i >= self.elements.len() || self.elements.len() == 1 {
            return None;
        }
        let ferme = self.elements.remove(i);
        // Un onglet fermé avant l'actif le décale d'un rang ; l'actif fermé laisse sa place à
        // son voisin de droite, ou au nouveau dernier.
        if i < self.actif {
            self.actif -= 1;
        }
        self.actif = self.actif.min(self.elements.len() - 1);
        Some(ferme)
    }

    /// Ctrl+Tab : l'onglet suivant, le premier après le dernier.
    pub fn suivant(&mut self) {
        self.actif = (self.actif + 1) % self.elements.len();
    }

    /// Ctrl+Maj+Tab : l'onglet précédent, le dernier avant le premier.
    pub fn precedent(&mut self) {
        let n = self.elements.len();
        self.actif = (self.actif + n - 1) % n;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn abc() -> Onglets<&'static str> {
        let mut o = Onglets::new("A");
        o.ouvrir("B");
        o.ouvrir("C");
        o
    }

    fn noms(o: &Onglets<&'static str>) -> Vec<&'static str> {
        o.iter().copied().collect()
    }

    #[test]
    fn un_onglet_au_depart() {
        let o = Onglets::new("A");
        assert_eq!(o.nombre(), 1);
        assert_eq!(o.actif(), 0);
        assert_eq!(*o.courant(), "A");
    }

    #[test]
    fn ouvrir_ajoute_au_bout_et_active() {
        let mut o = abc();
        o.activer(0);
        o.ouvrir("D");
        assert_eq!(noms(&o), ["A", "B", "C", "D"]);
        assert_eq!(*o.courant(), "D");
        *o.courant_mut() = "E";
        assert_eq!(noms(&o), ["A", "B", "C", "E"]);
    }

    #[test]
    fn activer_hors_de_la_rangee_ne_change_rien() {
        let mut o = abc();
        o.activer(1);
        assert_eq!(*o.courant(), "B");
        o.activer(3);
        assert_eq!(*o.courant(), "B");
    }

    #[test]
    fn fermer_l_actif_active_le_voisin_de_droite_sinon_de_gauche() {
        let mut o = abc();
        o.activer(1);
        assert_eq!(o.fermer(1), Some("B"));
        assert_eq!(noms(&o), ["A", "C"]);
        assert_eq!(*o.courant(), "C");
        assert_eq!(o.fermer(1), Some("C"));
        assert_eq!(*o.courant(), "A");
    }

    #[test]
    fn fermer_un_autre_garde_l_actif() {
        let mut o = abc();
        o.activer(2);
        assert_eq!(o.fermer(0), Some("A"));
        assert_eq!(*o.courant(), "C");
        assert_eq!(o.actif(), 1);
        o.activer(0);
        assert_eq!(o.fermer(1), Some("C"));
        assert_eq!(*o.courant(), "B");
    }

    #[test]
    fn le_seul_onglet_et_un_rang_absent_ne_se_ferment_pas() {
        let mut o = Onglets::new("A");
        assert_eq!(o.fermer(0), None);
        assert_eq!(o.nombre(), 1);
        let mut o = abc();
        assert_eq!(o.fermer(3), None);
        assert_eq!(o.nombre(), 3);
    }

    #[test]
    fn suivant_et_precedent_en_boucle() {
        let mut o = abc();
        assert_eq!(o.actif(), 2);
        o.suivant();
        assert_eq!(*o.courant(), "A");
        o.precedent();
        assert_eq!(*o.courant(), "C");
        o.precedent();
        assert_eq!(*o.courant(), "B");
        let mut seul = Onglets::new("A");
        seul.suivant();
        seul.precedent();
        assert_eq!(*seul.courant(), "A");
    }

    #[test]
    fn inserer_montre_le_nouveau_a_son_rang() {
        let mut o = abc();
        o.activer(0);
        o.inserer(1, "D");
        assert_eq!(noms(&o), ["A", "D", "B", "C"]);
        assert_eq!(*o.courant(), "D");
        o.inserer(0, "E");
        assert_eq!(*o.courant(), "E");
        // Au-delà du bout, au bout.
        o.inserer(99, "F");
        assert_eq!(noms(&o), ["E", "A", "D", "B", "C", "F"]);
        assert_eq!(*o.courant(), "F");
    }

    #[test]
    fn inserer_et_deplacer_gardent_l_actif() {
        // L'actif suit son onglet, déplacé ou dépassé dans un sens ou dans l'autre.
        let deplace = |actif: usize, de: usize, vers: usize| {
            let mut o = abc();
            o.inserer(3, "D");
            o.activer(actif);
            let montre = *o.courant();
            o.deplacer(de, vers);
            assert_eq!(*o.courant(), montre, "actif {actif}, {de} vers {vers}");
            noms(&o).concat()
        };
        for actif in 0..4 {
            assert_eq!(deplace(actif, 0, 2), "BCAD");
            assert_eq!(deplace(actif, 3, 1), "ADBC");
            assert_eq!(deplace(actif, 1, 1), "ABCD");
            // Au-delà du bout, au bout ; un onglet qui n'existe pas ne bouge pas.
            assert_eq!(deplace(actif, 1, 9), "ACDB");
            assert_eq!(deplace(actif, 9, 0), "ABCD");
        }
        assert_eq!(abc().en_courant(), "C");
    }
}
