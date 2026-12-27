//! Où est un onglet : dans un dossier, sur une page, sur la corbeille ou les Récents, qui n'en sont pas, ou dans un lieu
//! distant, dont rien n'a de chemin sur ce PC (R2200). « Partout » n'est aucun dossier non plus, même si l'onglet en
//! garde un derrière : ce qui agit sur la liste demande [`Panneau::dossier`].

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use recif_core::distant::{Ailleurs, Alias, LieuDistant};
use recif_core::historique::Lieu;
use recif_core::pages::{IdPage, LieuSansPage};

use super::Panneau;
use super::ailleurs::AilleursMontre;
use super::corbeille::{self, CorbeilleMontree};
use super::page::PageMontree;
use super::recents::{self, RecentsMontres};
use crate::ailleurs::adresse::{DOCKER, TELEPHONE, nom_de_l_hote};
use crate::navigation::nom_du_dossier;
use crate::{exterieur, pages};

pub(super) enum Emplacement {
    Dossier(PathBuf),
    Page(Box<PageMontree>),
    /// Un lieu comme une page, mais aucune (R1403).
    Corbeille(Box<CorbeilleMontree>),
    /// De même (R1405).
    Recents(Box<RecentsMontres>),
    /// Un lieu d'un serveur ou d'un téléphone.
    Ailleurs(Box<AilleursMontre>),
}

/// Ce qu'est l'endroit d'un onglet, quoi qu'on y cherche. Ce qui agit selon lui les nomme tous : un nouveau
/// genre ne passe pas pour un dossier, dont les gestes viseraient les vrais fichiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GenreDEndroit {
    Dossier,
    Page,
    Corbeille,
    Recents,
    Ailleurs,
}

impl GenreDEndroit {
    /// Celui de cette page, ou de ce lieu.
    pub fn de(id: &IdPage) -> Self {
        match id.lieu() {
            None => Self::Page,
            Some(LieuSansPage::Corbeille) => Self::Corbeille,
            Some(LieuSansPage::Recents) => Self::Recents,
        }
    }
}

impl Emplacement {
    pub(super) fn de(lieu: &Lieu) -> Self {
        if let Some(distant) = &lieu.ailleurs {
            return Self::Ailleurs(Box::new(AilleursMontre::nouveau(distant.clone())));
        }
        let Some(id) = &lieu.page else {
            return Self::Dossier(lieu.chemin.clone());
        };
        match id.lieu() {
            Some(LieuSansPage::Corbeille) => Self::Corbeille(Box::default()),
            Some(LieuSansPage::Recents) => Self::Recents(Box::default()),
            None => Self::Page(Box::new(PageMontree::nouvelle(id.clone()))),
        }
    }
}

impl Panneau {
    pub fn genre(&self) -> GenreDEndroit {
        match self.emplacement {
            Emplacement::Dossier(_) => GenreDEndroit::Dossier,
            Emplacement::Page(_) => GenreDEndroit::Page,
            Emplacement::Corbeille(_) => GenreDEndroit::Corbeille,
            Emplacement::Recents(_) => GenreDEndroit::Recents,
            Emplacement::Ailleurs(_) => GenreDEndroit::Ailleurs,
        }
    }

    /// Où est l'onglet chez un hôte ; `None` sur ce PC.
    pub fn ailleurs(&self) -> Option<&Ailleurs> {
        match &self.emplacement {
            Emplacement::Ailleurs(montre) => Some(&montre.lieu),
            Emplacement::Dossier(_)
            | Emplacement::Page(_)
            | Emplacement::Corbeille(_)
            | Emplacement::Recents(_) => None,
        }
    }

    /// Le serveur dont l'onglet montre les conteneurs.
    pub fn docker(&self) -> Option<&Alias> {
        self.ailleurs()?.docker()
    }

    /// Le dossier distant où est l'onglet ; `None` aussi chez un hôte qui n'a pas encore dit le sien : ce qui agit selon
    /// le genre de lieu demande [`Self::ailleurs`].
    pub fn lieu_distant(&self) -> Option<&LieuDistant> {
        self.ailleurs()?.dossier()
    }

