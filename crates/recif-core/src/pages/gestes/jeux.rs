//! Les gestes sur la page Jeux : masquer, remontrer, nommer, ranger, trier, et les réglages d'un jeu. Un jeu trouvé
//! y reçoit d'abord un élément, qui les garde. Tous se défont de la même façon, par comparaison de la page d'avant et
//! de celle d'après : ce qu'un autre geste a changé depuis reste.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::super::jeux::{CleDeJeu, JeuMontre, OrdreDesFiches, Rapproche, vrai_nom};
use super::super::{Element, IdPage, Page, Pages, cles};
use super::{PasFait, nom_saisi};
use crate::chemin::CleDeChemin;
use crate::magasins::ProgrammeChoisi;
use crate::magasins::releve::Releve;

mod annulation;
mod geste;

pub use geste::GesteDeJeux;
pub(in crate::pages) use geste::Identite;
use geste::{Etat, Quoi};

/// Ce qui se règle d'un jeu ; `None` : plus rien.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reglage {
    Programme(Option<ProgrammeChoisi>),
    Sauvegardes(Option<PathBuf>),
    Image(Option<PathBuf>),
}

impl Page {
    /// Donne à chaque jeu de `voulus` un élément qui le retient, s'il n'en a pas. Dans l'ordre choisi, tous en
    /// reçoivent un : un seul de plus passerait devant ceux qui n'en ont pas.
    fn ecrire_les_jeux(&mut self, releve: &Releve, voulus: &HashSet<CleDeChemin>) {
        for rapproche in self.rapprocher(releve) {
            let JeuMontre { chemin, releve, .. } = rapproche.jeu;
            let Some(releve) = releve else {
                continue;
            };
            match rapproche.element {
                // Son magasin a pu le changer de dossier.
                Some(rang) => self.elements[rang].chemin = chemin,
                None if self.ordre == OrdreDesFiches::Choisi
                    || voulus.contains(&CleDeChemin::des_composants(&chemin)) =>
                {
                    let mut element = Element::nouveau(chemin, true);
                    element.jeu.trouve = Some((&releve.jeu).into());
                    self.elements.push(element);
                }
                None => {}
            }
        }
    }

    /// L'élément qui retient chacun de ces jeux, une fois écrits.
    fn elements_des_jeux(&mut self, releve: &Releve, chemins: &[PathBuf]) -> Vec<usize> {
        let voulus = cles(chemins);
        self.ecrire_les_jeux(releve, &voulus);
        let rapproches = self.rapprocher(releve).into_iter();
        rapproches
            .filter(|r| voulus.contains(&CleDeChemin::des_composants(&r.jeu.chemin)))
            .filter_map(|r| r.element)
            .collect()
    }
}

impl Pages {
    /// Fait `geste` sur la page Jeux ; `None`, et elle est rendue telle quelle, s'il ne dit rien avoir fait.
    fn sur_les_jeux(
        &mut self,
        geste: impl FnOnce(&mut Page) -> Option<Quoi>,
    ) -> Option<GesteDeJeux> {
        let page = self.page_mut(&IdPage::jeux())?;
        let avant = Etat::de(page);
        let Some(quoi) = geste(page) else {
            page.elements = avant.elements;
            page.ordre = avant.ordre;
            return None;
        };
        let apres = Etat::de(page);
        (avant != apres).then_some(GesteDeJeux {
            quoi,
            avant,
            apres,
            remplaces: Vec::new(),
            pas: None,
        })
    }

    /// Ajoute à la page ce qu'elle ne montre pas déjà. Un jeu masqué qu'on ajoute se montre de nouveau, et reste
    /// même désinstallé.
    pub fn ajouter_des_jeux(
        &mut self,
        releve: &Releve,
        voulus: impl IntoIterator<Item = Element>,
    ) -> Option<GesteDeJeux> {
        let mut remplaces = Vec::new();
        let geste = self.sur_les_jeux(|page| {
            let jeux = page.rapprocher(releve).into_iter();
            let (mut masques, mut presents) = (HashMap::new(), HashSet::new());
            for rapproche in jeux {
                let cle = CleDeChemin::des_composants(&rapproche.jeu.chemin);
                match rapproche.element {
                    Some(rang) if rapproche.jeu.reglages.masque => {
                        masques.insert(cle, rang);
                    }
                    _ => {
                        presents.insert(cle);
                    }
                }
            }
            let mut arrives = 0;
            for element in voulus {
                let cle = element.cle();
                if !element.chemin.is_absolute() || !presents.insert(cle.clone()) {
                    continue;
                }
                arrives += 1;
                match masques.get(&cle) {
                    Some(&rang) => {
                        let masque = &mut page.elements[rang];
                        let avant = Identite::de(masque);
                        masque.chemin = element.chemin;
                        masque.jeu.masque = false;
                        masque.jeu.trouve = None;
                        remplaces.push((avant, Identite::de(masque)));
                    }
                    None => page.elements.push(element),
                }
            }
            (arrives > 0).then_some(Quoi::Ajout(arrives))
        })?;
        Some(GesteDeJeux { remplaces, ..geste })
    }

