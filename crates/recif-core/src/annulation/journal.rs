//! Le journal lui-même : les dernières opérations et les derniers gestes sur les pages et les étiquettes, dans
//! l'ordre où ils ont été demandés.

use std::collections::{HashMap, VecDeque};

use super::{AAnnuler, ALaCorbeille, Faite, Libelle, libelle};
use crate::chemin::{CleDeChemin, meme_chemin};
use crate::etiquettes::Retrait;
use crate::pages::GesteDePage;

/// Ce que Ctrl+Z peut défaire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entree {
    /// Une opération sur le disque : son inverse en est une autre.
    Operation(AAnnuler),
    /// Un geste sur une page, que les pages défont seules, sans toucher au disque.
    Page(GesteDePage),
    /// Un geste sur les étiquettes, qu'elles défont seules, sans toucher aux éléments.
    Etiquettes(Retrait),
}

impl Entree {
    /// « la copie de 3 éléments », « le retrait de 2 éléments de la page ».
    pub fn libelle(&self) -> Libelle {
        match self {
            Self::Operation(a_annuler) => libelle(&a_annuler.faite),
            Self::Page(geste) => geste.libelle(),
            Self::Etiquettes(retrait) => retrait.libelle(),
        }
    }
}

/// Le journal unique de ce qu'on peut annuler. Chaque entrée a le rang de sa demande, donné par l'appelant : une
/// opération n'entre qu'à sa fin, et passe alors sous ce qui a été demandé après elle (R1360). Ni
/// suppression définitive, ni inverse, ni opération vide n'y entre : l'appelant ne les note pas,
/// et une opération vide est refusée ici.
#[derive(Debug, Default)]
pub struct Journal {
    /// Par rang croissant : la dernière demandée est au bout.
    faites: VecDeque<(u64, Entree)>,
    /// Le rang du dernier effacement des Récents, tant que Ctrl+Z n'a pas dit qu'il ne se défait pas.
    effacement: Option<u64>,
}

impl Journal {
    /// Le nombre d'entrées gardées ; au-delà, celle demandée la première part.
    pub const PLAFOND: usize = 50;

    pub fn noter(&mut self, rang: u64, faite: Faite) {
        let a_annuler = AAnnuler {
            faite,
            deja_ratee: false,
        };
        self.rendre(rang, Entree::Operation(a_annuler));
    }

    /// Un pas des mêmes fiches, la touche restée tenue, prolonge le précédent (voir [`GesteDePage::prolonge`]),
    /// et lui donne son rang.
    pub fn noter_de_la_page(&mut self, rang: u64, geste: GesteDePage) {
        if let Some((du_dernier, Entree::Page(dernier))) = self.faites.back_mut()
            && geste.prolonge(dernier)
        {
            *du_dernier = rang;
            return;
        }
        self.rendre(rang, Entree::Page(geste));
    }

    /// Met une entrée à son rang, ou l'y remet si elle a été retirée (voir [`AAnnuler::apres`]).
    pub fn rendre(&mut self, rang: u64, entree: Entree) {
        if matches!(&entree, Entree::Operation(a_annuler) if a_annuler.faite.est_vide()) {
            return;
        }
        let place = self.faites.partition_point(|(autre, _)| *autre <= rang);
        self.faites.insert(place, (rang, entree));
        if self.faites.len() > Self::PLAFOND {
            self.faites.pop_front();
        }
    }

    /// La dernière entrée, celle que Ctrl+Z défera.
    pub fn dernier(&self) -> Option<&Entree> {
        self.faites.back().map(|(_, entree)| entree)
    }

    /// Vrai si l'entrée de ce `rang` y est encore.
    pub fn contient(&self, rang: u64) -> bool {
        self.faites.iter().any(|(sien, _)| *sien == rang)
    }

    /// Le rang de la dernière entrée.
    pub fn dernier_rang(&self) -> Option<u64> {
        self.faites.back().map(|(rang, _)| *rang)
    }

    /// Vrai si la dernière entrée a ce `rang`, et que les Récents n'ont pas été effacés depuis.
    pub fn est_la_derniere(&self, rang: u64) -> bool {
        !self.finit_par_un_effacement() && self.dernier_rang() == Some(rang)
    }

    /// Vrai si les Récents ont été effacés après la dernière entrée.
    pub fn finit_par_un_effacement(&self) -> bool {
        self.effacement.is_some() && self.effacement > self.dernier_rang()
    }

    /// Ctrl+Z arrive sur l'effacement des Récents, qui ne se défait pas : vrai, et le suivant passera outre.
    pub fn passer_l_effacement(&mut self) -> bool {
        self.finit_par_un_effacement() && self.effacement.take().is_some()
    }

    /// Retire `geste`, même si d'autres l'ont suivi, et rend son rang ; `None` s'il n'y est plus.
    pub fn retirer_de_la_page(&mut self, geste: &GesteDePage) -> Option<u64> {
        self.retirer_le_dernier(|entree| matches!(entree, Entree::Page(fait) if fait == geste))
    }

    /// De même pour un geste sur les étiquettes.
    pub fn retirer_des_etiquettes(&mut self, retrait: &Retrait) -> Option<u64> {
        self.retirer_le_dernier(
            |entree| matches!(entree, Entree::Etiquettes(fait) if fait == retrait),
        )
    }

    /// Retire la dernière entrée que `est_le_sien` reconnaît, et rend son rang.
    fn retirer_le_dernier(&mut self, est_le_sien: impl Fn(&Entree) -> bool) -> Option<u64> {
        let place = (self.faites.iter()).rposition(|(_, entree)| est_le_sien(entree))?;
        self.faites.remove(place).map(|(rang, _)| rang)
    }

    /// Les Récents sont effacés, à ce `rang` : ce qui en était sorti n'y revient plus, et ne se nomme plus.
    pub fn oublier_les_recents(&mut self, rang: u64) {
        self.effacement = Some(rang);
        (self.faites)
            .retain(|(_, entree)| !matches!(entree, Entree::Page(GesteDePage::Recents(_))));
    }

    /// Des éléments sortis de la corbeille y sont retournés : `retours` dit, par son ancien chemin dans la corbeille,
    /// où est chacun. Leur entrée les suit, s'ils viennent toujours du même endroit.
    pub fn suivre_dans_la_corbeille(&mut self, retours: &HashMap<CleDeChemin, &ALaCorbeille>) {
        for (_, entree) in &mut self.faites {
            let Entree::Operation(AAnnuler {
                faite: Faite::Corbeille { elements },
                ..
            }) = entree
            else {
                continue;
            };
            for element in elements {
                if let Some(&nouveau) = retours.get(&CleDeChemin::de(&element.dans_la_corbeille))
                    && meme_chemin(&element.origine, &nouveau.origine)
                {
                    element.clone_from(nouveau);
                }
            }
        }
    }

    /// Retire et rend la dernière entrée, avec son rang. Un effacement des Récents fait depuis est passé.
    pub fn retirer(&mut self) -> Option<(u64, Entree)> {
        self.passer_l_effacement();
        self.faites.pop_back()
    }
}

#[cfg(test)]
mod tests;
