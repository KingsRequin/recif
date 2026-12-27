//! Une opération du chantier : ce qu'elle est, où elle en est, et pourquoi elle peut finir sans rien
//! avoir tenté.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use recif_core::annulation::{AAnnuler, Inverse};
use recif_core::distant::DemandeDistante;
use recif_sys::operations::{Annulation, Demande, Garants};
use recif_sys::surveillance::Temoin;

use super::archives::Geste;
use super::avis::libelle_en_cours;
use super::copie::Copie;
use super::passage::{Memoire, Passage};
use super::preparation::Preparation;
use super::{FinDeDepot, Origine};
use crate::actions::Montre;
use crate::exterieur::Accords;

/// La sorte d'opération, pour le picto de sa ligne (dessin D).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GenreOperation {
    Copie,
    Deplacement,
    Suppression,
}

impl GenreOperation {
    /// Copier, créer, compresser et extraire donnent `Copie` ; déplacer, renommer et les inverses qui déplacent ou
    /// restaurent donnent `Deplacement` ; ce qui met à la corbeille ou supprime, `Suppression`.
    pub fn de(demande: &Demande) -> Self {
        match demande {
            Demande::Copier { .. }
            | Demande::Creer { .. }
            | Demande::Compresser { .. }
            | Demande::Extraire { .. }
            | Demande::Distante(
                DemandeDistante::Rapporter { .. }
                | DemandeDistante::Envoyer { .. }
                | DemandeDistante::Creer { .. },
            ) => Self::Copie,
            Demande::Deplacer { .. }
            | Demande::Renommer { .. }
            | Demande::RenommerEnLot { .. }
            | Demande::Distante(
                DemandeDistante::Renommer { .. } | DemandeDistante::Deplacer { .. },
            )
            | Demande::Inverse(
                Inverse::Deplacer(_)
                | Inverse::RenommerEnLot { .. }
                | Inverse::Restaurer(_)
                | Inverse::RenommageDistant { .. },
            ) => Self::Deplacement,
            Demande::Corbeille { .. }
            | Demande::Supprimer { .. }
            | Demande::Distante(DemandeDistante::Supprimer { .. })
            | Demande::Inverse(Inverse::Corbeille(_)) => Self::Suppression,
        }
    }
}

/// Ce qu'est une opération pour le chantier : ce qu'il en dira, et ce qu'il fera à sa fin.
#[derive(Debug)]
pub(super) enum Nature {
    /// Vers un dossier, par un collage ou un dépôt. `colles` : pour un collage, la liste lue sur
    /// le presse-papiers, telle quelle, à rendre à `collage_fait` (R107). `fin` : pour le dépôt
    /// d'une source asynchrone, ce qu'elle apprend à la fin. `apres_le_glisse` : voir
    /// `Depot::apres_le_glisse`. `d_ailleurs` : voir `Depot::d_ailleurs`.
    Transfert {
        deplacement: bool,
        colles: Option<Vec<PathBuf>>,
        fin: Option<FinDeDepot>,
        apres_le_glisse: bool,
        d_ailleurs: bool,
    },
    Corbeille,
    /// Un effacement définitif de `nombre` éléments : il ne s'inscrit pas au journal.
    Suppression {
        nombre: usize,
    },
    Renommage,
    Creation,
    /// Une archive se crée, ou s'extrait, à côté de ce qu'elle lit. `accords` : ce que l'utilisateur a répondu pour elle ;
    /// `geste` : ce qu'elle a en commun avec les autres du même geste.
    Archive {
        extraction: bool,
        accords: Accords,
        geste: Geste,
    },
    /// Des éléments sortent de la corbeille, d'où ils venaient (« Restaurer »).
    Restauration,
    /// L'inverse de `a_annuler` (Ctrl+Z) : il ne s'inscrit pas au journal ; ce qu'il n'a pas défait y
    /// revient, à son `rang`, sauf après deux échecs sans progrès (`AAnnuler::apres`).
    Inverse {
        rang: u64,
        a_annuler: AAnnuler,
    },
}

impl Nature {
    /// Vrai si ce qu'elle a fait s'inscrit au journal : ni un inverse, ni un effacement définitif (R94).
    pub fn s_inscrit(&self) -> bool {
        !matches!(self, Self::Inverse { .. } | Self::Suppression { .. })
    }
}

/// Une opération en cours.
#[derive(Debug)]
pub(super) struct Operation {
    pub id: u64,
    pub fenetre: u64,
    /// Ce que montrait la liste d'où elle part, voir [`Origine`].
    pub depuis_quoi: Montre,
    pub nature: Nature,
    pub genre: GenreOperation,
    pub libelle: String,
    pub part: f32,
    pub depuis: Instant,
    /// Le geste qui l'a demandée : son lancement, ou le Ctrl+V d'un collage, avant la lecture
    /// du presse-papiers (voir `Suite::Choisir`).
    pub demandee: Instant,
    pub annulation: Annulation,
    /// Partagée : elle peut porter sur des milliers d'éléments, et sa fin se prépare sur un autre fil.
    pub demande: Arc<Demande>,
    /// Partie ; sinon, elle attend les aperçus (R477), la fin de celles d'`apres` (R480, R668) ou ses
    /// témoins.
    pub partie: bool,
    pub apres: Vec<u64>,
    pub temoins: Temoins,
    /// Elle a attendu son tour derrière une autre : ses sources ont pu disparaître entre-temps.
    pub a_patiente: bool,
    /// Elle a attendu les aperçus : sa fin les fait reprendre.
    pub a_attendu: bool,
    /// Combien d'éléments ont quitté sa demande parce qu'ils n'existaient plus.
    pub disparus: usize,
    /// Ceux que l'autre appli, dont ils venaient, a repris avant leur copie.
    pub repris: Vec<String>,
    pub memoire: Memoire,
    /// Pourquoi elle finit sans avoir rien tenté : sa fin le dit, au lieu d'un bilan.
    pub sans_effet: Option<SansEffet>,
    /// La boîte des doublons l'a demandée, sous cette marque : à la corbeille ou rien, et elle en suit la fin.
    pub des_doublons: Option<u64>,
    /// Elle rapporte un fichier d'ailleurs à ouvrir, ou le renvoie.
    pub copie: Option<Copie>,
    /// Celui qui reste à la place de chacun de ces doublons.
    pub garants: Garants,
    /// Ses questions ne sont pas encore toutes répondues.
    pub preparation: Option<Preparation>,
}

