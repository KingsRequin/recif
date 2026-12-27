//! Ce qui est venu d'un hôte distant, et dont l'original n'y est plus : la copie de ce PC est la seule, et Ctrl+Z ne la jette pas,
//! quel que soit le geste qui a effacé l'original.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use recif_core::annulation::{AAnnuler, Entree, Faite};
use recif_core::chemin::CleDeChemin;
use recif_core::citation::citer;
use recif_core::distant::{CheminDistant, DemandeDistante, LieuDistant};
use recif_core::format::elements;
use recif_sys::operations::{Bilan, Demande};

use super::avis::nom_de;
use super::preparation::touchent;
use super::suivi::se_defera;
use super::{AvisDeManque, Chantier, Suite};
use crate::ailleurs::adresse::hote_cite;
use crate::ailleurs::meme_hote::est_le_meme;

/// Un élément rapporté par une copie que Ctrl+Z défait.
pub(super) struct Rapportee {
    original: LieuDistant,
    copie: PathBuf,
    sort: Sort,
}

/// Ce qu'on sait de l'original d'une copie ; du plus rassurant au moins.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Sort {
    La,
    /// Un geste a pu le prendre, sans que rien dise si c'est fait.
    EnDoute,
    /// Une suppression l'a pris, ou une part de ce qu'il contenait ; un envoi l'a remplacé ; ou il n'y était déjà plus.
    Parti,
}

impl Rapportee {
    /// Vrai si la copie est la seule, ou l'est peut-être.
    fn est_seule(&self) -> bool {
        self.sort != Sort::La
    }

    /// `sort` est arrivé à ces lieux.
    fn entamer(&mut self, lieux: &[LieuDistant], sort: Sort) {
        if touchent(lieux, std::slice::from_ref(&self.original)) {
            self.sort = self.sort.max(sort);
        }
    }
}

impl Chantier {
    /// Retient d'où viennent les arrivées de l'opération `rang`. Celles que Ctrl+Z ne défera plus s'oublient.
    pub(super) fn retenir_les_venus(&mut self, rang: u64, bilan: &Bilan) {
        let venus = bilan.distant.as_ref().map_or(&[][..], |fait| &fait.venus);
        if venus.is_empty() {
            return;
        }
        let (journal, operations) = (&self.journal, &self.operations);
        (self.venus).retain(|&rang, _| se_defera(journal, operations, rang));
        let venus = venus.iter().map(|venu| Rapportee {
            original: venu.de.clone(),
            copie: venu.copie.clone(),
            sort: Sort::La,
        });
        self.venus.insert(rang, venus.collect());
    }

    /// Une opération finie a pu effacer des originaux chez leur hôte, ou les y déplacer.
    pub(super) fn suivre_les_originaux(&mut self, demande: &Demande, bilan: &Bilan) {
        let (entames, en_doute) = (bilan.distant.as_ref()).map_or((&[][..], &[][..]), |fait| {
            (&fait.entames[..], &fait.entames_en_doute)
        });
        let surs: Vec<_> = (entames.iter())
            .filter(|entame| !en_doute.contains(entame))
            .cloned()
            .collect();
        // Renvoyée telle quelle à la place de son original, une copie n'est pas seule. Un seul raté, et aucune n'est crue arrivée :
        // au pire, Ctrl+Z en garde une de trop.
        let renvoyees: HashSet<_> = match (demande, &bilan.distant) {
            (Demande::Distante(DemandeDistante::Envoyer { sources, .. }), Some(fait))
                if fait.est_sans_defaut() && !bilan.annulee =>
            {
                sources.iter().map(CleDeChemin::de).collect()
            }
            _ => HashSet::new(),
        };
        let paires = match &bilan.faite {
            Some(Faite::RenommageDistant { paires }) => &paires[..],
            _ => &[],
        };
        if entames.is_empty() && paires.is_empty() {
            return;
        }
        for venu in self.venus.values_mut().flatten() {
            if !renvoyees.contains(&CleDeChemin::de(&venu.copie)) {
                venu.entamer(&surs, Sort::Parti);
                venu.entamer(en_doute, Sort::EnDoute);
            }
            for (de, vers) in paires {
                if let Some(suivi) = suivre(&venu.original, de, vers) {
                    venu.original = suivi;
                }
            }
        }
    }

