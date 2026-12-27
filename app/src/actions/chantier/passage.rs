//! La fin d'une opération, telle que la vit ce qui a été demandé avant elle : une demande qui attend son tour, ou
//! dont la lecture préalable (le presse-papiers, des résultats) dure encore. Un chemin y est un nom, et un nom change
//! de main : la demande suit son élément (`suivi.rs`), ou s'abandonne si un autre a pu prendre sa place.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use recif_core::chemin::{CleDeChemin, ClesDesAncetres, memes_composants};
use recif_core::depot::retirer_les_arrives;
use recif_core::distant::BilanDistant;
use recif_sys::operations::{Bilan, BilanDArchive, Demande, chemins_de, departs};

use super::Operation;
use super::avis::{DU_NOUVEAU, NOM_REPRIS, PAS_TOUT_FAIT, PLUS_LA_MEME};
use super::depart::{se_touchent, sont_liees};
use super::suivi::{Suivi, cle, paires};

#[derive(Debug)]
pub(super) struct Passage {
    /// `None` : une lecture refusée, dont on ne sait pas toujours ce qu'elle visait.
    demande: Option<Arc<Demande>>,
    a_tout_fait: bool,
    /// Les chemins d'où un élément est parti, déplacé ou effacé.
    quittes: HashSet<CleDeChemin>,
    /// Où un élément est arrivé.
    poses: Vec<PathBuf>,
    /// Ce qui a été déplacé, d'où vers où, sauf d'un départ où il y a de nouveau quelque chose.
    arrives: Vec<(PathBuf, PathBuf)>,
    suivi: Suivi,
}

/// Ce qu'une demande retient de son geste, pendant que ses chemins changent.
#[derive(Debug, Default)]
pub(super) struct Memoire {
    /// Ceux de ses chemins dont l'élément s'en est allé sans pouvoir être suivi : ce qui y arriverait ensuite serait un
    /// autre.
    partis: Vec<PathBuf>,
    /// Pour chaque source d'une copie, dans l'ordre, vrai si elle venait d'un autre dossier que celui où elle va.
    d_ailleurs: Vec<bool>,
}

impl Memoire {
    /// Au geste, ou dès que ce que vise `demande` est connu.
    pub fn de(demande: &Demande) -> Self {
        let d_ailleurs = match demande {
            Demande::Copier { sources, dossier } => {
                sources.iter().map(|s| !est_dans_ce(s, dossier)).collect()
            }
            _ => Vec::new(),
        };
        Self {
            partis: Vec::new(),
            d_ailleurs,
        }
    }

    /// Une copie part : ce qui est arrivé de lui-même là où elle le mettrait la quitte, un doublon n'a pas été demandé.
    /// Pas avant son départ : une autre opération pouvait l'en faire repartir. Rend combien l'ont quittée.
    pub fn ecarter_les_arrives(&mut self, demande: &mut Demande) -> usize {
        let Demande::Copier { sources, dossier } = demande else {
            return 0;
        };
        let nombre = sources.len();
        let mut d_ailleurs = std::mem::take(&mut self.d_ailleurs).into_iter();
        sources.retain(|s| !(d_ailleurs.next() == Some(true) && est_dans_ce(s, dossier)));
        nombre - sources.len()
    }
}

/// Ce qu'un [`Passage`] fait d'une demande.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Effet {
    Aucun,
    /// Elle a changé.
    Suivie,
    /// Elle ne se fait pas ; l'avis à dire.
    Abandon(&'static str),
}

impl Passage {
    /// La fin de `finie`, sur `bilan`.
    pub fn de(finie: &Operation, bilan: &Bilan) -> Self {
        let suivi = Suivi::de(&finie.nature, bilan);
        let paires = paires(bilan);
        let quittes = if bilan.autre_element {
            HashSet::new()
        } else {
            let mut quittes: HashSet<_> = (partis_de(&finie.demande).iter())
                .chain(paires.iter().map(|(avant, _)| avant))
                .map(|c| cle(c))
                .collect();
            for reste in &bilan.restes {
                quittes.remove(&cle(reste));
            }
            quittes
        };
        Self {
            demande: Some(Arc::clone(&finie.demande)),
            a_tout_fait: a_tout_fait(finie, bilan),
            quittes,
            poses: bilan.crees.iter().chain(&bilan.douteux).cloned().collect(),
            arrives: (paires.into_iter())
                .filter(|(avant, _)| !suivi.est_repris(avant))
                .collect(),
            suivi,
        }
    }

