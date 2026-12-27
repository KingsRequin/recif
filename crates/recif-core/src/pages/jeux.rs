//! La page Jeux : les jeux ajoutés à la main, et ceux que les magasins disent installés
//! ([`Releve`]). Un jeu trouvé n'entre dans `pages.json` que quand l'utilisateur y touche : ses
//! [`ReglagesDeJeu`] le désignent alors par son magasin et son identifiant, pas par son dossier, qui peut changer.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::{Element, IdPage, Page, Pages};
use crate::chemin::CleDeChemin;
use crate::magasins::releve::{JeuReleve, Releve};
use crate::magasins::{Cible, Jeu, Lancement, Magasin, ProgrammeChoisi};
use crate::tri::comparer_naturel;

/// Ce qui désigne un jeu trouvé, d'un relevé à l'autre.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CleDeJeu {
    pub magasin: Magasin,
    pub id: String,
}

impl From<&Jeu> for CleDeJeu {
    fn from(jeu: &Jeu) -> Self {
        Self {
            magasin: jeu.source,
            id: jeu.id.clone(),
        }
    }
}

/// Ce que l'utilisateur a réglé d'un jeu. Vides pour les éléments des autres pages.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReglagesDeJeu {
    /// Le jeu trouvé dont ce sont les réglages : sa fiche ne se montre que s'il est installé. `None` : le jeu a été
    /// ajouté à la main, et reste.
    pub trouve: Option<CleDeJeu>,
    pub masque: bool,
    /// Ce qui le lance, si aucun magasin ne le fait.
    pub programme: Option<ProgrammeChoisi>,
    pub sauvegardes: Option<PathBuf>,
    pub image: Option<PathBuf>,
}

/// Dans quel ordre une page se montre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrdreDesFiches {
    /// Celui de ses éléments. Seule la page Jeux en a un autre.
    Choisi,
    ParNom,
}

/// Un jeu de la page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JeuMontre {
    pub chemin: PathBuf,
    pub est_dossier: bool,
    /// Celui que l'utilisateur lui donne, sinon celui du magasin, sinon celui du dossier.
    pub nom: String,
    /// Ce que son magasin en dit ; `None` pour un jeu que seul l'utilisateur connaît.
    pub releve: Option<JeuReleve>,
    pub reglages: ReglagesDeJeu,
}

/// Ce qui lance un jeu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ALancer {
    Magasin(Lancement),
    Programme(ProgrammeChoisi),
}

impl ALancer {
    pub fn cible(&self) -> Cible {
        match self {
            Self::Magasin(lancement) => lancement.cible(),
            Self::Programme(programme) => programme.cible(),
        }
    }
}

/// Une image qui peut représenter un jeu, dans ce fichier.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ImageDeJeu {
    /// Celle que l'utilisateur a choisie, ou celle du magasin.
    Jaquette(PathBuf),
    /// L'icône de son programme.
    Icone(PathBuf),
}

impl ImageDeJeu {
    pub fn fichier(&self) -> &Path {
        match self {
            Self::Jaquette(fichier) | Self::Icone(fichier) => fichier,
        }
    }
}

impl JeuMontre {
    /// Ce qui peut le représenter, la meilleure image d'abord ; celle d'un fichier illisible laisse sa place à la
    /// suivante, et sans aucune, il garde un pictogramme (R1206).
    pub fn images(&self) -> Vec<ImageDeJeu> {
        let releve = self.releve.as_ref();
        let jaquettes = [
            self.reglages.image.as_ref(),
            releve.and_then(|releve| releve.jaquette.as_ref()),
        ];
        let choisi = self
            .reglages
            .programme
            .as_ref()
            .map(ProgrammeChoisi::chemin);
        let programmes = [
            choisi,
            releve.and_then(|releve| releve.jeu.programme.as_deref()),
            (!self.est_dossier).then_some(&*self.chemin),
        ];
        let jaquettes = jaquettes.into_iter().flatten().cloned();
        let programmes = programmes.into_iter().flatten().map(Path::to_path_buf);
        jaquettes
            .map(ImageDeJeu::Jaquette)
            .chain(programmes.map(ImageDeJeu::Icone))
            .collect()
    }

    /// `None` si l'utilisateur doit d'abord en choisir le programme.
    pub fn a_lancer(&self) -> Option<ALancer> {
        if let Some(releve) = &self.releve {
            return Some(ALancer::Magasin(releve.jeu.lancement.clone()));
        }
        let lui_meme = || ProgrammeChoisi::lire(&self.chemin).filter(|_| !self.est_dossier);
        let programme = self.reglages.programme.clone().or_else(lui_meme);
        programme.map(ALancer::Programme)
    }
}

