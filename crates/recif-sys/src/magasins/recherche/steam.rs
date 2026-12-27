//! Steam : son dossier, ses bibliothèques, puis les images de ses jeux.

use std::collections::VecDeque;
use std::io;
use std::path::{Path, PathBuf};

use recif_core::chemin::rebaser;
use recif_core::magasins::releve::Jaquette;
use recif_core::magasins::{Jeu, Magasin, TAILLE_MAX, steam};

use super::super::fichiers::Fichiers;
use super::super::jaquettes::{self, CACHE, COMPTES, DuCache, GRILLE, Image};
use super::{Perte, Recherche, lire_s_il_existe};

/// Les images du magasin pour un jeu.
#[derive(Default)]
pub(super) struct Images {
    meilleure: Option<Image>,
    /// Les dossiers demandés qui n'ont rien dit, ou ne se lisent pas.
    pas_sues: usize,
}

impl Images {
    fn ajouter(&mut self, image: Option<Image>) {
        // `None` est plus petit que toute image.
        self.meilleure = self.meilleure.take().max(image);
    }
}

impl Recherche {
    /// Steam est dans le premier de ces dossiers qui existe.
    pub(super) fn chercher_steam(&mut self, mut candidats: VecDeque<PathBuf>) {
        let Some(steam) = candidats.pop_front() else {
            return;
        };
        self.demander(
            steam.clone(),
            Perte::tous(Magasin::Steam),
            |fichiers, steam| fichiers.est_un_dossier(steam),
            move |recherche, lu, perte| match recherche.lu(lu, perte) {
                Some(true) => recherche.jeux_de_steam(steam),
                Some(false) => recherche.chercher_steam(candidats),
                None => {}
            },
        );
    }

    fn jeux_de_steam(&mut self, steam: PathBuf) {
        self.steam = Some(steam.clone());
        self.demander(
            steam.join(r"steamapps\libraryfolders.vdf"),
            Perte::tous(Magasin::Steam),
            |fichiers, liste| lire_s_il_existe(fichiers, liste, TAILLE_MAX),
            move |recherche, lu, perte| {
                // Sans la liste, reste au moins la bibliothèque de Steam lui-même.
                let (dossiers, ecarts) = match recherche.lu(lu, perte).flatten() {
                    Some(octets) => steam::bibliotheques(&octets, &steam),
                    None => (vec![steam.clone()], Vec::new()),
                };
                for raison in ecarts {
                    recherche.ecarter(Magasin::Steam, raison);
                }
                for dossier in dossiers {
                    recherche.bibliotheque_de_steam(dossier);
                }
                // Après les jeux : une image peut attendre.
                recherche.comptes_de_steam(steam.join(COMPTES));
            },
        );
    }

    fn bibliotheque_de_steam(&mut self, bibliotheque: PathBuf) {
        let manifestes = bibliotheque.join("steamapps");
        let perte = Perte::sous(Magasin::Steam, manifestes.join("common"));
        self.lot(
            manifestes,
            perte,
            |nom| nom.starts_with("appmanifest_") && nom.ends_with(".acf"),
            move |octets| steam::jeu(octets, &bibliotheque),
        );
    }

    fn comptes_de_steam(&mut self, comptes: PathBuf) {
        self.choix(comptes, jaquettes::comptes, |recherche, comptes, noms| {
            for nom in noms {
                let grille = comptes.join(nom).join(GRILLE);
                recherche.choix(grille, jaquettes::de_la_grille, Self::choisies);
            }
        });
    }

    /// Entre deux comptes, l'image choisie en dernier.
    fn choisies(&mut self, grille: &Path, images: Vec<(String, Image)>) {
        for (jeu, (date, nom)) in images {
            let image = (date, grille.join(nom));
            let place = self.choisies.entry(jeu).or_insert_with(|| image.clone());
            if *place < image {
                *place = image;
            }
        }
    }

    /// Lit un dossier où sont des images choisies : tant qu'il n'a rien dit, un jeu peut en avoir une.
    fn choix<T: Default + Send + 'static>(
        &mut self,
        dossier: PathBuf,
        lire: fn(&dyn Fichiers, &Path) -> io::Result<T>,
        suite: impl FnOnce(&mut Self, &Path, T) + Send + 'static,
    ) {
        self.choix_pas_sus.insert(dossier.clone());
        let perte = Perte::aucune(Magasin::Steam);
        self.demander(dossier.clone(), perte, lire, move |recherche, lu, perte| {
            if let Some(lu) = recherche.lu(lu, perte) {
                recherche.choix_pas_sus.remove(&dossier);
                suite(recherche, &dossier, lu);
            }
        });
    }

    /// Cherche l'image du magasin pour le jeu de ce rang.
    pub(super) fn image_de_steam(&mut self, rang: usize) {
        let Some(steam) = &self.steam else {
            return;
        };
        let images = steam.join(CACHE).join(&self.jeux[rang].jeu.id);
        let suite = move |recherche: &mut Self, images: &Path, lu: DuCache| {
            let image = lu.image.map(|(date, nom)| (date, images.join(nom)));
            recherche.jeux[rang].images.ajouter(image);
            for empreinte in lu.empreintes {
                let suite = move |recherche: &mut Self, empreinte: &Path, image: Option<Image>| {
                    let image = image.map(|(date, nom)| (date, empreinte.join(nom)));
                    recherche.jeux[rang].images.ajouter(image);
                };
                let empreinte = images.join(empreinte);
                recherche.images(rang, empreinte, jaquettes::de_l_empreinte, suite);
            }
        };
        self.images(rang, images, jaquettes::du_cache, suite);
    }

    /// Lit un dossier où sont des images du magasin, pour le jeu de ce rang.
    fn images<T: Default + Send + 'static>(
        &mut self,
        rang: usize,
        dossier: PathBuf,
        lire: fn(&dyn Fichiers, &Path) -> io::Result<T>,
        suite: impl FnOnce(&mut Self, &Path, T) + Send + 'static,
    ) {
        self.jeux[rang].images.pas_sues += 1;
        let perte = Perte::aucune(Magasin::Steam);
        self.demander(dossier.clone(), perte, lire, move |recherche, lu, perte| {
            if let Some(lu) = recherche.lu(lu, perte) {
                recherche.jeux[rang].images.pas_sues -= 1;
                suite(recherche, &dossier, lu);
            }
        });
    }

    /// L'image choisie, à défaut celle du magasin. Celle d'avant reste si son dossier n'a rien dit. Si aucune ne se
    /// trouve, un tel dossier en a peut-être une.
    pub(super) fn jaquette_de_steam(&self, jeu: &Jeu, images: &Images) -> Jaquette {
        if let Some(avant) = self.avant.jaquette_de(jeu) {
            let mut pas_sus = self.choix_pas_sus.iter();
            if pas_sus.any(|dossier| rebaser(avant, dossier, dossier).is_some()) {
                return Jaquette::Connue(Some(avant.to_path_buf()));
            }
        }
        let image = self.choisies.get(&jeu.id).or(images.meilleure.as_ref());
        if image.is_none() && (images.pas_sues > 0 || !self.choix_pas_sus.is_empty()) {
            return Jaquette::PasSue;
        }
        Jaquette::Connue(image.map(|(_, image)| image.clone()))
    }
}
