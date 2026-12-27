//! Les fiches d'une page (conception, 9) : ce qu'une page dit d'un élément, et que son [`Entree`] ne dit
//! pas. Une entrée de page porte le chemin entier de l'élément ; sa fiche, le nom qui se montre.
//!
//! [`Entree`]: recif_core::entree::Entree

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::rc::Rc;

use recif_core::apercu::{Genre, Sujet, genre_de};
use recif_core::citation::citer;
use recif_core::pages::{ImageDeJeu, JeuMontre};
use recif_core::projet::Projet;

use super::{Contenu, Ecart, noter};
use crate::apercu::jeu::ImagesDuJeu;
use crate::ouvriers::volume_de;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fiche {
    /// Celui que l'utilisateur lui a donné, sinon le dernier de son chemin.
    pub nom: String,
    pub etat: EtatDeFiche,
    /// Elle est celle d'un projet (R1254) : ce que sa racine en dit, rien tant qu'elle ne s'est pas lue.
    pub projet: Option<Projet>,
    /// Sur la page Jeux : le jeu qu'elle montre.
    pub jeu: Option<Rc<JeuMontre>>,
}

/// Ce que le disque dit d'un élément. Tant qu'il ne l'a pas dit présent, son entrée n'a que ce que la page en
/// retient.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum EtatDeFiche {
    /// Son disque n'a pas encore répondu.
    #[default]
    Demande,
    /// Son disque ne répond pas.
    EnAttente,
    /// Windows refuse de dire s'il est là.
    Refusee,
    Presente,
    /// Il n'est plus là ; sa fiche reste (R1214).
    Introuvable,
    /// Un élément des Récents dont rien n'a été demandé, ou dont le disque n'a rien dit : il se montre, sans que
    /// rien le lise, et s'ouvre si on le demande.
    TelQuel,
}

impl EtatDeFiche {
    /// Ce que sa fiche en écrit ; vide pour un élément présent, ou qui le sera dans un instant.
    pub fn dit(self) -> &'static str {
        match self {
            Self::Demande | Self::Presente => "",
            Self::EnAttente => "En attente",
            Self::Refusee => "Accès refusé",
            Self::Introuvable => "Introuvable",
            Self::TelQuel => "Non vérifié",
        }
    }

    /// Le demander encore tiendrait peut-être un ouvrier.
    pub fn attend_son_disque(self) -> bool {
        matches!(self, Self::Demande | Self::EnAttente | Self::TelQuel)
    }
}

/// Pourquoi rien ne va vers `nom`, déjà cité : son disque n'a rien dit de lui.
pub fn disque_muet(nom: &str) -> String {
    format!("Le disque de {nom} n'a pas encore répondu : réessayez dans un instant.")
}

/// Pourquoi rien ne va vers `nom`, déjà cité : Windows ne veut rien en dire.
pub fn acces_refuse(nom: &str) -> String {
    format!("Windows refuse l'accès à {nom}.")
}

/// Les fiches d'une page ou des Récents, chacune sous le nom de son entrée.
pub type Fiches = HashMap<OsString, Fiche>;

impl Contenu {
    /// La liste montre ces fiches ; `None` : celles d'aucune page.
    pub fn poser_les_fiches(&mut self, fiches: Option<Rc<Fiches>>) {
        self.disques_attendus = (fiches.iter().flat_map(|fiches| fiches.iter()))
            .filter(|(_, fiche)| fiche.etat.attend_son_disque())
            .map(|(nom, _)| volume_de(Path::new(nom)))
            .collect();
        self.fiches = fiches;
        self.version_des_fiches += 1;
    }

    /// Lire ce fichier d'une page ne tiendrait pas un ouvrier : personne n'attend ce disque.
    pub fn son_disque_repond(&self, fichier: &Path) -> bool {
        let attendus = [&self.disques_attendus, &self.disques_d_images_attendus];
        if attendus.iter().all(|disques| disques.is_empty()) {
            return true;
        }
        let volume = volume_de(fichier);
        !attendus.iter().any(|disques| disques.contains(&volume))
    }

    /// Ces disques, sans aucune fiche, portent des images et n'ont pas répondu. Vrai si ce ne sont plus les mêmes.
    pub fn attendre_pour_les_images(&mut self, disques: HashSet<OsString>) -> bool {
        let change = self.disques_d_images_attendus != disques;
        self.disques_d_images_attendus = disques;
        self.version_des_fiches += u64::from(change);
        change
    }

