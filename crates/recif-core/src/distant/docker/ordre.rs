//! Dans quel ordre conduire les conteneurs d'un projet : ce dont un autre dépend d'abord, à l'envers pour arrêter (R2660).
//!
//! Compose écrit ces dépendances sur chaque conteneur. Un réseau partagé en est une aussi : Docker refuse de démarrer celui qui
//! l'emprunte avant celui qui le prête. Ces textes ne servent qu'à trier : aucun n'entre dans une commande.

use std::collections::{HashMap, HashSet};
use std::fmt;

use super::lecture::lignes_marquees;
use super::{CONTENEURS_MAX, Conteneur, IdConteneur, PanneDocker, Parc};

const AUTRE_CONTENEUR: &str = "container:";
/// Les chiffres d'un identifiant que Docker montre d'office.
const ID_COURT: usize = 12;

/// Ce que le réglage d'un conteneur dit de ce qu'une action lui fait, à lui ou aux autres. Il ne change pas de sa vie.
#[derive(Clone, PartialEq, Eq)]
pub struct Reglage {
    /// Son réseau, comme Docker le nomme : « bridge », « container:… », ou le nom d'un réseau.
    pub reseau: String,
    /// Lancé avec `--rm` : Docker l'efface dès qu'il s'arrête.
    pub jetable: bool,
}

/// Sans nommer le réseau.
impl fmt::Debug for Reglage {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Reglage(jetable : {})", self.jetable)
    }
}

pub type Reglages = HashMap<IdConteneur, Reglage>;

/// Des conteneurs rangés par niveaux : chacun ne dépend que de ceux des niveaux d'avant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ordre {
    pub niveaux: Vec<Vec<IdConteneur>>,
    /// Faux si des dépendances tournent en rond ou ne se lisent pas : les conteneurs sont tous là, mais leur ordre n'est pas
    /// assuré.
    pub sur: bool,
}

/// Les services dont dépend un conteneur, de son étiquette `com.docker.compose.depends_on` : « base:service_started:false », séparés
/// par des virgules, et les anciennes formes plus courtes. `None` si elle ne se lit pas.
pub(super) fn services(etiquette: &str) -> Option<Vec<String>> {
    if etiquette.is_empty() {
        return Some(Vec::new());
    }
    let service = |morceau: &str| {
        let mut parts = morceau.split(':');
        let nom = parts.next().unwrap_or_default();
        let signe = |c: char| c.is_ascii_alphanumeric() || "._-".contains(c);
        let bon = !nom.is_empty() && nom.chars().all(signe) && parts.count() <= 2;
        bon.then(|| nom.to_owned())
    };
    etiquette.split(',').map(service).collect()
}

/// La réponse à [`Reglages`](crate::distant::commande::CommandeDocker::Reglages).
pub fn lire_les_reglages(reponse: &[u8]) -> Result<Reglages, PanneDocker> {
    let mut reglages = Reglages::new();
    for ligne in lignes_marquees(reponse) {
        let lue =
            ligne.and_then(|ligne| serde_json::from_slice::<(String, String, bool)>(ligne).ok());
        let (id, reseau, jetable) = lue.ok_or(PanneDocker::Illisible)?;
        let id = IdConteneur::new(&id).ok_or(PanneDocker::Illisible)?;
        let reglage = Reglage { reseau, jetable };
        if reglages.len() == CONTENEURS_MAX || reglages.insert(id, reglage).is_some() {
            return Err(PanneDocker::Illisible);
        }
    }
    Ok(reglages)
}

/// Range `vises` ; `reglages` : `None` s'ils n'ont pas pu se lire. Un service ou un conteneur qui n'est pas parmi eux ne compte pas :
/// l'action ne le touche pas.
pub(super) fn ranger(vises: &[Conteneur], reglages: Option<&Reglages>) -> Ordre {
    let mut sur = reglages.is_some() && vises.iter().all(|c| c.depend_de.is_some());
    let mut avant: Vec<HashSet<usize>> = (vises.iter())
        .map(|c| {
            let services = c.depend_de.iter().flatten();
            let services = services.flat_map(|service| du_service(vises, service));
            let preteur =
                reglages.and_then(|reglages| preteur(vises, &reglages.get(&c.id)?.reseau));
            services.chain(preteur.into_iter().flatten()).collect()
        })
        .collect();
    let (mut niveaux, mut restent) = (Vec::new(), (0..vises.len()).collect::<Vec<_>>());
    while !restent.is_empty() {
        let (mut prets, attendent): (Vec<_>, Vec<_>) =
            (restent.iter()).partition(|&&rang| avant[rang].is_empty());
        restent = attendent;
        if prets.is_empty() {
            // Ils tournent en rond.
            sur = false;
            prets = std::mem::take(&mut restent);
        }
        for liens in &mut avant {
            liens.retain(|rang| !prets.contains(rang));
        }
        niveaux.push(prets.iter().map(|&rang| vises[rang].id.clone()).collect());
    }
    Ordre { niveaux, sur }
}

/// Les rangs des conteneurs de ce service.
fn du_service(vises: &[Conteneur], service: &str) -> Vec<usize> {
    let rangs = vises.iter().enumerate();
    let siens = rangs.filter(|(_, c)| c.service.as_deref() == Some(service));
    siens.map(|(rang, _)| rang).collect()
}

/// Ceux de `parc`, hors des `vises`, qui passent par le réseau de l'un d'eux, ou par celui d'un autre qui y passe.
pub(super) fn emprunteurs(vises: &[Conteneur], parc: &Parc, reglages: &Reglages) -> Vec<Conteneur> {
    let mut pris = vises.to_vec();
    loop {
        let emprunte = |c: &&Conteneur| {
            let reglage = reglages.get(&c.id);
            // Hors de son projet, un nom de service ne désigne personne.
            let reseau = reglage.filter(|r| r.reseau.starts_with(AUTRE_CONTENEUR));
            let preteur = reseau.and_then(|r| preteur(&pris, &r.reseau));
            preteur.is_some_and(|rangs| !rangs.is_empty()) && pris.iter().all(|p| p.id != c.id)
        };
        let neufs: Vec<_> = parc.conteneurs().filter(emprunte).cloned().collect();
        if neufs.is_empty() {
            return pris.split_off(vises.len());
        }
        pris.extend(neufs);
    }
}

/// Ceux dont `reseau` est le réseau, s'il est emprunté. Compose et Docker écrivent « container: » et l'identifiant ; les autres formes
/// se comprennent aussi.
fn preteur(vises: &[Conteneur], reseau: &str) -> Option<Vec<usize>> {
    if let Some(service) = reseau.strip_prefix("service:") {
        return Some(du_service(vises, service));
    }
    let autre = reseau.strip_prefix(AUTRE_CONTENEUR)?;
    let nom = autre.strip_prefix('/').unwrap_or(autre);
    let place = |lui: &dyn Fn(&Conteneur) -> bool| vises.iter().position(lui);
    let rang = place(&|c| c.id.texte() == autre)
        .or_else(|| place(&|c| c.nom == nom))
        .or_else(|| place(&|c| autre.len() >= ID_COURT && c.id.texte().starts_with(autre)));
    Some(rang.into_iter().collect())
}

#[cfg(test)]
mod tests;
