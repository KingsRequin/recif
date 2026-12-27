//! Ce que la liste attend encore de ses ouvriers : de quoi savoir qu'elle est au repos, et dire ce
//! qui manque quand elle ne l'est jamais.

use super::Liste;

impl Liste {
    /// Les images demandées pour les lignes qui se voient (et leurs marges), pas encore arrivées :
    /// zéro quand toutes les vignettes sont là (essai de fluidité). Celles qu'une autre taille fera
    /// redemander comptent pour une.
    pub fn images_en_attente(&self) -> usize {
        self.demandes.en_attente.len() + usize::from(self.tir.running())
    }

    /// Vrai si l'arrivée d'une image attendue changerait une cellule qui se voit : les marges n'y comptent pas.
    pub fn attend_une_image_visible(&self) -> bool {
        let donnees = self.modele.donnees.borrow();
        let source = donnees.source.borrow();
        let (vue, _) = self.plage_large(&donnees);
        let mut visibles = vue.filter_map(|rang| source.entrees().get(rang));
        let attendue = |cle: &u64| self.demandes.en_attente.contains(cle);
        self.tir.running()
            || visibles.any(|e| donnees.cles_possibles(&source, e).iter().any(attendue))
    }

    /// Comme si l'image d'un élément n'était pas encore arrivée : le premier qui se voit, ou, de la `marge`, le
    /// dernier sous la vue.
    #[cfg(test)]
    pub fn retenir_une_image(&mut self, marge: bool) {
        let donnees = self.modele.donnees.borrow();
        let source = donnees.source.borrow();
        let (vue, large) = self.plage_large(&donnees);
        assert!(!vue.is_empty() && vue.end < large.end, "{vue:?} {large:?}");
        let rang = if marge { large.end - 1 } else { vue.start };
        let cles = donnees.cles_possibles(&source, &source.entrees()[rang]);
        self.demandes.en_attente.extend(cles);
    }

    /// Combien d'images sa mémoire garde, lues ou en échec.
    #[cfg(test)]
    pub fn images_gardees(&self) -> usize {
        let donnees = self.modele.donnees.borrow();
        donnees.images.entre(0..=u64::MAX).count()
    }

    /// Ce que la liste attend encore de ses ouvriers (images, comptes, types) ; vide au repos.
    pub fn attentes(&self) -> Vec<&'static str> {
        [
            ("images", self.demandes.en_attente.is_empty()),
            ("comptes des dossiers", self.comptes.au_repos()),
            ("noms des types", self.types.au_repos()),
        ]
        .into_iter()
        .filter_map(|(quoi, au_repos)| (!au_repos).then_some(quoi))
        .collect()
    }

    /// De quoi elle les attend : les fichiers des images, les dossiers à compter, les extensions.
    pub fn chemins_attendus(&self) -> Vec<String> {
        let donnees = self.modele.donnees.borrow();
        let mut attendus = donnees.fichiers_attendus(&self.demandes.en_attente);
        let comptes = self.comptes.attendues();
        attendus.extend(comptes.iter().map(|d| d.chemin.display().to_string()));
        attendus.extend(
            self.types
                .attendues()
                .iter()
                .map(|e| format!("type « {e} »")),
        );
        attendus
    }
}