impl Operation {
    /// `demande`, faite à `demandee` depuis `origine`, que rien ne retient encore.
    pub fn nouvelle(
        id: u64,
        origine: Origine,
        demande: Demande,
        nature: Nature,
        demandee: Instant,
    ) -> Self {
        let memoire = Memoire::de(&demande);
        Self {
            id,
            fenetre: origine.fenetre,
            depuis_quoi: origine.montre,
            genre: GenreOperation::de(&demande),
            libelle: libelle_en_cours(&nature, &demande),
            nature,
            part: 0.0,
            depuis: Instant::now(),
            demandee,
            annulation: Annulation::new(),
            demande: Arc::new(demande),
            partie: false,
            apres: Vec::new(),
            temoins: Temoins::Inutiles,
            a_patiente: false,
            a_attendu: false,
            disparus: 0,
            repris: Vec::new(),
            memoire,
            sans_effet: None,
            des_doublons: None,
            copie: None,
            garants: Garants::default(),
            preparation: None,
        }
    }

    /// Vrai si elle attend la fin de l'opération `id`.
    pub fn attend(&self, id: u64) -> bool {
        self.apres.contains(&id)
    }

    /// Vrai si quelque chose la retient, hors des aperçus.
    pub fn est_retenue(&self) -> bool {
        !self.apres.is_empty() || matches!(self.temoins, Temoins::Attendus(_))
    }

    /// Ce que l'utilisateur en lit : une opération retenue le dit, d'abord (la fin s'abrège).
    pub fn libelle_montre(&self) -> String {
        let mut libelle = self.libelle.clone();
        if !self.est_retenue() {
            return libelle;
        }
        if let Some(initiale) = libelle.get_mut(..1) {
            initiale.make_ascii_lowercase();
        }
        format!("En attente : {libelle}")
    }

    /// Vrai si un autre programme a posé ses sources (`Options::avec_extensions`).
    pub fn d_ailleurs(&self) -> bool {
        matches!(
            self.nature,
            Nature::Transfert {
                d_ailleurs: true,
                ..
            }
        )
    }

    /// Plus rien ne la retient, sinon les aperçus : elle va finir sans rien faire.
    pub fn liberer(&mut self) {
        self.apres.clear();
        self.temoins = Temoins::Inutiles;
    }

    /// Ce qu'elle supprimerait, si c'est une suppression.
    pub fn cibles(&self) -> Option<&[PathBuf]> {
        match &*self.demande {
            Demande::Corbeille { cibles } | Demande::Supprimer { cibles } => Some(cibles),
            _ => None,
        }
    }
}

/// Ce que sont les cibles d'une suppression qui a dû attendre, ou dont la boîte s'est ouverte, relevé au
/// moment du geste (R685, R955).
#[derive(Debug)]
pub(super) enum Temoins {
    /// Ce n'est pas une suppression, ou elle part aussitôt.
    Inutiles,
    /// Un ouvrier les relève, sous ce numéro.
    Attendus(u64),
    /// Celui de chaque cible, dans l'ordre.
    Releves(Vec<Temoin>),
}

/// Ce qui garde une place parmi les opérations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Lue {
    PressePapiers,
    Resultats,
    /// Rien ne se lit : la corbeille se vide.
    Vidage,
}

/// Une opération dont la lecture préalable n'est pas finie : le presse-papiers d'un collage, ou les
/// résultats qu'elle vise. Un vidage de la corbeille tient sa place de la même façon.
#[derive(Debug)]
pub(super) struct LectureEnCours {
    pub id: u64,
    pub quoi: Lue,
    pub annulation: Annulation,
    /// Ce qui, demandé avant elle, a fini depuis, dans l'ordre : ses fichiers et son dossier le suivront.
    pub passages: Vec<Rc<Passage>>,
}

impl LectureEnCours {
    pub fn nouvelle(id: u64, quoi: Lue) -> Self {
        Self {
            id,
            quoi,
            annulation: Annulation::new(),
            passages: Vec::new(),
        }
    }
}

/// Pourquoi une opération finit sans avoir rien tenté.
#[derive(Debug)]
pub(super) enum SansEffet {
    /// Windows n'a pas pu la commencer.
    PasCommencee(String),
    /// Ce qu'elle attendait l'a rendue dangereuse ; l'avis à dire.
    Abandonnee(&'static str),
    /// Celle qu'elle attendait l'a déjà faite.
    DejaFait,
}
