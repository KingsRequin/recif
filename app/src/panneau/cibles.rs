//! Ce que visent les gestes sur les fichiers : les éléments choisis qui partent, et le dossier où
//! d'autres arrivent.

use std::path::{Path, PathBuf};

use recif_core::depot::Dossiers;
use recif_core::entree::Entree;
use recif_core::selection::Modificateurs;

use super::Panneau;
use super::endroit::GenreDEndroit;

impl Panneau {
    /// Les éléments à copier, déplacer ou supprimer : ceux qui sont choisis, dans l'ordre de la liste,
    /// sauf ceux que contient un dossier choisi lui aussi. Ils partent avec lui (R1012).
    pub fn cibles(&self) -> Vec<Entree> {
        let contenu = self.contenu();
        let choisies: Vec<&Entree> = contenu.selection.choisies(contenu.entrees()).collect();
        // Les noms d'un hôte ne sont pas des chemins : « C: » n'y contient pas « C:a ».
        if self.ailleurs().is_some() {
            return choisies.into_iter().cloned().collect();
        }
        let dossiers = choisies.iter().filter(|e| e.est_dossier);
        // Hors d'une recherche, une liste n'a pas à la fois un dossier et ce qu'il contient.
        let dossiers = Dossiers::de(dossiers.map(|e| Path::new(&e.nom)));
        (choisies.into_iter())
            .filter(|e| !dossiers.contiennent(Path::new(&e.nom)))
            .cloned()
            .collect()
    }

    /// Le glisser part de la ligne `rang` : rend les chemins des éléments qui glissent, dans
    /// l'ordre de la liste. Une ligne qui n'est pas choisie est choisie seule d'abord (un choix de
    /// l'utilisateur), puis glisse seule ; une ligne choisie glisse tout le choix, qui ne change
    /// pas. Hors de la liste, rien ne glisse ; ni, d'une page, ce qui n'est pas là.
    pub fn preparer_glisser(&mut self, rang: usize) -> Vec<PathBuf> {
        let choisie = {
            let contenu = self.contenu();
            let entree = contenu.entrees().get(rang);
            entree.map(|entree| contenu.selection.est_choisi(&entree.nom))
        };
        match choisie {
            None => return Vec::new(),
            Some(false) => {
                self.choisir(|selection, entrees| {
                    selection.cliquer(entrees, rang, Modificateurs::default());
                });
            }
            Some(true) => {}
        }
        let cibles = self.cibles();
        let contenu = self.contenu();
        (cibles
            .iter()
            .filter(|e| contenu.pourquoi_absent(&e.nom).is_none()))
        .filter_map(|e| self.chemin_de(&e.nom))
        .collect()
    }

    /// Le dossier où va un dépôt sur la ligne `rang`, ou dans le vide sans elle, et vrai si c'est cette
    /// ligne. Une ligne de fichier vaut le vide : le dossier montré, que « Partout » et une page n'ont pas.
    /// Rien n'arrive dans un dossier qui n'est pas là, ni dans la liste d'un partage qui ne répond plus.
    pub fn arrivee(&self, rang: Option<usize>) -> Option<(PathBuf, bool)> {
        match self.genre() {
            GenreDEndroit::Dossier | GenreDEndroit::Page => {}
            // Un dossier jeté ne reçoit rien non plus, ni un dossier des Récents.
            GenreDEndroit::Corbeille => return None,
            // Ni l'un ni l'autre n'a de chemin sur ce PC.
            GenreDEndroit::Ailleurs => return None,
            GenreDEndroit::Recents if !self.en_partout() => return None,
            GenreDEndroit::Recents => {}
        }
        if self.gardee().is_some() {
            return None;
        }
        if let Some(rang) = rang {
            let contenu = self.contenu();
            let entree = contenu.entrees().get(rang)?;
            if entree.est_dossier && contenu.est_present(&entree.nom) {
                return Some((self.chemin_de(&entree.nom)?, true));
            }
        }
        Some((self.dossier()?.to_path_buf(), false))
    }
}
