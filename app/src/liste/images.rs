//! Quelle image montre chaque élément de la liste. Un fichier n'a que la sienne ; un jeu en a plusieurs possibles
//! (R1206), et la première qui se lit le représente.

use std::collections::HashSet;
use std::ffi::OsString;
use std::ops::Range;
use std::path::{Path, PathBuf};

use recif_core::entree::Entree;
use recif_sys::images::GenreImage;
use slint::Image;

use super::calcul::{cle, cle_du_fichier};
use super::modele::Donnees;
use super::vignettes::{cle_d_image, est_du_fichier, image_montree};
use crate::contenu::Contenu;
use crate::ouvriers::volume_de;

/// Une image qui peut représenter un élément, à la taille que veut la vue.
#[derive(Debug, Clone, PartialEq)]
pub struct ImagePossible {
    pub cle: u64,
    pub genre: GenreImage,
    pub taille_px: u32,
    /// Celui qui la porte ; `None` : l'élément lui-même.
    pub fichier: Option<PathBuf>,
}

/// La lire maintenant ne tiendrait pas un ouvrier.
fn est_lisible(source: &Contenu, e: &Entree, image: &ImagePossible) -> bool {
    match &image.fichier {
        Some(fichier) => source.son_disque_repond(fichier),
        None => source.est_present(&e.nom),
    }
}

impl Donnees {
    /// Celles de cet élément, la meilleure d'abord ; aucune s'il garde son pictogramme.
    fn images_possibles(&self, source: &Contenu, e: &Entree) -> Vec<ImagePossible> {
        if let Some(jeu) = source.fiche(&e.nom).and_then(|fiche| fiche.jeu.as_ref()) {
            let possible = |image| {
                let (genre, taille_px) = self.format.image_d_un_jeu(&image);
                ImagePossible {
                    cle: cle_d_image(cle_du_fichier(&image), taille_px),
                    genre,
                    taille_px,
                    fichier: Some(image.fichier().to_path_buf()),
                }
            };
            return jeu.images().into_iter().map(possible).collect();
        }
        let image = self.format.image(e.nom_seul(), e.est_dossier);
        let possible = image.map(|(genre, taille_px)| ImagePossible {
            cle: cle_d_image(cle(self.empreinte, e), taille_px),
            genre,
            taille_px,
            fichier: None,
        });
        possible.into_iter().collect()
    }

    /// Les clés de celles qui peuvent représenter cet élément.
    pub fn cles_possibles(&self, source: &Contenu, e: &Entree) -> Vec<u64> {
        let possibles = self.images_possibles(source, e).into_iter();
        possibles.map(|image| image.cle).collect()
    }

    /// Celle qui se montre pour cet élément, s'il y en a déjà une.
    pub fn image_de(&self, source: &Contenu, e: &Entree) -> Option<&Image> {
        for possible in self.images_possibles(source, e) {
            let montree = image_montree(&self.images, possible.cle);
            // Tant qu'elle peut arriver, la suivante ne prend pas sa place.
            if montree.is_some()
                || !self.est_illisible(&possible) && est_lisible(source, e, &possible)
            {
                return montree.map(|(_, image)| image);
            }
        }
        None
    }

    /// Celle à demander pour cet élément, qui se voit. Aucune ne se demande à un disque qui n'a pas encore
    /// répondu : il tiendrait un ouvrier.
    pub fn image_a_demander(&mut self, source: &Contenu, e: &Entree) -> Option<ImagePossible> {
        for possible in self.images_possibles(source, e) {
            let lisible = est_lisible(source, e, &possible);
            let a_relire = lisible && self.a_revoir.contains(&possible.cle);
            if self.images.toucher(possible.cle) && !a_relire {
                if self.est_illisible(&possible) {
                    continue;
                }
                return None;
            }
            if lisible {
                return Some(possible);
            }
        }
        None
    }

    /// Les images des jeux que portent ces disques se redemanderont, une fois chacune ; d'ici à leur réponse, celles
    /// qui se montrent restent.
    pub fn revoir_les_images_de(&mut self, disques: &HashSet<OsString>) {
        if disques.is_empty() {
            return;
        }
        let source = self.source.clone();
        let source = source.borrow();
        for e in source.entrees() {
            for image in self.images_possibles(&source, e) {
                let fichier = image.fichier.as_deref();
                if fichier.is_some_and(|fichier| disques.contains(&volume_de(fichier))) {
                    self.a_revoir.insert(image.cle);
                }
            }
        }
    }

    /// Une image arrive, ou `None` si Windows n'en a pas ; la mémoire déborderait, elle garde au moins `gardees`.
    pub fn ranger_l_image(
        &mut self,
        cle: u64,
        image: Option<Image>,
        poids: usize,
        gardees: &HashSet<u64>,
    ) {
        // Pas avant : une demande qu'aucun ouvrier n'a commencée s'oublie quand on défile.
        self.a_revoir.remove(&cle);
        (self.images).ranger(cle, image, poids, |c| gardees.contains(&c));
    }

    /// Elle a été demandée, et Windows n'en a pas.
    fn est_illisible(&self, image: &ImagePossible) -> bool {
        matches!(self.images.get(image.cle), Some(None))
    }

    /// L'image de cette clé peut représenter cet élément.
    pub fn est_une_image_de(&self, source: &Contenu, e: &Entree, cle: u64) -> bool {
        let possibles = self.images_possibles(source, e);
        possibles.iter().any(|image| est_du_fichier(cle, image.cle))
    }

    /// Les images que montrent les éléments de cette plage, à leur taille ou, en l'attendant, dans une
    /// autre, et celles qui n'ont pas pu les montrer : la mémoire ne les oublie pas.
    pub fn images_a_garder(&self, plage: Range<usize>) -> HashSet<u64> {
        let source = self.source.borrow();
        let entrees = source.entrees();
        (plage.filter_map(|i| entrees.get(i)))
            .flat_map(|e| self.images_possibles(&source, e))
            .map(|image| image.cle)
            .map(|voulue| image_montree(&self.images, voulue).map_or(voulue, |(cle, _)| cle))
            .collect()
    }

    /// Les fichiers qui portent les images `attendues`. Une clé sans élément est celle d'un fichier parti, ou
    /// changé depuis la demande : sa réponse ne correspondra à rien.
    pub fn fichiers_attendus(&self, attendues: &HashSet<u64>) -> Vec<String> {
        let source = self.source.borrow();
        let mut trouvees = HashSet::new();
        let mut chemins = Vec::new();
        for e in source.entrees() {
            for image in self.images_possibles(&source, e) {
                let attendue = attendues.iter().find(|&&c| est_du_fichier(c, image.cle));
                if attendue.is_some_and(|&c| trouvees.insert(c)) {
                    let fichier = image.fichier.or_else(|| self.chemin_de(e));
                    chemins.extend(fichier.map(|fichier| fichier.display().to_string()));
                }
            }
        }
        let sans_element = attendues.len() - trouvees.len();
        if sans_element > 0 {
            let dossier = self.dossier().unwrap_or(Path::new("")).display();
            chemins.push(format!("{sans_element} sans fichier dans {dossier}"));
        }
        chemins
    }
}

#[cfg(test)]
mod tests;