    /// Un collage ou des résultats, une fois lus, ne se font pas.
    pub fn refus() -> Self {
        Self::sans_rien(None)
    }

    /// `demande`, qui se préparait, ne se fait pas.
    pub fn refus_de(demande: Arc<Demande>) -> Self {
        Self::sans_rien(Some(demande))
    }

    fn sans_rien(demande: Option<Arc<Demande>>) -> Self {
        Self {
            demande,
            a_tout_fait: false,
            quittes: HashSet::new(),
            poses: Vec::new(),
            arrives: Vec::new(),
            suivi: Suivi::default(),
        }
    }

    pub fn a_tout_fait(&self) -> bool {
        self.a_tout_fait
    }

    /// Vrai si `demande` a pu changer de chemin en le suivant.
    pub fn emmene(&self, demande: &Demande) -> bool {
        self.suivi.vaut_pour(demande)
    }

    /// Vrai si l'une de `cibles`, ou un élément dessous, vient d'être créé ou remplacé. Un élément que l'opération a
    /// renommé reste le même : sa suppression le suit.
    pub fn a_mis_du_nouveau(&self, demande: &Demande, cibles: &[PathBuf]) -> bool {
        let suit = self.suivi.vaut_pour(demande);
        let renomme = |cible: &&PathBuf| suit && self.suivi.suivre(cible).is_some();
        let cibles: Vec<PathBuf> = cibles.iter().filter(|c| !renomme(c)).cloned().collect();
        se_touchent(&self.poses, &cibles)
    }

    /// Vrai si l'opération a mis quelque chose que `chemins` vont faire repartir.
    pub fn repart_avec(&self, chemins: &[PathBuf]) -> bool {
        if self.arrives.is_empty() {
            return false;
        }
        let arrivees: Vec<PathBuf> = self.arrives.iter().map(|(_, a)| a.clone()).collect();
        se_touchent(chemins, &arrivees)
    }

    /// Retire de `sources`, à déplacer dans `dossier`, ce qu'elle vient d'y mettre.
    pub fn retirer_les_arrives(&self, sources: &mut Vec<PathBuf>, dossier: &Path) {
        if !self.arrives.is_empty() {
            retirer_les_arrives(sources, dossier, &self.arrives);
        }
    }

    /// Fait vivre cette fin à `demande`.
    pub fn changer(&self, demande: &mut Demande, memoire: &mut Memoire) -> Effet {
        // Elle a l'identité de ses cibles (`Operation::temoins`).
        if est_une_suppression(demande) {
            return effet(self.suivi.rebaser(demande));
        }
        let avant = vises(demande);
        if avant.iter().any(|chemin| self.suivi.est_repris(chemin)) {
            return Effet::Abandon(NOM_REPRIS);
        }
        let mut perdus = Vec::new();
        for parti in &mut memoire.partis {
            match self.suivi.suivre(parti) {
                Some(suivi) => *parti = suivi,
                None => perdus.push(parti.clone()),
            }
        }
        let change = self.suivi.rebaser(demande);
        for (avant, apres) in avant.iter().zip(vises(demande)) {
            let suivi = self.suivi.suivre(avant).as_ref() == Some(&apres);
            if *avant == apres && !suivi && self.est_quitte(avant) {
                perdus.push(avant.clone());
                memoire.partis.push(avant.clone());
            }
        }
        if !perdus.is_empty() && se_touchent(&self.poses, &perdus) {
            return Effet::Abandon(NOM_REPRIS);
        }
        effet(change)
    }

