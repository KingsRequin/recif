//! Un même renommage vu plusieurs fois (R1231, R1232). Chaque panneau a sa surveillance, qui rapporte tout à
//! son heure, dans l'ordre : ce qu'un premier, ou Récif qui l'a fait, a déjà fait suivre (affichages retenus,
//! pages) ne se refait pas quand les autres le rapportent, sans quoi `a → b` puis `c → a` emmènerait en `b`
//! l'élément venu de `c`.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};

use recif_core::chemin::{CleDeChemin, memes_composants, rebaser};
use recif_core::lot::est_provisoire;
use recif_core::noms_suivis::Deplacements;

use crate::ouvriers::nouvelle_generation;

type Paire = (PathBuf, PathBuf);

thread_local! {
    /// Les surveillances armées, sur le fil de l'interface.
    static ECOUTES: RefCell<HashMap<u64, Poste>> = RefCell::default();
}

/// Vrai si ces deux chemins désignent le même élément. Le nom compte à la lettre : `a → A` n'est pas `A → a`.
fn meme_element(a: &Path, b: &Path) -> bool {
    a.file_name() == b.file_name() && meme_dossier(a.parent(), b.parent())
}

fn meme_dossier(a: Option<&Path>, b: Option<&Path>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => memes_composants(a, b),
        (a, b) => a == b,
    }
}

/// Vrai si `chemin` passe par un nom provisoire d'un renommage en lot.
fn est_une_etape(chemin: &Path) -> bool {
    chemin.iter().any(est_provisoire)
}

/// Une surveillance armée.
struct Poste {
    /// Le dossier surveillé, tel que son panneau l'écrit.
    dossier: PathBuf,
    /// Elle voit aussi dans les sous-dossiers.
    dessous: bool,
    /// Ce que d'autres ont déjà fait suivre et qu'elle rapportera, comme elle l'écrira.
    attendus: VecDeque<Paire>,
}

impl Poste {
    /// Comment elle rapportera ce renommage ; `None` si elle ne le voit pas.
    fn verra(&self, (ancien, nouveau): &Paire) -> Option<Paire> {
        let dossier = &self.dossier;
        // Le dossier lui-même, ou un de ses parents : elle dira où il est allé.
        if let Some(suivi) = rebaser(dossier, ancien, nouveau) {
            return Some((dossier.clone(), suivi));
        }
        let vu = |chemin: &Path| {
            rebaser(chemin, dossier, dossier)
                .filter(|chemin| self.dessous || chemin.parent() == Some(dossier))
        };
        Some((vu(ancien)?, vu(nouveau)?))
    }

    /// Ces renommages sont déjà suivis : elle rapportera ceux qu'elle voit.
    fn attendre(&mut self, paires: &[Paire]) {
        let vus: Vec<Paire> = paires.iter().filter_map(|p| self.verra(p)).collect();
        self.attendus.extend(vus);
    }

    /// Son panneau écrit maintenant son dossier `dossier`.
    fn ecrire(&mut self, dossier: &Path) {
        for (ancien, nouveau) in &mut self.attendus {
            for chemin in [ancien, nouveau] {
                if let Some(corrige) = rebaser(chemin, &self.dossier, dossier) {
                    *chemin = corrige;
                }
            }
        }
        self.dossier = dossier.to_path_buf();
    }

    /// Elle rapporte `paire` ; vrai si une autre l'a déjà fait suivre.
    fn rapporte(&mut self, paire: &Paire) -> bool {
        let rang = (self.attendus.iter()).position(|(ancien, nouveau)| {
            meme_element(ancien, &paire.0) && meme_element(nouveau, &paire.1)
        });
        if rang == Some(0) {
            self.attendus.pop_front();
            return true;
        }
        // D'un même dossier tout arrive dans l'ordre : ce qui précédait ne viendra plus.
        let dossier = paire.0.parent();
        let mut ici = 0..;
        self.attendus.retain(|(ancien, _)| {
            let ici = ici.next();
            let passe = rang.is_none() || ici <= rang;
            !(passe && meme_dossier(ancien.parent(), dossier))
        });
        rang.is_some()
    }
}

