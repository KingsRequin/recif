//! Les essais du chantier. Ceux qui touchent au disque passent par l'extérieur fictif aux
//! opérations réelles, chacun dans son dossier temporaire : le vrai moteur de Windows, sans
//! fenêtre et sous le garde-fou des essais. Ce qu'ils mettent à la corbeille (inverses compris)
//! est rangé par le fictif, et son ramasseur l'en retire à sa destruction, même après une
//! assertion ratée. Les autres gardent le fictif par défaut : rien ne touche au disque. Aucun ne
//! touche au vrai presse-papiers.
//!
//! Ils sont rangés par thème, un module chacun ; ce fichier porte ce qu'ils partagent.

mod ailleurs;
mod annulations_ratees;
mod archives;
mod arretees;
mod au_hasard;
mod boite;
mod corbeille;
mod depots;
mod docker;
mod en_face;
mod enchainees;
mod lot;
mod menus;
mod ordre;
mod outils;
mod pages;
mod pertes;
mod reprises;
mod resultats;
mod simulees;
mod suivies;
mod sur_disque;

use std::cell::RefCell;
use std::collections::{BTreeSet, HashSet};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

use recif_core::annulation::{ALaCorbeille, Faite, Inverse};
use recif_core::chemin::CleDeChemin;
use recif_core::chrome::RectLogique;
use recif_core::citation::citer;
use recif_core::depot::{CarteDesCibles, CarteDuPanneau, Cible, EffetsDepot, Touches};
use recif_core::disposition::Cote;
use recif_core::grille::{Forme, Grille};
use recif_sys::donnees::{ErreurPressePapiers, Fichiers};
use recif_sys::liste::vraie_casse;
use recif_sys::operations::{Bilan, Demande, Garants, Genre, retirer_de_la_corbeille};

use super::chantier::{
    AvisDArrivee, Chantier, Depot, FinDeDepot, GenreOperation, Nouvelle, Suite,
    montrer_la_progression,
};
use super::{
    Action, CibleMenu, Contexte, LigneMenu, TOUTES, action_du_verbe, disponible, ligne,
    ligne_suivante, lignes_de_la_barre, lignes_du_menu, lignes_du_plus, programme_pour,
    verbe_impossible,
};
use crate::exterieur::{self, Exterieur, Fictif, Programme, Ramasseur};
use crate::liaison::depot::decision::{Decision, decider};

/// Garde-fou contre un blocage seulement : une opération d'essai finit en bien moins.
const GARDE_FOU: Duration = Duration::from_secs(30);
/// La fenêtre qui agit.
const FENETRE: u64 = 7;

/// Un chantier dont les nouvelles arrivent sur un canal, avec l'extérieur fictif posé sur le fil
/// du test.
struct Banc {
    chantier: Chantier,
    reception: Receiver<Nouvelle>,
    fictif: Rc<Fictif>,
}

/// Le dépôt de `sources` dans `dossier` par la fenêtre d'essai, d'une source qui n'attend pas.
fn depot(sources: Vec<PathBuf>, dossier: PathBuf, effet: EffetsDepot) -> Depot {
    Depot {
        origine: FENETRE.into(),
        sources,
        dossier,
        effet,
        fin: None,
        apres_le_glisse: false,
        d_ailleurs: false,
    }
}

fn banc(fictif: Rc<Fictif>) -> Banc {
    exterieur::poser(Exterieur::Fictif(fictif.clone()));
    let (envoi, reception) = mpsc::channel();
    let chantier = Chantier::new(Arc::new(move |nouvelle| {
        let _ = envoi.send(nouvelle);
    }));
    Banc {
        chantier,
        reception,
        fictif,
    }
}

/// Le fictif par défaut : rien ne touche au disque.
fn simule() -> Banc {
    banc(Rc::new(Fictif::default()))
}

impl Banc {
    /// Applique les nouvelles reçues jusqu'au repos (plus rien en cours ni à lire), et rend les
    /// suites, dans l'ordre.
    fn au_repos(&mut self) -> Vec<Suite> {
        let mut suites = Vec::new();
        loop {
            let nouvelle = match self.reception.try_recv() {
                Ok(nouvelle) => nouvelle,
                Err(TryRecvError::Empty) if !self.chantier.occupe() => return suites,
                Err(TryRecvError::Empty) => self
                    .reception
                    .recv_timeout(GARDE_FOU)
                    .expect("une opération bloquée plus de 30 s"),
                Err(TryRecvError::Disconnected) => unreachable!("le chantier garde l'envoi"),
            };
            suites.extend(self.chantier.recevoir(nouvelle));
        }
    }

