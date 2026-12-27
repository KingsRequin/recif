//! Une boîte d'outil pour les essais (`vie/tests/fiches/outils.rs`) : elle note ce qui lui arrive.

use std::cell::RefCell;
use std::rc::Rc;

use recif_ui::GenreBoite;

use super::BoiteDOutil;
use crate::liaison::Liaison;

pub type Notes = Rc<RefCell<Vec<String>>>;

/// Une fenêtre sans rien de choisi la ferme.
struct Temoin(Notes);

/// Une boîte d'un autre outil.
struct Autre;

impl BoiteDOutil for Temoin {
    fn fermer(self: Box<Self>, _: &mut Liaison) {
        self.0.borrow_mut().push("fermée".into());
    }

    fn suivre(&mut self, liaison: &mut Liaison) -> bool {
        !liaison.chemins_choisis().is_empty()
    }
}

impl BoiteDOutil for Autre {
    fn fermer(self: Box<Self>, _: &mut Liaison) {}

    fn suivre(&mut self, _: &mut Liaison) -> bool {
        true
    }
}

/// Ouvre la boîte témoin sous le genre `lot` ; faux si une autre est ouverte.
pub fn ouvrir(liaison: &mut Liaison, notes: &Notes) -> bool {
    liaison.ouvrir_la_boite(GenreBoite::Lot, Box::new(Temoin(Rc::clone(notes))))
}

/// La boîte témoin en ouvre une autre, qui prend sa place.
pub fn remplacer(liaison: &mut Liaison) {
    liaison.dans_la_boite::<Temoin>(|_, liaison| {
        assert!(liaison.ouvrir_la_boite(GenreBoite::Doublons, Box::new(Autre)));
        true
    });
}

/// La réponse d'un ouvrier à la boîte témoin, puis à l'autre : lesquelles étaient là. `reste` : celle qui y est se garde.
pub fn repondre(liaison: &mut Liaison, reste: bool) -> (bool, bool) {
    let temoin = liaison.dans_la_boite::<Temoin>(|boite, _| {
        boite.0.borrow_mut().push("réponse".into());
        reste
    });
    (temoin, liaison.dans_la_boite::<Autre>(|_, _| reste))
}