    /// Suppr : un jeu trouvé se masque, et le reste au prochain relevé ; un jeu ajouté à la main quitte la page. Celui
    /// qui est les deux devient celui de son magasin, réuni aux réglages qu'il y avait déjà.
    pub fn ecarter_des_jeux(
        &mut self,
        releve: &Releve,
        chemins: &[PathBuf],
    ) -> Option<GesteDeJeux> {
        let mut remplaces = Vec::new();
        let geste = self.sur_les_jeux(|page| {
            page.elements_des_jeux(releve, chemins);
            let voulus = cles(chemins);
            let rangs: HashMap<Identite, usize> = (page.elements.iter().enumerate())
                .map(|(rang, element)| (Identite::de(element), rang))
                .collect();
            let (mut masques, mut partis, mut fondus) = (0, HashSet::new(), HashSet::new());
            for Rapproche { jeu, element } in page.rapprocher(releve) {
                let Some(rang) = element else {
                    continue;
                };
                if !voulus.contains(&CleDeChemin::des_composants(&jeu.chemin)) {
                    continue;
                }
                match jeu.releve {
                    Some(_) if jeu.reglages.masque => {}
                    Some(releve) => {
                        let cle = CleDeJeu::from(&releve.jeu);
                        let mut element = page.elements[rang].clone();
                        let avant = Identite::de(&element);
                        element.jeu.trouve = Some(cle.clone());
                        element.jeu.masque = true;
                        let apres = Identite::Trouve(cle);
                        if avant != apres {
                            if let Some(&autre) = rangs.get(&apres) {
                                element.combler(page.elements[autre].clone());
                                fondus.insert(autre);
                            }
                            remplaces.push((avant, apres));
                        }
                        page.elements[rang] = element;
                        masques += 1;
                    }
                    None => {
                        partis.insert(rang);
                    }
                }
            }
            let retires = partis.len();
            partis.extend(fondus);
            page.retirer_les_rangs(&partis);
            (masques + retires > 0).then_some(Quoi::Ecart { masques, retires })
        })?;
        Some(GesteDeJeux { remplaces, ..geste })
    }

    /// Des jeux masqués se montrent de nouveau.
    pub fn remontrer_des_jeux(
        &mut self,
        releve: &Releve,
        chemins: &[PathBuf],
    ) -> Option<GesteDeJeux> {
        self.sur_les_jeux(|page| {
            let rangs = page.elements_des_jeux(releve, chemins).into_iter();
            let revenus = rangs
                .filter(|&rang| std::mem::take(&mut page.elements[rang].jeu.masque))
                .count();
            (revenus > 0).then_some(Quoi::Retour(revenus))
        })
    }

    /// [`Pages::nommer`], pour un jeu : un nom vide, ou celui du magasin, rend celui du magasin.
    pub fn nommer_un_jeu(
        &mut self,
        releve: &Releve,
        chemin: &Path,
        saisie: &str,
    ) -> Option<GesteDeJeux> {
        self.regler(releve, chemin, |element, vrai| {
            let nom = nom_saisi(saisie, vrai);
            let change = element.nom != nom;
            element.nom = nom;
            change.then(|| Quoi::Nom(vrai.to_owned()))
        })
    }

