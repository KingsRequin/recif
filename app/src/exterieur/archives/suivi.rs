//! Ce que partagent les opérations que Récif mène lui-même, une archive comme une copie venue d'un hôte distant : l'avancée,
//! la place, l'arrêt, le dossier provisoire et la mise en place.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use recif_sys::operations::{
    Annulation, Attente, Avancee, Bilan, BilanDArchive, Empreinte, Eveil, Manque, Provisoire,
    Provisoires, Somme,
};

use crate::incidents::signaler;

/// Entre deux avancées dites, puis entre deux relevés de la place : d'autres programmes écrivent aussi sur ce disque.
pub const DELAIS: [Duration; 2] = [Duration::from_millis(100), Duration::from_millis(500)];
/// Les graduations de l'avancée.
const PARTS: u32 = 10_000;

pub const PLUS_DE_DOSSIER: &str = "Ce dossier n'est plus là.";
const ECRITURE_REFUSEE: &str = "Windows a refusé d'écrire dans ce dossier.";
pub const PAS_DE_PLACE: &str = "Il n'y a pas assez de place sur le disque.";
pub const ECHEC_INTERNE: &str = "Récif a rencontré une erreur.";

/// Pourquoi rien n'est arrivé.
#[derive(Debug, PartialEq)]
pub enum Arret {
    Demande,
    Manque(Manque),
    Echec(String),
}

impl Arret {
    pub fn en_ecrivant(e: &io::Error) -> Self {
        Self::Echec(
            match e.kind() {
                io::ErrorKind::NotFound => PLUS_DE_DOSSIER,
                io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => PAS_DE_PLACE,
                _ => ECRITURE_REFUSEE,
            }
            .to_owned(),
        )
    }

    /// Vrai si `e` dit que ce dossier, ou ce disque, ne veut rien de neuf.
    pub fn est_un_refus(e: &io::Error) -> bool {
        matches!(
            e.kind(),
            io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem
        )
    }

    /// Le disque est plein : rien d'autre n'y tiendra.
    pub fn est_plein(e: &io::Error) -> bool {
        matches!(
            e.kind(),
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded
        )
    }

    fn bilan(self) -> Bilan {
        match self {
            Self::Demande => Bilan {
                annulee: true,
                ..Bilan::default()
            },
            Self::Manque(manque) => Bilan {
                archive: Some(BilanDArchive {
                    manque: Some(manque),
                    ..BilanDArchive::default()
                }),
                ..Bilan::default()
            },
            Self::Echec(phrase) => Bilan {
                erreurs: vec![phrase],
                ..Bilan::default()
            },
        }
    }
}

/// Mène `travail`, le PC éveillé ; une panique a son bilan aussi.
pub fn mener(travail: impl FnOnce() -> Result<Bilan, Arret>) -> Bilan {
    let _eveil = Eveil::tenir();
    let mene = catch_unwind(AssertUnwindSafe(travail)).unwrap_or_else(|_| {
        signaler("Une opération que Récif mène lui-même s'est arrêtée sur une erreur");
        Err(Arret::Echec(ECHEC_INTERNE.to_owned()))
    });
    mene.unwrap_or_else(Arret::bilan)
}

/// Ce par quoi une opération agit, s'arrête et se dit.
#[derive(Clone, Copy)]
pub struct Moyens<'a> {
    pub annulation: &'a Annulation,
    pub provisoires: &'a Arc<Provisoires>,
    /// La place libre d'un dossier.
    pub place: &'a dyn Fn(&Path) -> Option<u64>,
    pub rappel: &'a dyn Fn(Avancee),
    /// Voir [`DELAIS`].
    pub delais: [Duration; 2],
}

impl Moyens<'_> {
    pub fn provisoire(&self, dossier: &Path) -> Result<Provisoire, Arret> {
        self.verifier_l_arret()?;
        (self.provisoires.creer(dossier)).map_err(|e| Arret::en_ecrivant(&e))
    }

    pub fn verifier_l_arret(&self) -> Result<(), Arret> {
        if self.annulation.est_levee() {
            return Err(Arret::Demande);
        }
        Ok(())
    }

    /// `element`, entier dans le provisoire, prend sa place sous `nom`, ou un nom voisin s'il est pris. Rend sa place, et
    /// l'empreinte qui dira à Ctrl+Z s'il a changé depuis.
    pub fn poser(
        &self,
        provisoire: &Provisoire,
        element: &Path,
        nom: &OsStr,
        attente: &Attente,
    ) -> io::Result<(PathBuf, Option<Empreinte>)> {
        // Avant la mise en place : après, un autre programme peut déjà y toucher.
        let somme = Somme::de(element, &|| self.annulation.est_levee());
        let est_dossier = fs::symlink_metadata(element).is_ok_and(|vu| vu.is_dir());
        let place =
            provisoire.mettre_en_place(element, nom, est_dossier, self.annulation, attente)?;
        let empreinte = somme.and_then(|somme| Empreinte::posee(&place, somme));
        Ok((place, empreinte))
    }
}

/// Dit l'avancée, sans noyer l'interface, et arrête tout quand le disque se remplit.
pub struct Suivi<'a> {
    moyens: Moyens<'a>,
    dossier: &'a Path,
    /// Sous cette place libre, l'opération s'arrête.
    seuil: u64,
    dite: Option<Instant>,
    relevee: Option<Instant>,
    plein: bool,
}

impl<'a> Suivi<'a> {
    pub fn nouveau(moyens: Moyens<'a>, dossier: &'a Path, seuil: u64) -> Self {
        Self {
            moyens,
            dossier,
            seuil,
            dite: None,
            relevee: None,
            plein: false,
        }
    }

    /// Pourquoi l'annulation est levée : par l'utilisateur, ou par le disque plein.
    pub fn arret(&self) -> Arret {
        match self.plein {
            true => Arret::Echec(PAS_DE_PLACE.to_owned()),
            false => Arret::Demande,
        }
    }

    /// `fait` sur `total`, s'il se connaît : sans lui, la part reste à zéro.
    pub fn passer(&mut self, fait: u64, total: Option<u64>) {
        let maintenant = Instant::now();
        let [entre_avancees, entre_releves] = self.moyens.delais;
        let echu = |avant: Option<Instant>, delai| {
            avant.is_none_or(|avant| maintenant.duration_since(avant) >= delai)
        };
        if echu(self.dite, entre_avancees) {
            self.dite = Some(maintenant);
            (self.moyens.rappel)(progression(fait, total));
        }
        if echu(self.relevee, entre_releves) {
            self.relevee = Some(maintenant);
            let libre = (self.moyens.place)(self.dossier);
            if libre.is_some_and(|libre| libre < self.seuil) {
                self.plein = true;
                self.moyens.annulation.annuler();
            }
        }
    }
}

fn progression(fait: u64, total: Option<u64>) -> Avancee {
    let total = u128::from(total.unwrap_or(0));
    let fait = (u128::from(fait) * u128::from(PARTS)).checked_div(total);
    Avancee::Progression {
        fait: fait.map_or(0, |fait| fait.min(u128::from(PARTS)) as u32),
        total: PARTS,
    }
}