    /// Ces disques viennent de répondre à F5.
    pub fn revoir_les_images_de(&mut self, disques: HashSet<OsString>) {
        self.disques_a_revoir.extend(disques);
        self.relecture_des_images += 1;
        self.version_des_fiches += 1;
    }

    /// Les disques dont les images de jeux sont à relire, une fois.
    pub fn prendre_les_disques_a_revoir(&mut self) -> HashSet<OsString> {
        std::mem::take(&mut self.disques_a_revoir)
    }

    /// Des fiches de la page ont changé, pas leurs éléments : seules leurs lignes se refont.
    pub fn changer_les_fiches(&mut self, fiches: Rc<Fiches>) {
        let avant = self.fiches.take();
        let fiche = |fiches: &Option<Rc<Fiches>>, nom| fiches.as_ref()?.get(nom).cloned();
        let apres = Some(fiches.clone());
        self.poser_les_fiches(Some(fiches));
        for (rang, entree) in self.entrees.iter().enumerate() {
            if fiche(&avant, &entree.nom) != fiche(&apres, &entree.nom) {
                noter(&mut self.ecarts, Ecart::Change(rang));
            }
        }
    }

    /// La liste montre les fiches d'une page.
    #[cfg(test)]
    pub fn d_une_page(&self) -> bool {
        self.fiches.is_some()
    }

    /// La fiche de l'élément `nom` ; `None` hors d'une page.
    pub fn fiche(&self, nom: &OsStr) -> Option<&Fiche> {
        self.fiches.as_ref()?.get(nom)
    }

    /// L'élément est là, pour autant qu'on le sache : seul celui d'une page ou des Récents peut ne pas l'être.
    /// Rien ne se lit sans cela.
    pub fn est_present(&self, nom: &OsStr) -> bool {
        self.etat_d_un_absent(nom).is_none()
    }

    /// Rien ne dit que l'élément n'est plus là : son disque dort peut-être, et ne se demande pas.
    pub fn est_peut_etre_la(&self, nom: &OsStr) -> bool {
        self.fiche(nom).is_none_or(|fiche| {
            !matches!(fiche.etat, EtatDeFiche::Introuvable | EtatDeFiche::Refusee)
        })
    }

    /// Ce que dit la fiche d'un élément qui n'est pas là ; `None` s'il l'est.
    fn etat_d_un_absent(&self, nom: &OsStr) -> Option<&'static str> {
        let etat = self.fiche(nom)?.etat;
        (etat != EtatDeFiche::Presente).then(|| etat.dit())
    }

    /// Pourquoi un geste qui irait vers l'élément `nom` ne part pas ; `None` s'il est là.
    pub fn pourquoi_absent(&self, nom: &OsStr) -> Option<String> {
        let fiche = self.fiche(nom)?;
        let nom = citer(&fiche.nom);
        Some(match fiche.etat {
            EtatDeFiche::Presente | EtatDeFiche::TelQuel => return None,
            EtatDeFiche::Introuvable => {
                format!("{nom} est introuvable : sa fiche reste sur la page.")
            }
            EtatDeFiche::Demande | EtatDeFiche::EnAttente => disque_muet(&nom),
            EtatDeFiche::Refusee => acces_refuse(&nom),
        })
    }

    /// `sujet`, tiré de cette liste, où rien ne lit les éléments d'une page qui ne sont pas là : les fils de
    /// l'aperçu servent tous les disques, et un partage éteint les tiendrait.
    pub fn sujet_a_montrer(&self, sujet: Sujet) -> Sujet {
        sujet.sans_lire_les_absents(|chemin| self.etat_d_un_absent(chemin.as_os_str()))
    }

    /// Les images du jeu qu'est `sujet`, tiré de cette liste, celles de sa carte ; `None` s'il n'en est pas un. Un
    /// fichier rangé parmi eux qui n'est pas un programme garde son aperçu.
    pub fn images_du_jeu(&self, sujet: &Sujet) -> Option<ImagesDuJeu> {
        let element = match sujet {
            Sujet::Fichier { element, .. }
            | Sujet::Dossier(element)
            | Sujet::Absent { element, .. } => element,
            Sujet::Rien | Sujet::Plusieurs(_) => return None,
        };
        if !element.est_dossier && genre_de(&element.nom) != Genre::Programme {
            return None;
        }
        let jeu = self.fiche(element.chemin.as_os_str())?.jeu.as_ref()?;
        let lisibles = |image: &ImageDeJeu| self.son_disque_repond(image.fichier());
        Some(ImagesDuJeu {
            possibles: jeu.images().into_iter().filter(lisibles).collect(),
            relecture: self.relecture_des_images,
        })
    }
}
