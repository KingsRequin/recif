//! Le glissé en cours : ce qu'il porte, et ce que son dernier survol a montré.

use std::path::PathBuf;
use std::rc::Rc;

use recif_core::depot::{Defilement, EffetsDepot};
use recif_core::disposition::Cote;
use recif_core::distant::LieuDistant;
use recif_sys::depot::IDataObject;
use recif_sys::donnees::{Fichiers, est_de_recif, lire_fichiers};
use recif_ui::CibleUi;

use super::shell::ShellVise;
use crate::liaison::ailleurs::rapporter::Distants;
use crate::liaison::depot::decision::Pointeur;
use crate::liaison::depot::ordre::{self, Rangement};
use crate::liaison::depot::page::VersUnePage;
use crate::liaison::depot::zones::Visee;

/// Ce qu'un glissé porte, lu une fois à son entrée.
#[derive(Debug, PartialEq)]
pub(super) enum Charge {
    /// Des fichiers (`CF_HDROP`) : le chantier les copie ou les déplace.
    Fichiers(Fichiers),
    /// Des éléments d'un lieu distant, partis de Récif : ils ne se posent que dans un dossier de ce PC, et se copient.
    Distants(Rc<Distants>),
    /// D'autres données (une image d'un navigateur, une pièce jointe) : la cible du shell du
    /// dossier visé s'en charge.
    Autre,
    /// Une liste de fichiers vide, ou une source qui ne répond pas : refusé.
    Illisible,
}

impl Charge {
    pub(super) fn lire(donnees: &IDataObject) -> Self {
        match lire_fichiers(donnees) {
            Ok(Some(fichiers)) if !fichiers.chemins.is_empty() => Charge::Fichiers(fichiers),
            Ok(Some(_)) | Err(_) => Charge::Illisible,
            Ok(None) if est_de_recif(donnees) => {
                ordre::distants().map_or(Charge::Illisible, Charge::Distants)
            }
            Ok(None) => Charge::Autre,
        }
    }

    /// Les fichiers glissés (aucun : d'autres données).
    pub(super) fn sources(&self) -> &[PathBuf] {
        match self {
            Charge::Fichiers(fichiers) => &fichiers.chemins,
            Charge::Distants(_) | Charge::Autre | Charge::Illisible => &[],
        }
    }
}

/// Ce que des éléments distants feraient là : une copie, ou rien. Les touches n'y changent rien : rien ne quitte l'hôte.
pub(super) fn effet_des_distants(visee: &Visee, permis: EffetsDepot) -> EffetsDepot {
    match visee.decision.dossier {
        Some(_) if permis.contient(EffetsDepot::COPIE) => EffetsDepot::COPIE,
        _ => EffetsDepot::AUCUN,
    }
}

/// Le glissé en cours, de son entrée à sa sortie ou son dépôt. Il ne garde pas les données :
/// les lâcher est un appel vers la source.
#[derive(Default)]
pub(super) struct Glisse {
    pub(super) charge: Option<Rc<Charge>>,
    /// Le dernier point, que le tic du défilement revise.
    pub(super) pointeur: Option<Pointeur>,
    /// Le dossier où irait un dépôt permis, au dernier point.
    pub(super) dossier: Option<PathBuf>,
    /// De même chez un hôte distant ; il n'y a alors pas de dossier.
    pub(super) envoi: Option<LieuDistant>,
    pub(super) shell: Option<ShellVise>,
    /// La liste qui défile et son sens, tant que le pointeur est dans une de ses bandes.
    pub(super) defilement: Option<(Cote, Defilement)>,
    /// L'aspect posé, et la description posée sous l'image du glissé.
    pub(super) aspect: CibleUi,
    pub(super) description: Option<Description>,
    /// L'ordre que le dépôt donnerait à la page visée, au dernier point ; il n'y a alors pas de dossier.
    pub(super) rangement: Option<Rangement>,
    /// La page où il s'ajouterait, au dernier point ; pas de dossier non plus.
    pub(super) ajout: Option<VersUnePage>,
}

/// Ce que l'image du glissé dit d'un dépôt.
#[derive(Debug, PartialEq)]
pub(super) enum Description {
    Deposer(EffetsDepot, String),
    Ranger,
    /// À la page de ce nom ; `None` tant que les pages ne se laissent pas lire.
    Ajouter(Option<String>),
    /// Une page ne garde que ce qui est sur le disque : le fichier d'une archive n'y est pas.
    PasSurLeDisque,
    /// Un lieu qui n'est pas un dossier, et ce qu'il en dit.
    PasDansUnLieu(&'static str),
}

/// Ce que l'utilisateur a vu avant de lâcher. Les pages changent de rang sans que le pointeur bouge : celle
/// qu'il a vue reçoit le dépôt, et aucune autre.
pub(super) enum Annonce {
    /// Rien n'a été montré à ce point.
    Aucune,
    Page(VersUnePage),
    Autre,
}
