//! Les disques qui portent des images des jeux d'une page (choisies, d'un magasin, d'un programme) sans en porter
//! aucune fiche : ils se vérifient comme ceux des fiches, et rien ne s'y lit avant leur réponse.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use super::{Connue, PageMontree};
use crate::contenu::Fiches;
use crate::ouvriers::volume_de;
use crate::panneau::Panneau;

/// Un de ces disques. Une image sert à le demander tout entier : qu'elle y soit ou non, il a répondu.
pub(super) struct Porteur {
    image: PathBuf,
    connue: Connue,
}

/// Les disques sans fiche, chacun par une de ses images. Ceux d'`avant` restent tels quels, une demande en route
/// comprise.
pub(super) fn porteurs(
    fiches: &Fiches,
    mut avant: HashMap<OsString, Porteur>,
) -> HashMap<OsString, Porteur> {
    let images = (fiches.values().filter_map(|fiche| fiche.jeu.as_ref()))
        .flat_map(|jeu| jeu.images())
        .map(|image| (volume_de(image.fichier()), image));
    let mut portees: HashMap<OsString, PathBuf> = HashMap::new();
    for (volume, image) in images {
        portees
            .entry(volume)
            .or_insert_with(|| image.fichier().to_path_buf());
    }
    if !portees.is_empty() {
        for nom in fiches.keys() {
            portees.remove(&volume_de(Path::new(nom)));
        }
    }
    let porteur = |(volume, image)| {
        let porteur = avant.remove(&volume).unwrap_or_else(|| Porteur {
            image,
            connue: Connue::default(),
        });
        (volume, porteur)
    };
    portees.into_iter().map(porteur).collect()
}

impl PageMontree {
    /// Ce qui est su de chaque chemin qui se vérifie : les fiches, puis les disques qui n'en ont pas.
    pub(super) fn a_verifier(&mut self) -> impl Iterator<Item = (&Path, &mut Connue)> {
        let fiches = self.connues.iter_mut();
        let porteurs = self.porteurs.values_mut();
        fiches
            .map(|(nom, connue)| (Path::new(nom), connue))
            .chain(porteurs.map(|porteur| (&*porteur.image, &mut porteur.connue)))
    }

    /// Ce qui est su de ce chemin, et vrai s'il est celui d'une fiche.
    pub(super) fn verifie(&mut self, nom: &OsStr) -> Option<(&mut Connue, bool)> {
        if let Some(connue) = self.connues.get_mut(nom) {
            return Some((connue, true));
        }
        let mut porteurs = self.porteurs.values_mut();
        let porteur = porteurs.find(|porteur| porteur.image.as_os_str() == nom)?;
        Some((&mut porteur.connue, false))
    }

    /// Un disque n'a pas encore dit ce que sont ses fiches, ou la racine d'un projet.
    pub(super) fn verifie_encore(&self) -> bool {
        let porteurs = self.porteurs.values().map(|porteur| &porteur.connue);
        (self.connues.values().chain(porteurs)).any(|connue| connue.en_route || connue.regard != 0)
    }

    /// F5 : les images de chaque disque se relisent quand il aura répondu.
    fn revoir(&mut self) {
        let demandes = self.a_verifier().filter(|(_, connue)| connue.en_route);
        self.a_revoir = demandes.map(|(chemin, _)| volume_de(chemin)).collect();
    }
}

impl Panneau {
    /// Voir [`PageMontree::revoir`] ; seuls les jeux ont des images à eux.
    pub(in crate::panneau) fn revoir_les_images(&mut self) {
        let page = self.page_montree_mut();
        if let Some(page) = page.filter(|page| page.est_celle_des_jeux()) {
            page.revoir();
        }
    }

    /// Dit à la liste les disques sans fiche qu'elle attend ; vrai si ce ne sont plus les mêmes.
    pub(super) fn dire_les_disques_des_images(&self) -> bool {
        let Some(page) = self.page_montree() else {
            return false;
        };
        let attendus = (page.porteurs.iter())
            .filter(|(_, porteur)| porteur.connue.etat.attend_son_disque())
            .map(|(volume, _)| volume.clone())
            .collect();
        self.contenu.borrow_mut().attendre_pour_les_images(attendus)
    }

    /// Ces disques viennent de répondre ; vrai si la liste a des images à y relire.
    pub(super) fn disques_revenus(&mut self, revenus: &HashSet<OsString>) -> bool {
        let Some(page) = self.page_montree_mut() else {
            return false;
        };
        let a_revoir: HashSet<OsString> = page.a_revoir.intersection(revenus).cloned().collect();
        if a_revoir.is_empty() {
            return false;
        }
        page.a_revoir.retain(|volume| !a_revoir.contains(volume));
        self.contenu.borrow_mut().revoir_les_images_de(a_revoir);
        true
    }
}