    /// Pourquoi une suppression de résultats encore en relecture ne se fait pas. Personne n'a l'identité de ses cibles :
    /// elle est jugée sur les chemins (R685).
    fn refuse(&self, demande: &Demande) -> Option<&'static str> {
        let (Demande::Corbeille { cibles } | Demande::Supprimer { cibles }) = demande else {
            return None;
        };
        let liee = |autre: &Demande| sont_liees(autre, demande);
        if !self.a_tout_fait && self.demande.as_deref().is_none_or(liee) {
            Some(PAS_TOUT_FAIT)
        } else if cibles.iter().any(|cible| self.suivi.est_repris(cible)) {
            Some(PLUS_LA_MEME)
        } else {
            self.a_mis_du_nouveau(demande, cibles).then_some(DU_NOUVEAU)
        }
    }

    /// L'élément de `chemin`, ou un dossier au-dessus, est parti.
    fn est_quitte(&self, chemin: &Path) -> bool {
        !self.quittes.is_empty()
            && (ClesDesAncetres::de(chemin).iter()).any(|cle| self.quittes.contains(cle))
    }
}

/// Fait vivre à `demande`, dont la lecture vient de finir, les fins survenues depuis le geste, dans l'ordre. Rend sa
/// mémoire, ou l'avis qui dit pourquoi elle ne se fait pas.
pub(super) fn rejouer(
    passages: &[Rc<Passage>],
    demande: &mut Demande,
) -> Result<Memoire, &'static str> {
    let mut memoire = Memoire::de(demande);
    for passage in passages {
        if let Some(raison) = passage.refuse(demande) {
            return Err(raison);
        }
        if let Effet::Abandon(raison) = passage.changer(demande, &mut memoire) {
            return Err(raison);
        }
    }
    Ok(memoire)
}

fn effet(change: bool) -> Effet {
    if change { Effet::Suivie } else { Effet::Aucun }
}

fn est_une_suppression(demande: &Demande) -> bool {
    matches!(
        demande,
        Demande::Corbeille { .. } | Demande::Supprimer { .. }
    )
}

/// Vrai si `chemin` est directement dans `dossier`.
fn est_dans_ce(chemin: &Path, dossier: &Path) -> bool {
    chemin
        .parent()
        .is_some_and(|d| memes_composants(d, dossier))
}

/// Ce que `demande` a pris où il était, si elle a tout fait : ce qu'elle déplaçait dans son propre dossier y est encore.
fn partis_de(demande: &Demande) -> Vec<PathBuf> {
    let mut partis = departs(demande);
    if let Demande::Deplacer { dossier, .. } = demande {
        partis.retain(|chemin| !est_dans_ce(chemin, dossier));
    }
    partis
}

/// Les éléments que le geste a désignés, dans le même ordre avant et après un suivi ; pas les noms à prendre, dont
/// seul le dossier est désigné. Ce qui se restaure revient sous son nom, où que ce soit.
fn vises(demande: &Demande) -> Vec<PathBuf> {
    match demande {
        Demande::Copier { sources, dossier } | Demande::Deplacer { sources, dossier } => {
            sources.iter().chain([dossier]).cloned().collect()
        }
        Demande::Corbeille { cibles } | Demande::Supprimer { cibles } => cibles.clone(),
        Demande::Renommer { chemin, .. } => vec![chemin.clone()],
        Demande::RenommerEnLot { paires } => {
            paires.iter().map(|(avant, _)| avant.clone()).collect()
        }
        Demande::Creer { dossier, .. } => vec![dossier.clone()],
        Demande::Compresser { sources, archive } => {
            let dossier = archive.parent().map(Path::to_owned);
            sources.iter().cloned().chain(dossier).collect()
        }
        Demande::Extraire { archive, dossier } => vec![archive.clone(), dossier.clone()],
        Demande::Distante(_) => chemins_de(demande),
        Demande::Inverse(_) => Vec::new(),
    }
}

/// Vrai si l'opération a fait tout ce qui lui était demandé. Un élément dont Windows n'a rien dit ne
/// compte pas pour fait ; un dossier fusionné, si, et un élément ignoré, non.
fn a_tout_fait(finie: &Operation, bilan: &Bilan) -> bool {
    finie.sans_effet.is_none()
        && !bilan.annulee
        && !bilan.autre_element
        && bilan.erreurs.is_empty()
        && bilan.sautes == 0
        && bilan.tus == 0
        && bilan.modifies.is_empty()
        && bilan
            .archive
            .as_ref()
            .is_none_or(BilanDArchive::est_complet)
        && (bilan.distant.as_ref()).is_none_or(BilanDistant::est_complet)
}
