//! La fin d'un dépôt, que le chantier dit à sa source asynchrone.

use std::cell::RefCell;
use std::fmt;
use std::mem;
use std::rc::Rc;

use recif_core::depot::EffetsDepot;

/// Ce qu'une source asynchrone apprend à la fin d'un dépôt (`DepotAsynchrone::finir`) :
/// `Some(effet)`, fait avec cet effet (`AUCUN` : rien à faire) ; `None`, raté, arrêté ou
/// refusé. Appelé une fois au plus, hors de l'emprunt du chantier
/// (`liaison::actions::appliquer`) : c'est un appel vers la source. Lâché sans appel, la source
/// l'apprend quand même (raté). Une fin encore gardée à la fin de Récif (par une minuterie que
/// la boucle arrêtée ne fera plus, une opération coupée) est dite par
/// [`FinDeDepot::dire_les_restantes`], avant qu'OLE ne soit rendu.
#[derive(Clone)]
pub struct FinDeDepot(Rc<RefCell<Option<DireLaFin>>>);

/// Ce qui dit sa fin à la source, une fois.
type DireLaFin = Box<dyn FnOnce(Option<EffetsDepot>)>;

thread_local! {
    /// Les fins nées sur ce fil, pour [`FinDeDepot::dire_les_restantes`] ; celles déjà dites ou
    /// lâchées en partent à la naissance suivante.
    static FINS: RefCell<Vec<std::rc::Weak<RefCell<Option<DireLaFin>>>>> =
        const { RefCell::new(Vec::new()) };
}

impl FinDeDepot {
    pub fn new(f: impl FnOnce(Option<EffetsDepot>) + 'static) -> Self {
        let fin = Self(Rc::new(RefCell::new(Some(Box::new(f)))));
        FINS.with(|fins| {
            let mut fins = fins.borrow_mut();
            // Une fin en train d'être dite (empruntée) reste : elle partira la fois suivante.
            fins.retain(|f| {
                f.upgrade()
                    .is_some_and(|f| f.try_borrow().map_or(true, |f| f.is_some()))
            });
            fins.push(Rc::downgrade(&fin.0));
        });
        fin
    }

    /// Dit la fin à la source ; un second appel ne fait rien.
    pub fn appeler(&self, effet: Option<EffetsDepot>) {
        let f = self.0.borrow_mut().take();
        if let Some(f) = f {
            f(effet);
        }
    }

    /// La fin de Récif : chaque fin pas encore dite l'est, ratée (`None`), où qu'elle soit
    /// gardée ; la boucle d'événements ne la dira plus.
    pub fn dire_les_restantes() {
        let fins = FINS.with(|fins| mem::take(&mut *fins.borrow_mut()));
        for fin in fins.iter().filter_map(std::rc::Weak::upgrade) {
            FinDeDepot(fin).appeler(None);
        }
    }
}

impl fmt::Debug for FinDeDepot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("FinDeDepot")
    }
}

impl PartialEq for FinDeDepot {
    fn eq(&self, autre: &Self) -> bool {
        Rc::ptr_eq(&self.0, &autre.0)
    }
}