    /// Un compte vient de voir que ces éléments ne sont plus chez leur hôte.
    pub(crate) fn dire_partis(&mut self, partis: &[LieuDistant]) {
        for venu in self.venus.values_mut().flatten() {
            venu.entamer(partis, Sort::Parti);
        }
    }

    /// Les copies de l'opération `rang` qui sont les seules, ou le sont peut-être.
    fn seules(&self, rang: u64) -> impl Iterator<Item = &Rapportee> {
        let venus = self.venus.get(&rang).into_iter().flatten();
        venus.filter(|venu| venu.est_seule())
    }

    /// Vrai si l'entrée de ce `rang` ne ferait que jeter des copies dont c'est le seul exemplaire.
    pub(super) fn tout_est_seul(&self, rang: u64) -> bool {
        (self.venus.get(&rang)).is_some_and(|venus| venus.iter().all(Rapportee::est_seule))
    }

    /// Vrai si Ctrl+Z n'a plus rien à défaire dans la dernière entrée du journal.
    pub(super) fn le_dernier_est_seul(&self) -> bool {
        matches!(self.journal.dernier(), Some(Entree::Operation(_)))
            && (self.journal.dernier_rang()).is_some_and(|rang| self.tout_est_seul(rang))
    }

    /// Retire de ce que Ctrl+Z va jeter les copies dont l'original n'est plus : l'avis qui le dit, s'il y en a.
    pub(super) fn garder_les_seules(
        &self,
        rang: u64,
        a_annuler: &mut AAnnuler,
        fenetre: u64,
    ) -> Option<Suite> {
        let Faite::Copie { copies } = &mut a_annuler.faite else {
            return None;
        };
        let hote = hote_cite(&self.seules(rang).next()?.original.hote);
        let seules: HashMap<_, _> = (self.seules(rang))
            .map(|v| (CleDeChemin::de(&v.copie), v.sort))
            .collect();
        let (gardees, jetees): (Vec<_>, Vec<_>) = std::mem::take(copies)
            .into_iter()
            .partition(|copie| seules.contains_key(&CleDeChemin::de(copie)));
        *copies = jetees;
        let ou = citer(&hote);
        let debut = match (&gardees[..], copies.is_empty()) {
            ([], _) => return None,
            (_, true) => "Rien n'a été annulé".to_owned(),
            ([seule], false) => format!("{} reste sur ce PC", citer(&nom_de(seule))),
            (plusieurs, false) => format!("{} restent sur ce PC", elements(plusieurs.len())),
        };
        let est_en_doute = |copie| seules[&CleDeChemin::de(copie)] == Sort::EnDoute;
        let pourquoi = match (gardees.len(), gardees.iter().any(est_en_doute)) {
            (1, false) => format!("l'original n'est plus sur {ou}, c'est la seule copie."),
            (1, true) => {
                format!("l'original n'est peut-être plus sur {ou}, ce serait alors la seule copie.")
            }
            (_, false) => {
                format!("les originaux ne sont plus sur {ou}, ce sont les seules copies.")
            }
            (_, true) => {
                format!(
                    "les originaux ne sont peut-être plus tous sur {ou}, et ces copies pourraient être les seules."
                )
            }
        };
        let texte = format!("{debut} : {pourquoi}");
        // Le reste part à la corbeille, et son propre avis viendrait par-dessus.
        Some(match copies.is_empty() {
            true => Suite::Avis { fenetre, texte },
            false => Suite::Manque {
                fenetre,
                manque: AvisDeManque::simple(texte),
            },
        })
    }
}

/// Où est maintenant `lieu`, si `de` est devenu `vers`, lui ou un dossier au-dessus.
fn suivre(lieu: &LieuDistant, de: &LieuDistant, vers: &LieuDistant) -> Option<LieuDistant> {
    if !est_le_meme(&lieu.hote, &de.hote) || !lieu.chemin.est_dans(&de.chemin) {
        return None;
    }
    let dessous = (lieu.chemin.segments()).skip(de.chemin.segments().count());
    let joindre = |chemin: CheminDistant, nom| chemin.joindre(&nom);
    Some(vers.avec(dessous.fold(vers.chemin.clone(), joindre)))
}
