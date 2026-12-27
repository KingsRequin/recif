//! L'élément que vise un geste de la souris. Slint n'en dit que le rang, et valider le nom en cours peut ranger ou
//! filtrer la page autrement : l'élément se lit avant, et se retrouve après (R1361).

use std::ffi::OsString;

use recif_core::disposition::Cote;
use recif_core::entree::Entree;
use recif_core::selection::Modificateurs;

use super::Liaison;
use crate::fenetre::appuis;

/// Du premier appui d'un double-clic au relâché du second, qui l'annonce : un relâché, un appui, un relâché.
const UN_DOUBLE_CLIC: u64 = 3;

/// Un clic dont l'élément a changé de rang : l'appui suivant, au même endroit, tombe sur un autre.
pub(super) struct ClicDeplace {
    cote: Cote,
    nom: OsString,
    /// Le numéro de son appui ([`appuis::numero`]).
    appui: u64,
}

/// Le rang qu'a maintenant l'élément que `est_lui` reconnaît, sans doute encore `ancien` : la liste ne se parcourt
/// que s'il n'y est plus. `None` s'il est parti.
pub(super) fn rang_retrouve(
    entrees: &[Entree],
    ancien: usize,
    est_lui: impl Fn(&Entree) -> bool,
) -> Option<usize> {
    if entrees.get(ancien).is_some_and(&est_lui) {
        return Some(ancien);
    }
    entrees.iter().position(est_lui)
}

impl Liaison {
    /// Le panneau de ce côté devient l'actif, le nom en cours validé. Rend le rang qu'y a maintenant l'élément qui était
    /// au rang `i` ; `None` s'il est parti, ou si le nom est refusé.
    pub(super) fn prendre_la_ligne(&mut self, cote: Cote, i: usize) -> Option<usize> {
        let nom = self.nom_de_la_ligne(cote, i)?;
        self.prendre_l_element(cote, i, &nom)
    }

    /// Le nom de l'élément au rang `i` de ce côté.
    pub(super) fn nom_de_la_ligne(&self, cote: Cote, i: usize) -> Option<OsString> {
        let contenu = self.nav.rangee(cote)?.panneau().contenu();
        contenu.entrees().get(i).map(|entree| entree.nom.clone())
    }

    /// Comme [`Liaison::prendre_la_ligne`], de l'élément `nom`, sans doute encore au rang `i`.
    fn prendre_l_element(&mut self, cote: Cote, i: usize, nom: &OsString) -> Option<usize> {
        if !self.activer_cote(cote) || !self.quitter_le_renommage() {
            return None;
        }
        let contenu = self.nav.panneau().contenu();
        rang_retrouve(contenu.entrees(), i, |entree| entree.nom == *nom)
    }

    /// Un clic sur la ligne `i` de ce côté, avec Ctrl ou Maj.
    pub(super) fn cliquer_la_ligne(&mut self, cote: Cote, i: usize, m: Modificateurs) {
        let Some(nom) = self.nom_de_la_ligne(cote, i) else {
            return;
        };
        let rang = self.prendre_l_element(cote, i, &nom);
        if rang != Some(i) {
            let appui = appuis::numero();
            self.clic_deplace = Some(ClicDeplace { cote, nom, appui });
        }
        if let Some(rang) = rang {
            self.faire(|nav| nav.cliquer(rang, m));
        }
    }

    /// Un double-clic sur la ligne `i` de ce côté. Si son premier clic a déplacé l'élément qu'il visait, c'est celui-là
    /// qui s'ouvre, et non celui que le second a trouvé sous le pointeur.
    pub(super) fn ouvrir_la_ligne(&mut self, cote: Cote, i: usize) {
        let premier = self.clic_deplace.take().filter(|clic| {
            clic.cote == cote && appuis::numero().wrapping_sub(clic.appui) <= UN_DOUBLE_CLIC
        });
        let rang = match premier {
            Some(clic) => {
                let rang = self.prendre_l_element(cote, i, &clic.nom);
                if let Some(rang) = rang {
                    self.faire(|nav| nav.cliquer(rang, Modificateurs::default()));
                }
                rang
            }
            None => self.prendre_la_ligne(cote, i),
        };
        if let Some(rang) = rang {
            self.ouvrir_element(rang);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    fn liste(noms: impl IntoIterator<Item = String>) -> Vec<Entree> {
        let entree = |nom: String| Entree {
            nom: nom.into(),
            ..Entree::default()
        };
        noms.into_iter().map(entree).collect()
    }

    /// La liste a pu changer entre l'appui et le départ du glisser.
    #[test]
    fn l_element_se_cherche_a_son_ancien_rang_puis_dans_la_liste() {
        let regardes = Cell::new(0);
        let chercher = |entrees: &[Entree], nom: &str| {
            regardes.set(0);
            let rang = rang_retrouve(entrees, 900, |entree| {
                regardes.set(regardes.get() + 1);
                entree.nom == nom
            });
            (rang, regardes.get())
        };
        let mut entrees = liste((0..1000).map(|n| format!("{n}.txt")));
        assert_eq!(chercher(&entrees, "900.txt"), (Some(900), 1), "inchangée");
        entrees.remove(3);
        assert_eq!(chercher(&entrees, "900.txt").0, Some(899), "un autre parti");
        entrees.splice(0..0, liste(["a.txt".into(), "b.txt".into()]));
        assert_eq!(chercher(&entrees, "900.txt").0, Some(901), "deux arrivés");
        entrees.remove(901);
        assert_eq!(chercher(&entrees, "900.txt").0, None, "parti lui-même");
        entrees.truncate(10);
        assert_eq!(chercher(&entrees, "a.txt").0, Some(0), "un rang au-delà");
    }
}
