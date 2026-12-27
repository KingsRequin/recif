//! Le choix d'avant l'appui, retenu tant qu'un bouton de la souris est tenu sur la liste : un rectangle en
//! part à chaque pas, et Échap le rend (R832, R835). Il suit les éléments comme le choix.

use std::ffi::{OsStr, OsString};

use recif_core::entree::Entree;
use recif_core::rectangle::{ModeRectangle, Touche};

use super::Contenu;

impl Contenu {
    /// Un fichier a changé de nom : ce qui est choisi, et ce qui l'était avant l'appui, le suivent.
    pub fn renommer(&mut self, ancien: &OsStr, nouveau: &OsStr) {
        self.selection.renommer(ancien, nouveau);
        if let Some(avant) = &mut self.avant {
            avant.renommer(ancien, nouveau);
        }
    }

    /// Change les entrées d'un bloc : toute la liste se refait. `changer` reçoit de quoi dire chaque
    /// ancien nom et le nouveau, que le choix suit.
    pub fn refaire_en_renommant(
        &mut self,
        changer: impl FnOnce(&mut Vec<Entree>, &mut dyn FnMut(&OsStr, &OsStr)),
    ) {
        let mut entrees = std::mem::take(&mut self.entrees);
        changer(&mut entrees, &mut |ancien, nouveau| {
            self.renommer(ancien, nouveau);
        });
        self.remplacer(entrees);
    }

    /// Les entrées ont changé : ce qui n'y est plus n'est plus choisi, ni ne l'était avant l'appui.
    pub fn retirer_absents(&mut self) {
        self.selection.retirer_absents(&self.entrees);
        if let Some(avant) = &mut self.avant {
            avant.retirer_absents(&self.entrees);
        }
    }

    /// Vrai si `nom` est choisi, ou l'était avant l'appui.
    pub fn choisi_ou_retenu(&self, nom: &OsStr) -> bool {
        let avant = self.avant.as_ref();
        self.selection.est_choisi(nom) || avant.is_some_and(|avant| avant.est_choisi(nom))
    }

    /// Ces noms peuvent passer à d'autres fichiers : ils ne sont plus choisis, ni ne l'étaient avant l'appui.
    pub fn oublier_ces(&mut self, noms: &[OsString]) {
        self.selection.oublier_ces(noms);
        if let Some(avant) = &mut self.avant {
            avant.oublier_ces(noms);
        }
    }

    /// Un bouton de la souris se presse : le choix d'avant est retenu.
    pub fn retenir_le_choix(&mut self) {
        self.avant = Some(self.selection.clone());
    }

    pub fn retient_un_choix(&self) -> bool {
        self.avant.is_some()
    }

    pub fn oublier_le_choix_retenu(&mut self) {
        self.avant = None;
    }

    /// Le choix d'avant l'appui revient.
    pub fn rendre_le_choix_retenu(&mut self) {
        if let Some(avant) = self.avant.take() {
            self.selection = avant;
        }
    }

    /// Le choix que donne un rectangle qui touche ces éléments, à partir de celui d'avant l'appui.
    pub fn tirer(&mut self, touche: &Touche, mode: ModeRectangle) {
        if let Some(avant) = &self.avant {
            (self.selection).appliquer_rectangle(avant, &self.entrees, touche, mode);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use recif_core::entree::Entree;

    fn liste(noms: &[&str]) -> Vec<Entree> {
        (noms.iter())
            .map(|&nom| Entree {
                nom: nom.into(),
                ..Entree::default()
            })
            .collect()
    }

    #[test]
    fn le_choix_retenu_suit_les_noms_et_les_departs() {
        let mut contenu = Contenu::default();
        contenu.remplacer(liste(&["a", "b", "c"]));
        contenu.choisir(|selection, entrees| selection.tout(entrees));
        contenu.retenir_le_choix();
        contenu.choisir(|selection, _| selection.vider());
        // Pendant le geste, « a » devient « z » et « b » s'en va.
        contenu.renommer("a".as_ref(), "z".as_ref());
        contenu.remplacer(liste(&["c", "z"]));
        contenu.retirer_absents();
        contenu.rendre_le_choix_retenu();
        assert!(!contenu.retient_un_choix());
        // Le disque rend un « b » neuf : il n'est pas choisi.
        contenu.remplacer(liste(&["b", "c", "z"]));
        let choisis = ["b", "c", "z"].map(|nom| contenu.selection.est_choisi(nom.as_ref()));
        assert_eq!(choisis, [false, true, true]);
    }
}