    /// Comme [`Banc::au_repos`], quand plusieurs fenêtres agissent.
    fn au_repos_de_toutes(&mut self) {
        let _ = self.au_repos();
    }

    /// Applique seulement les nouvelles déjà arrivées (une opération retenue reste en cours).
    fn deja_la(&mut self) -> Vec<Suite> {
        let mut suites = Vec::new();
        while let Ok(nouvelle) = self.reception.try_recv() {
            suites.extend(self.chantier.recevoir(nouvelle));
        }
        suites
    }
}

/// Un banc aux opérations réelles, dans un dossier temporaire. Les champs partent dans l'ordre :
/// le banc, puis le ramasseur (toutes les opérations sont finies), puis le dossier.
struct SurDisque {
    banc: Banc,
    _ramasseur: Ramasseur,
    _dossier: tempfile::TempDir,
    /// Le dossier sous son nom long, tel que Windows écrit les chemins qu'il rend.
    racine: PathBuf,
}

fn sur_disque() -> SurDisque {
    let dossier = tempfile::Builder::new()
        .prefix("recif-chantier-")
        .tempdir()
        .unwrap();
    let racine = vraie_casse(dossier.path()).unwrap();
    let fictif = Rc::new(Fictif::dans(racine.clone()));
    let ramasseur = fictif.ramasseur();
    SurDisque {
        banc: banc(fictif),
        _ramasseur: ramasseur,
        _dossier: dossier,
        racine,
    }
}

impl SurDisque {
    fn chemin(&self, relatif: &str) -> PathBuf {
        self.racine.join(relatif)
    }

    fn fichier(&self, relatif: &str, contenu: &str) -> PathBuf {
        let chemin = self.chemin(relatif);
        fs::create_dir_all(chemin.parent().unwrap()).unwrap();
        fs::write(&chemin, contenu).unwrap();
        chemin
    }

    fn dossier(&self, relatif: &str) -> PathBuf {
        let chemin = self.chemin(relatif);
        fs::create_dir_all(&chemin).unwrap();
        chemin
    }

    fn chantier(&mut self) -> &mut Chantier {
        &mut self.banc.chantier
    }

    /// Les origines des éléments que les opérations ont mis à la corbeille.
    fn dans_la_corbeille(&self) -> BTreeSet<PathBuf> {
        self.banc
            .fictif
            .corbeille
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|e| e.origine.clone())
            .collect()
    }
}

fn noms(dossier: &Path) -> BTreeSet<OsString> {
    fs::read_dir(dossier)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect()
}

fn ensemble<const N: usize>(noms: [&str; N]) -> BTreeSet<OsString> {
    noms.into_iter().map(OsString::from).collect()
}

fn avis(suites: &[Suite]) -> Vec<String> {
    suites
        .iter()
        .filter_map(|s| match s {
            Suite::Avis { fenetre, texte } => {
                assert_eq!(*fenetre, FENETRE, "l'avis va à la fenêtre qui agit");
                Some(texte.clone())
            }
            Suite::Arrivee { fenetre, avis, .. } => {
                assert_eq!(*fenetre, FENETRE, "l'avis va à la fenêtre qui agit");
                Some(arrive(avis))
            }
            _ => None,
        })
        .collect()
}

/// L'avis d'un envoi, lu là où il est arrivé.
fn arrive(avis: &AvisDArrivee) -> String {
    avis.clone().lu_dans(Some(avis.dossier()))
}

/// Les éléments à choisir, triés, et s'ils passent en renommage.
fn choix(suites: &[Suite]) -> Vec<(BTreeSet<PathBuf>, bool)> {
    suites
        .iter()
        .filter_map(|s| match s {
            Suite::Choisir {
                fenetre,
                chemins,
                renommer,
                ..
            } => {
                assert_eq!(*fenetre, FENETRE);
                Some((chemins.iter().cloned().collect(), *renommer))
            }
            _ => None,
        })
        .collect()
}

fn deplaces(suites: &[Suite]) -> Vec<(PathBuf, PathBuf)> {
    suites
        .iter()
        .filter_map(|s| match s {
            Suite::Deplace { ancien, nouveau } => Some((ancien.clone(), nouveau.clone())),
            _ => None,
        })
        .collect()
}

fn chemins<const N: usize>(liste: [&Path; N]) -> BTreeSet<PathBuf> {
    liste.into_iter().map(Path::to_path_buf).collect()
}
