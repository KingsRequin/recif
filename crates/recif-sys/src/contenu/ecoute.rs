//! Ce qu'un essai voit et arrête d'une lecture : chaque ouverture et chaque morceau, sur son propre fil.

use std::path::Path;

/// Un fichier va s'ouvrir, même pour ses seuls attributs.
pub(super) fn ouverture(_chemin: &Path) {
    #[cfg(any(test, feature = "garde-essais"))]
    essais::dire(Evenement::Ouverture(_chemin));
}

/// Un morceau de ce fichier vient d'être lu.
pub(super) fn morceau(_chemin: &Path) {
    #[cfg(any(test, feature = "garde-essais"))]
    essais::dire(Evenement::Morceau(_chemin));
}

#[cfg(any(test, feature = "garde-essais"))]
pub use essais::{Ecoute, Evenement, ecouter};

#[cfg(any(test, feature = "garde-essais"))]
mod essais {
    use std::cell::RefCell;
    use std::marker::PhantomData;
    use std::path::Path;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Evenement<'a> {
        /// Un fichier va s'ouvrir, même pour ses seuls attributs.
        Ouverture(&'a Path),
        /// Un morceau de ce fichier vient d'être lu.
        Morceau(&'a Path),
    }

    type Oreille = Box<dyn FnMut(Evenement<'_>)>;

    thread_local! {
        static OREILLE: RefCell<Option<Oreille>> = const { RefCell::new(None) };
    }

    /// Tant qu'elle vit, l'essai entend les lectures de son fil.
    pub struct Ecoute(PhantomData<*const ()>);

    impl Drop for Ecoute {
        fn drop(&mut self) {
            OREILLE.set(None);
        }
    }

    /// Appelle `oreille` à chaque ouverture et à chaque morceau, sur ce fil. Elle peut paniquer, ou toucher au fichier.
    #[must_use]
    pub fn ecouter(oreille: impl FnMut(Evenement<'_>) + 'static) -> Ecoute {
        OREILLE.set(Some(Box::new(oreille)));
        Ecoute(PhantomData)
    }

    pub(super) fn dire(evenement: Evenement<'_>) {
        // Hors du verrou : l'oreille peut lire elle aussi.
        let Some(mut oreille) = OREILLE.take() else {
            return;
        };
        oreille(evenement);
        OREILLE.set(Some(oreille));
    }
}
