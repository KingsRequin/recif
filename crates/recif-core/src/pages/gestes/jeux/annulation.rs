//! Défaire un geste sur la page Jeux : seul ce qu'il a changé revient, ce qu'un autre a changé depuis reste.

use std::collections::{HashMap, HashSet};

use super::super::Defait;
use super::super::places::{ranger_comme_avant, remettre};
use super::geste::{Etat, GesteDeJeux, Identite};
use crate::pages::jeux::OrdreDesFiches;
use crate::pages::{Element, IdPage, Page, Pages};

impl Pages {
    pub(in crate::pages::gestes) fn defaire_sur_les_jeux(&mut self, geste: GesteDeJeux) -> Defait {
        let Some(page) = self.page_mut(&IdPage::jeux()) else {
            return Defait::PagePartie;
        };
        let maintenant = Etat::de(page);
        let partis = page.defaire(geste);
        if Etat::de(page) != maintenant {
            Defait::Fait
        } else if partis {
            Defait::FichePartie
        } else {
            Defait::DejaFait
        }
    }
}

impl Page {
    /// Vrai si un élément que le geste a changé n'est plus là.
    fn defaire(&mut self, geste: GesteDeJeux) -> bool {
        let GesteDeJeux { avant, apres, .. } = geste;
        if avant.ordre != apres.ordre {
            self.ordre = avant.ordre;
        }
        let d_avant = avant.par_identite();
        let remplaces: HashMap<Identite, Identite> = (geste.remplaces.into_iter())
            .map(|(avant, apres)| (apres, avant))
            .collect();
        let maintenant: HashMap<Identite, usize> = (self.elements.iter().enumerate())
            .map(|(rang, element)| (Identite::de(element), rang))
            .collect();

        // L'identité d'avant de chaque élément d'après.
        let mut suivis = Vec::with_capacity(apres.elements.len());
        let (mut a_retirer, mut partis) = (HashSet::new(), false);
        for fait in &apres.elements {
            let identite = Identite::de(fait);
            let remplace = remplaces.get(&identite);
            let ancienne = remplace.unwrap_or(&identite).clone();
            let rang = match remplace {
                Some(ancienne) if maintenant.contains_key(ancienne) => {
                    suivis.push(ancienne.clone());
                    continue;
                }
                _ => maintenant.get(&identite).copied(),
            };
            match (d_avant.get(&ancienne), rang) {
                (Some(avant), Some(rang)) => {
                    let element = &mut self.elements[rang];
                    element.reprendre(fait, avant);
                    if remplace.is_some() {
                        element.redevenir(fait, avant);
                    }
                }
                (Some(avant), None) => partis |= *avant != fait,
                (None, Some(rang)) => {
                    let element = &mut self.elements[rang];
                    let vierge = Element::nouveau(fait.chemin.clone(), fait.est_dossier);
                    element.reprendre(fait, &vierge);
                    let ajoute = matches!(identite, Identite::Ajoute(_));
                    // Dans l'ordre choisi, même sans réglage, il tient sa place.
                    let inutile =
                        self.ordre == OrdreDesFiches::ParNom && element.est_sans_reglage();
                    if ajoute || inutile {
                        a_retirer.insert(rang);
                    }
                }
                (None, None) => {}
            }
            suivis.push(ancienne);
        }
        self.retirer_les_rangs(&a_retirer);
        if !remplaces.is_empty() {
            self.fondre();
        }

        let ordre_d_avant: Vec<Identite> = avant.elements.iter().map(Identite::de).collect();
        let gardes: HashSet<&Identite> = suivis.iter().collect();
        let retires: Vec<(usize, Element)> = (ordre_d_avant.iter().zip(&avant.elements))
            .enumerate()
            .filter(|(_, (identite, _))| !gardes.contains(identite))
            .map(|(rang, (_, element))| (rang, element.clone()))
            .collect();
        let restent = ordre_d_avant.iter().filter(|id| gardes.contains(id));
        let range = !restent.eq(suivis.iter().filter(|id| d_avant.contains_key(id)));
        remettre(&mut self.elements, retires, &ordre_d_avant, Identite::de);
        if range {
            ranger_comme_avant(&mut self.elements, &ordre_d_avant, Identite::de);
        }
        partis
    }

    pub(super) fn retirer_les_rangs(&mut self, partis: &HashSet<usize>) {
        let mut rang = 0..;
        self.elements
            .retain(|_| !rang.next().is_some_and(|rang| partis.contains(&rang)));
    }
}

fn rendre<T: Clone + PartialEq>(champ: &mut T, fait: &T, avant: &T) {
    if fait != avant {
        champ.clone_from(avant);
    }
}

impl Element {
    /// Reprend de `avant` ce que `fait` en avait changé.
    fn reprendre(&mut self, fait: &Self, avant: &Self) {
        rendre(&mut self.nom, &fait.nom, &avant.nom);
        let (jeu, fait, avant) = (&mut self.jeu, &fait.jeu, &avant.jeu);
        rendre(&mut jeu.masque, &fait.masque, &avant.masque);
        rendre(&mut jeu.programme, &fait.programme, &avant.programme);
        rendre(&mut jeu.sauvegardes, &fait.sauvegardes, &avant.sauvegardes);
        rendre(&mut jeu.image, &fait.image, &avant.image);
    }

    /// Reprend l'identité de `avant` ; un chemin qui a changé depuis `fait` reste.
    fn redevenir(&mut self, fait: &Self, avant: &Self) {
        self.jeu.trouve.clone_from(&avant.jeu.trouve);
        if self.chemin == fait.chemin {
            self.chemin.clone_from(&avant.chemin);
        }
    }

    fn est_sans_reglage(&self) -> bool {
        let jeu = &self.jeu;
        let choisis = [&jeu.sauvegardes, &jeu.image];
        self.nom.is_none()
            && !jeu.masque
            && jeu.programme.is_none()
            && choisis.iter().all(|choisi| choisi.is_none())
    }
}