    /// Règle un jeu ; `None` si rien ne change.
    pub fn regler_un_jeu(
        &mut self,
        releve: &Releve,
        chemin: &Path,
        reglage: Reglage,
    ) -> Option<GesteDeJeux> {
        fn poser<T: PartialEq>(champ: &mut T, voulu: T) -> bool {
            let change = *champ != voulu;
            *champ = voulu;
            change
        }
        self.regler(releve, chemin, |element, vrai| {
            let jeu = &mut element.jeu;
            let (change, quoi): (_, fn(String) -> Quoi) = match reglage {
                Reglage::Programme(p) => (poser(&mut jeu.programme, p), Quoi::Programme),
                Reglage::Sauvegardes(s) => (poser(&mut jeu.sauvegardes, s), Quoi::Sauvegardes),
                Reglage::Image(i) => (poser(&mut jeu.image, i), Quoi::Image),
            };
            let nom = element.nom.as_deref().unwrap_or(vrai);
            change.then(|| quoi(nom.to_owned()))
        })
    }

    fn regler(
        &mut self,
        releve: &Releve,
        chemin: &Path,
        regler: impl FnOnce(&mut Element, &str) -> Option<Quoi>,
    ) -> Option<GesteDeJeux> {
        self.sur_les_jeux(|page| {
            let rang = *page
                .elements_des_jeux(releve, &[chemin.to_path_buf()])
                .first()?;
            let jeux = page.rapprocher(releve);
            let jeu = jeux.iter().find(|jeu| jeu.element == Some(rang))?;
            let vrai = vrai_nom(&jeu.jeu.chemin, jeu.jeu.releve.as_ref());
            regler(&mut page.elements[rang], &vrai)
        })
    }

    /// Montre la page dans cet ordre. L'ordre choisi est retenu même quand elle se montre par nom.
    pub fn trier_les_jeux(&mut self, ordre: OrdreDesFiches) -> Option<GesteDeJeux> {
        self.sur_les_jeux(|page| {
            let change = page.ordre != ordre;
            page.ordre = ordre;
            change.then_some(Quoi::Tri)
        })
    }

    /// Ces jeux, ensemble et dans leur ordre, passent devant celui de `devant`, ou à la fin. La page prend l'ordre
    /// choisi, en partant de celui qui se montre. `None` si l'ordre n'a pas changé. `tenue` : au clavier, vrai si la
    /// touche l'était depuis le pas d'avant, et les deux se défont ensemble.
    pub fn ranger_les_jeux(
        &mut self,
        releve: &Releve,
        chemins: &[PathBuf],
        devant: Option<&Path>,
        tenue: Option<bool>,
    ) -> Option<GesteDeJeux> {
        let geste = self.sur_les_jeux(|page| {
            let montres = page.rapprocher(releve).into_iter();
            let montres: Vec<PathBuf> = montres.map(|r| r.jeu.chemin).collect();
            page.elements_des_jeux(releve, &montres);
            // Ceux qui se montrent, dans leur ordre ; ceux qui ne sont plus installés suivent.
            let mut places = vec![usize::MAX; page.elements.len()];
            for (place, rapproche) in page.rapprocher(releve).iter().enumerate() {
                if let Some(rang) = rapproche.element {
                    places[rang] = place;
                }
            }
            page.ranger(|rang| places[rang]);
            page.ordre = OrdreDesFiches::Choisi;
            let pris: HashSet<usize> = page
                .elements_des_jeux(releve, chemins)
                .into_iter()
                .collect();
            let vers = match devant {
                Some(devant) => *page
                    .elements_des_jeux(releve, &[devant.to_path_buf()])
                    .first()?,
                None => montres.len(),
            };
            let bloc = |rang: usize| match (pris.contains(&rang), rang < vers) {
                (true, _) => 1,
                (false, true) => 0,
                (false, false) => 2,
            };
            page.ranger(bloc).then_some(Quoi::Ordre)
        })?;
        Some(GesteDeJeux {
            pas: tenue.map(|tenue| PasFait {
                fiches: cles(chemins),
                tenue,
            }),
            ..geste
        })
    }
}

impl Page {
    /// Range les éléments par `place`, du rang de chacun ; ceux d'une même place gardent leur ordre. Vrai s'il change.
    fn ranger(&mut self, place: impl Fn(usize) -> usize) -> bool {
        if (0..self.elements.len()).is_sorted_by_key(&place) {
            return false;
        }
        let mut ranges: Vec<(usize, Element)> = std::mem::take(&mut self.elements)
            .into_iter()
            .enumerate()
            .collect();
        ranges.sort_by_key(|(rang, _)| place(*rang));
        self.elements = ranges.into_iter().map(|(_, element)| element).collect();
        true
    }
}

#[cfg(test)]
mod tests;