    /// Le dossier de ce PC que montre la liste ; `None` en « Partout », sur une page et dans un lieu.
    pub fn dossier(&self) -> Option<&Path> {
        self.dossier_de_l_onglet().filter(|_| !self.en_partout())
    }

    /// Le dossier où est l'onglet, quoi que montre sa liste : celui de sa barre d'adresse et de la session.
    /// `None` sur une page, dans la corbeille, dans les Récents et dans un lieu distant.
    pub fn dossier_de_l_onglet(&self) -> Option<&Path> {
        match &self.emplacement {
            Emplacement::Dossier(dossier) => Some(dossier),
            Emplacement::Page(_)
            | Emplacement::Corbeille(_)
            | Emplacement::Recents(_)
            | Emplacement::Ailleurs(_) => None,
        }
    }

    /// Ce que précède le nom d'un élément de la liste pour faire son chemin. Un nom qui est déjà un chemin
    /// entier l'ignore : la base est vide là où ils le sont tous. `None` dans un lieu distant.
    pub fn base_des_noms(&self) -> Option<&Path> {
        match self.ailleurs() {
            Some(_) => None,
            None => Some(self.dossier_de_l_onglet().unwrap_or(Path::new(""))),
        }
    }

    /// Le chemin réel de l'élément `nom` de la liste : son nom garde ses unités UTF-16. `None` dans un lieu distant :
    /// joint à un dossier de ce PC, son nom viserait un autre fichier.
    pub fn chemin_de(&self, nom: &OsStr) -> Option<PathBuf> {
        Some(self.base_des_noms()?.join(nom))
    }

    /// L'endroit seul, sans sa recherche ni son choix : celui d'un onglet qui s'ouvre au même.
    pub fn lieu(&self) -> Lieu {
        match &self.emplacement {
            Emplacement::Dossier(dossier) => Lieu::sur(dossier.clone()),
            Emplacement::Page(page) => Lieu::page(page.id.clone()),
            Emplacement::Corbeille(_) => Lieu::page(IdPage::corbeille()),
            Emplacement::Recents(_) => Lieu::page(IdPage::recents()),
            Emplacement::Ailleurs(montre) => Lieu::ailleurs(montre.lieu.clone()),
        }
    }

    /// Le titre de l'onglet. Celui d'une page est vide tant que les pages ne se sont pas laissé lire ; celui d'une racine
    /// distante est son hôte ; celui des conteneurs dit aussi le serveur.
    pub fn titre(&self) -> String {
        match &self.emplacement {
            Emplacement::Dossier(dossier) => {
                exterieur::avec(|e| nom_du_dossier(&e.chemin_montre(dossier)))
            }
            Emplacement::Page(page) => {
                let nom = pages::avec(|p| p.page(&page.id).map(|page| page.nom.clone()));
                nom.ok().flatten().unwrap_or_default()
            }
            Emplacement::Corbeille(_) => corbeille::NOM.to_owned(),
            Emplacement::Recents(_) => recents::NOM.to_owned(),
            Emplacement::Ailleurs(montre) => match &montre.lieu {
                Ailleurs::Dossier(lieu) => (lieu.chemin.nom())
                    .map_or_else(|| nom_de_l_hote(&lieu.hote).to_owned(), |nom| nom.affiche()),
                Ailleurs::Depart(hote) => nom_de_l_hote(hote).to_owned(),
                Ailleurs::Docker(alias) => format!("{DOCKER} · {}", alias.texte()),
                Ailleurs::QuelTelephone => TELEPHONE.to_owned(),
            },
        }
    }

    /// « Rechercher dans … », cet endroit.
    pub fn invite(&self) -> String {
        match self.genre() {
            GenreDEndroit::Dossier | GenreDEndroit::Page | GenreDEndroit::Ailleurs => {
                format!("Rechercher dans {}", self.titre())
            }
            GenreDEndroit::Corbeille => "Rechercher dans la corbeille".to_owned(),
            GenreDEndroit::Recents => "Rechercher dans les Récents".to_owned(),
        }
    }

    /// Le dossier de l'onglet, qui n'est pas une page.
    #[cfg(test)]
    #[track_caller]
    pub fn emplacement(&self) -> PathBuf {
        self.dossier_de_l_onglet().expect("un dossier").to_owned()
    }
}