/// Un jeu de la page, et l'élément qui en garde les réglages, s'il y en a un.
pub(super) struct Rapproche {
    pub jeu: JeuMontre,
    pub element: Option<usize>,
}

impl Rapproche {
    fn d_un_element(rang: usize, element: &Element, releve: Option<&JeuReleve>) -> Self {
        let nom = element.nom.clone();
        let chemin = releve.map_or(&element.chemin, |releve| &releve.jeu.dossier);
        Self {
            jeu: JeuMontre {
                chemin: chemin.clone(),
                est_dossier: releve.is_some() || element.est_dossier,
                nom: nom.unwrap_or_else(|| vrai_nom(chemin, releve)),
                releve: releve.cloned(),
                reglages: element.jeu.clone(),
            },
            element: Some(rang),
        }
    }

    fn d_un_releve(releve: &JeuReleve) -> Self {
        Self {
            jeu: JeuMontre {
                chemin: releve.jeu.dossier.clone(),
                est_dossier: true,
                nom: releve.jeu.nom.clone(),
                releve: Some(releve.clone()),
                reglages: ReglagesDeJeu::default(),
            },
            element: None,
        }
    }
}

/// Le nom d'un jeu à qui l'utilisateur n'en a pas donné.
pub(super) fn vrai_nom(chemin: &Path, releve: Option<&JeuReleve>) -> String {
    match releve {
        Some(releve) => releve.jeu.nom.clone(),
        None => super::gestes::vrai_nom(chemin),
    }
}

fn par_nom(a: &Rapproche, b: &Rapproche) -> Ordering {
    comparer_naturel(&a.jeu.nom, &b.jeu.nom).then_with(|| a.jeu.chemin.cmp(&b.jeu.chemin))
}

impl Page {
    /// Tous les jeux de la page, masqués compris, dans l'ordre où elle les montre.
    ///
    /// Un jeu ajouté à la main dont le dossier est celui d'un jeu trouvé n'a qu'une fiche, la sienne. Un jeu trouvé
    /// qui n'est plus installé n'en a pas, mais ses réglages restent pour son retour. Ceux que l'utilisateur n'a pas
    /// rangés suivent les autres, par nom.
    pub(super) fn rapprocher(&self, releve: &Releve) -> Vec<Rapproche> {
        let mut par_dossier = HashMap::new();
        let mut par_cle = HashMap::new();
        for (rang, vu) in releve.jeux.iter().enumerate() {
            par_dossier.insert(CleDeChemin::des_composants(&vu.jeu.dossier), rang);
            par_cle.insert(CleDeJeu::from(&vu.jeu), rang);
        }
        let mut libres = vec![true; releve.jeux.len()];
        let mut prendre = |rang: Option<&usize>| {
            let rang = *rang?;
            std::mem::take(&mut libres[rang]).then(|| &releve.jeux[rang])
        };
        // Ceux que l'utilisateur a ajoutés prennent d'abord leur jeu.
        let ajoutes: Vec<Option<&JeuReleve>> = (self.elements.iter())
            .map(|element| match element.jeu.trouve {
                None => prendre(par_dossier.get(&element.cle())),
                Some(_) => None,
            })
            .collect();
        let mut jeux: Vec<Rapproche> = (self.elements.iter().zip(ajoutes).enumerate())
            .filter_map(|(rang, (element, ajoute))| {
                let releve = match &element.jeu.trouve {
                    None => ajoute,
                    Some(cle) => Some(prendre(par_cle.get(cle))?),
                };
                Some(Rapproche::d_un_element(rang, element, releve))
            })
            .collect();
        let restes = releve.jeux.iter().zip(&libres).filter(|(_, libre)| **libre);
        let mut restes: Vec<Rapproche> = restes.map(|(vu, _)| Rapproche::d_un_releve(vu)).collect();
        restes.sort_by(par_nom);
        jeux.append(&mut restes);
        if self.ordre == OrdreDesFiches::ParNom {
            jeux.sort_by(par_nom);
        }
        jeux
    }
}

impl Pages {
    /// Les jeux de la page Jeux, dans l'ordre où elle les montre, masqués compris ([`ReglagesDeJeu::masque`]).
    pub fn jeux(&self, releve: &Releve) -> Vec<JeuMontre> {
        let page = self.page(&IdPage::jeux());
        let jeux = page.map(|page| page.rapprocher(releve)).unwrap_or_default();
        jeux.into_iter().map(|rapproche| rapproche.jeu).collect()
    }

    pub fn ordre_des_jeux(&self) -> OrdreDesFiches {
        let page = self.page(&IdPage::jeux());
        page.map_or(OrdreDesFiches::ParNom, |page| page.ordre)
    }
}

#[cfg(test)]
pub(super) mod tests;
