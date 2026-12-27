//! Les fenêtres du fil de l'interface, par numéro. Ce qui revient hors d'un rappel de Slint
//! (réponse d'un ouvrier, minuteur, bouton de la souris) porte le numéro de sa fenêtre et ne
//! retrouve qu'elle : une seconde fenêtre a sa propre navigation.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

/// Les fenêtres vivantes, par numéro. Le registre ne les garde pas en vie : une fenêtre
/// fermée n'y est plus trouvée.
pub struct Registre<T> {
    dernier: u64,
    fenetres: Vec<(u64, Weak<RefCell<T>>)>,
}

impl<T> Default for Registre<T> {
    fn default() -> Self {
        Self {
            dernier: 0,
            fenetres: Vec::new(),
        }
    }
}

impl<T> Registre<T> {
    /// Un numéro neuf, à donner à la fenêtre avant sa création : ses rappels le capturent.
    pub fn reserver(&mut self) -> u64 {
        self.dernier += 1;
        self.dernier
    }

    /// Inscrit la fenêtre sous son numéro ; les fenêtres fermées sortent du registre.
    pub fn inscrire(&mut self, numero: u64, fenetre: &Rc<RefCell<T>>) {
        self.fenetres.retain(|(_, f)| f.strong_count() > 0);
        self.fenetres.push((numero, Rc::downgrade(fenetre)));
    }

    /// La fenêtre de ce numéro, si elle vit encore.
    pub fn trouver(&self, numero: u64) -> Option<Rc<RefCell<T>>> {
        let (_, fenetre) = self.fenetres.iter().find(|(n, _)| *n == numero)?;
        fenetre.upgrade()
    }

    /// Les numéros des fenêtres vivantes, dans l'ordre de leur inscription : un événement de la
    /// machine (un volume qui arrive) les touche toutes.
    pub fn numeros(&self) -> Vec<u64> {
        self.fenetres
            .iter()
            .filter(|(_, f)| f.strong_count() > 0)
            .map(|&(n, _)| n)
            .collect()
    }

    #[cfg(test)]
    fn nombre(&self) -> usize {
        self.fenetres.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn chaque_numero_retrouve_sa_fenetre_et_aucune_autre() {
        let mut registre = Registre::default();
        let (a, b) = (registre.reserver(), registre.reserver());
        assert_ne!(a, b);
        let fa = Rc::new(RefCell::new("A"));
        let fb = Rc::new(RefCell::new("B"));
        registre.inscrire(a, &fa);
        registre.inscrire(b, &fb);
        assert_eq!(*registre.trouver(a).unwrap().borrow(), "A");
        assert_eq!(*registre.trouver(b).unwrap().borrow(), "B");
        assert!(registre.trouver(b + 1).is_none());
    }

    #[test]
    fn numeros_des_seules_fenetres_vivantes() {
        let mut registre = Registre::default();
        let (a, b) = (registre.reserver(), registre.reserver());
        // Un numéro réservé pour une fenêtre pas encore née n'est pas une fenêtre.
        registre.reserver();
        let fa = Rc::new(RefCell::new(1));
        let fb = Rc::new(RefCell::new(2));
        registre.inscrire(a, &fa);
        registre.inscrire(b, &fb);
        assert_eq!(registre.numeros(), [a, b]);
        drop(fa);
        assert_eq!(registre.numeros(), [b]);
    }

    #[test]
    fn fenetre_fermee_introuvable_et_retiree() {
        let mut registre = Registre::default();
        let (a, b) = (registre.reserver(), registre.reserver());
        let fa = Rc::new(RefCell::new(1));
        registre.inscrire(a, &fa);
        drop(fa);
        assert!(registre.trouver(a).is_none());
        let fb = Rc::new(RefCell::new(2));
        registre.inscrire(b, &fb);
        assert_eq!(registre.nombre(), 1, "retirée à l'inscription suivante");
    }
}
