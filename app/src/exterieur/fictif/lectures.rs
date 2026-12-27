//! La lecture du presse-papiers fictif, les témoins d'une suppression et la relecture d'éléments :
//! aussitôt, ou quand un essai les laisse finir.

use std::fmt;
use std::path::Path;

use recif_core::projet::Projet;

use super::{Fictif, LectureDuPressePapiers, Operations};
use crate::exterieur::{Relu, Temoins};
use crate::ouvriers::Retour;

/// Une lecture qu'un essai retient.
pub(super) struct LectureRetenue(Retour<LectureDuPressePapiers>);

impl fmt::Debug for LectureRetenue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("LectureRetenue")
    }
}

/// Des témoins relevés, qu'un essai n'a pas encore laissé revenir.
pub(super) struct TemoinsRetenus(Temoins, Retour<Temoins>);

impl fmt::Debug for TemoinsRetenus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("TemoinsRetenus")
            .field(&self.0)
            .finish_non_exhaustive()
    }
}

/// Ce qui a été relu de chaque élément, qu'un essai n'a pas encore laissé revenir.
pub(super) struct RelectureRetenue<T>(Vec<T>, Retour<Vec<T>>);

impl<T: fmt::Debug> fmt::Debug for RelectureRetenue<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("RelectureRetenue")
            .field(&self.0)
            .finish_non_exhaustive()
    }
}

impl Fictif {
    /// Un chemin inventé par un essai aux opérations simulées, sans même un dossier : il ne dit rien.
    pub(in crate::exterieur) fn invente(&self, chemin: &Path) -> bool {
        let simulees = matches!(*self.operations.borrow(), Operations::Simulees);
        simulees && !chemin.parent().is_some_and(Path::is_dir)
    }

    /// Rend ce que dit la racine de chaque dossier, aussitôt ou à [`Fictif::finir_les_regards`].
    pub(in crate::exterieur) fn rendre_les_projets(
        &self,
        vus: Vec<Option<Projet>>,
        retour: Retour<Vec<Option<Projet>>>,
    ) {
        if self.retenir_les_regards.get() {
            let retenu = RelectureRetenue(vus, retour);
            self.regards.borrow_mut().push(retenu);
        } else {
            retour(vus);
        }
    }

    /// Laisse revenir les regards retenus, dans l'ordre.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "seuls les tests retiennent un regard")
    )]
    pub fn finir_les_regards(&self) {
        for RelectureRetenue(vus, retour) in self.regards.take() {
            retour(vus);
        }
    }

    /// Rend les éléments `relus`, aussitôt ou à [`Fictif::finir_les_relectures`].
    pub(in crate::exterieur) fn rendre_les_relus(
        &self,
        relus: Vec<Relu>,
        retour: Retour<Vec<Relu>>,
    ) {
        if self.retenir_les_relectures.get() {
            let retenue = RelectureRetenue(relus, retour);
            self.relectures.borrow_mut().push(retenue);
        } else {
            retour(relus);
        }
    }

    /// Laisse revenir les relectures retenues, `faites` ou leur délai passé avant toute réponse.
    pub fn finir_les_relectures(&self, faites: bool) {
        for RelectureRetenue(mut relus, retour) in self.relectures.take() {
            if !faites {
                relus.fill(Relu::Illisible);
            }
            retour(relus);
        }
    }

    /// Rend les témoins `releves`, aussitôt ou à [`Fictif::finir_les_temoins`].
    pub(in crate::exterieur) fn rendre_les_temoins(
        &self,
        releves: Temoins,
        retour: Retour<Temoins>,
    ) {
        if self.retenir_les_temoins.get() {
            let retenus = TemoinsRetenus(releves, retour);
            self.temoins.borrow_mut().push(retenus);
        } else {
            retour(releves);
        }
    }

    /// Laisse revenir les témoins retenus.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "seuls les tests retiennent des témoins")
    )]
    pub fn finir_les_temoins(&self) {
        for TemoinsRetenus(releves, retour) in self.temoins.take() {
            retour(releves);
        }
    }

    pub(in crate::exterieur) fn lire_fichiers(&self, retour: Retour<LectureDuPressePapiers>) {
        if self.retenir_les_lectures.get() {
            self.lectures.borrow_mut().push(LectureRetenue(retour));
        } else {
            retour(self.lire());
        }
    }

    /// Finit les lectures retenues, avec ce que porte le presse-papiers maintenant.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "seuls les tests retiennent une lecture")
    )]
    pub fn finir_les_lectures(&self) {
        for LectureRetenue(retour) in self.lectures.take() {
            retour(self.lire());
        }
    }

    /// Les fichiers du presse-papiers, sauf panne.
    fn lire(&self) -> LectureDuPressePapiers {
        match self.panne.borrow().clone() {
            Some(panne) => Err(panne),
            None => Ok(self.presse_papiers.borrow().clone()),
        }
    }
}