/// La place d'une surveillance parmi les autres, tant qu'elle vit.
pub(super) struct Ecoute(u64);

impl Ecoute {
    /// La surveillance de `dossier` est armée ; `dessous` : de ses sous-dossiers aussi.
    pub fn de(dossier: &Path, dessous: bool) -> Self {
        let numero = nouvelle_generation();
        let poste = Poste {
            dossier: dossier.to_path_buf(),
            dessous,
            attendus: VecDeque::new(),
        };
        ECOUTES.with_borrow_mut(|ecoutes| ecoutes.insert(numero, poste));
        Self(numero)
    }

    /// Le chemin de son dossier s'est corrigé (sa vraie casse, un nom court devenu long) : c'est ainsi que son
    /// panneau rapportera.
    pub fn ecrire(&self, dossier: &Path) {
        ECOUTES.with_borrow_mut(|ecoutes| {
            if let Some(poste) = ecoutes.get_mut(&self.0) {
                poste.ecrire(dossier);
            }
        });
    }

    #[cfg(test)]
    pub fn attendus(&self) -> usize {
        ECOUTES.with_borrow(|ecoutes| ecoutes[&self.0].attendus.len())
    }

    /// Le détail de ce qu'elle a vu est perdu : elle ne rapportera rien de ce qui précède.
    pub fn oublier(&self) {
        ECOUTES.with_borrow_mut(|ecoutes| {
            if let Some(poste) = ecoutes.get_mut(&self.0) {
                poste.attendus.clear();
            }
        });
    }

    /// De ces renommages, dans l'ordre où cette surveillance les rapporte, ceux que personne n'a encore fait
    /// suivre ; les autres surveillances qui les verront ne les referont pas. Un passage par un nom provisoire
    /// n'est qu'une étape d'un renommage en lot : le chantier dira où chacun est arrivé.
    pub fn neufs(&self, mut paires: Vec<Paire>) -> Vec<Paire> {
        paires.retain(|(ancien, nouveau)| !est_une_etape(ancien) && !est_une_etape(nouveau));
        ECOUTES.with_borrow_mut(|ecoutes| {
            if let Some(poste) = ecoutes.get_mut(&self.0) {
                paires.retain(|paire| !poste.rapporte(paire));
            }
            for (_, poste) in ecoutes.iter_mut().filter(|(numero, _)| **numero != self.0) {
                poste.attendre(&paires);
            }
        });
        paires
    }
}

/// Récif vient de faire ces déplacements, d'un bloc, et de les faire suivre : aucune surveillance ne les refera.
/// Un changement de dossier n'est pas un renommage pour elles, il n'en reviendra rien ; ni de celui qui prend le
/// nom d'un autre du même lot, ou qui en a gardé un provisoire : elles n'en voient que des étapes
/// ([`recif_core::lot::etages`]).
pub fn deja_suivis(suivis: &Deplacements) {
    let paires = suivis.paires();
    let quittes: HashSet<_> = (paires.iter())
        .map(|(ancien, _)| CleDeChemin::des_composants(ancien))
        .collect();
    let en_etapes = |ancien: &Path, nouveau: &Path| {
        let voulu = CleDeChemin::des_composants(nouveau);
        voulu != CleDeChemin::des_composants(ancien) && quittes.contains(&voulu)
    };
    let renommes: Vec<Paire> = (paires.iter())
        .filter(|(ancien, nouveau)| ancien.parent() == nouveau.parent())
        .filter(|(ancien, nouveau)| !en_etapes(ancien, nouveau))
        .filter(|(ancien, nouveau)| !est_une_etape(ancien) && !est_une_etape(nouveau))
        .cloned()
        .collect();
    if renommes.is_empty() {
        return;
    }
    ECOUTES.with_borrow_mut(|ecoutes| {
        for poste in ecoutes.values_mut() {
            poste.attendre(&renommes);
        }
    });
}

impl Drop for Ecoute {
    fn drop(&mut self) {
        // À la fin du fil, la table a pu partir avant.
        let _ = ECOUTES.try_with(|ecoutes| ecoutes.borrow_mut().remove(&self.0));
    }
}

#[cfg(test)]
mod tests;
