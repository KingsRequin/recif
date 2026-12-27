//! Ce qui parle d'un favori pendant que son dossier peut changer de nom : un menu, une boîte, une ligne des réglages, ou
//! de quoi le remettre.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use recif_core::reglages::{Changement, Favori, FavoriRetire, FavoriVise, GesteDeFavori};

use super::{avec, changer};

type Partagee = RefCell<FavoriVise>;

thread_local! {
    static CIBLES: RefCell<Vec<Weak<Partagee>>> = const { RefCell::new(Vec::new()) };
    static RETIRES: RefCell<Vec<Weak<RefCell<FavoriRetire>>>> = const { RefCell::new(Vec::new()) };
}

/// Un favori désigné, qui le reste quand son dossier change de nom.
#[derive(Clone, Debug, PartialEq)]
pub struct Cible(Rc<Partagee>);

impl Cible {
    pub fn sur(vise: FavoriVise) -> Self {
        let cible = Rc::new(RefCell::new(vise));
        CIBLES.with_borrow_mut(|cibles| {
            cibles.retain(|cible| cible.strong_count() > 0);
            cibles.push(Rc::downgrade(&cible));
        });
        Self(cible)
    }

    pub fn vise(&self) -> FavoriVise {
        self.0.borrow().clone()
    }

    /// Son rang ; `None` s'il n'est plus dans la liste.
    pub fn rang(&self) -> Option<usize> {
        avec(|r| self.0.borrow().rang(&r.favoris))
    }

    /// Son nom, s'il est encore dans la liste.
    pub fn nom(&self) -> Option<String> {
        avec(|r| Some(r.favoris[self.0.borrow().rang(&r.favoris)?].nom.clone()))
    }
}

/// `geste` a fait suivre les favoris, qui sont maintenant ceux-ci.
pub(super) fn suivre(geste: &GesteDeFavori, favoris: &[Favori]) {
    CIBLES.with_borrow(|cibles| {
        for cible in cibles.iter().filter_map(Weak::upgrade) {
            cible.borrow_mut().suivre(geste, favoris);
        }
    });
    for retire in retires() {
        retire.borrow_mut().suivre(geste);
    }
}

/// Un favori que l'utilisateur vient de retirer. Il suit son dossier, et ses doubles retirés ou remis comme lui.
#[derive(Clone, Debug, PartialEq)]
pub struct Retire(Rc<RefCell<FavoriRetire>>);

impl Retire {
    fn sur(retire: FavoriRetire) -> Self {
        let retire = Rc::new(RefCell::new(retire));
        RETIRES.with_borrow_mut(|retires| {
            retires.retain(|retire| retire.strong_count() > 0);
            retires.push(Rc::downgrade(&retire));
        });
        Self(retire)
    }

    pub fn nom(&self) -> String {
        self.0.borrow().favori.nom.clone()
    }

    /// Où il se remettrait ; `None` s'il est déjà revenu.
    pub fn place(&self) -> Option<usize> {
        avec(|r| self.0.borrow().place(&r.favoris))
    }

    /// Rien s'il est déjà revenu.
    pub fn remettre(&self) {
        if self.place().is_none() {
            return;
        }
        let retire = self.0.borrow().clone();
        for autre in retires().filter(|autre| !Rc::ptr_eq(autre, &self.0)) {
            autre.borrow_mut().compter(&retire.favori, true);
        }
        changer(Changement::Favoris(GesteDeFavori::Remettre(retire)));
    }
}

/// Ceux que quelque chose peut encore remettre.
fn retires() -> impl Iterator<Item = Rc<RefCell<FavoriRetire>>> {
    let retires: Vec<_> = RETIRES.with_borrow(|r| r.iter().filter_map(Weak::upgrade).collect());
    retires.into_iter()
}

/// Retire ce favori, et rend de quoi le remettre ; `None` s'il n'est plus dans la liste.
pub fn retirer(vise: FavoriVise) -> Option<Retire> {
    let retire = avec(|r| FavoriRetire::de(&r.favoris, &vise))?;
    for autre in retires() {
        autre.borrow_mut().compter(&retire.favori, false);
    }
    changer(Changement::Favoris(GesteDeFavori::Retirer(vise)));
    Some(Retire::sur(retire))
}
