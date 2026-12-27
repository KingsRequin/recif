//! Les opérations sur les fichiers (copier, déplacer, renommer, créer, mettre à la corbeille,
//! restaurer, supprimer pour de bon), par le moteur de Windows (`IFileOperation`), chacune sur
//! son propre fil STA.

mod archive;
mod arrivees;
mod bilan;
#[cfg(test)]
mod boites_de_windows;
mod cadence;
mod carnet;
mod conduite;
mod corbeille;
mod drapeaux;
mod empreinte;
mod eveil;
mod garant;
mod liens;
mod lot;
mod mise_en_file;
mod provisoires;
mod puits;
mod rappel;
mod recolte;
#[cfg(test)]
mod reglages_d_essai;
#[cfg(test)]
mod tests;
pub(crate) mod trace;
mod vagues;

use std::collections::HashSet;
use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use recif_core::annulation::Inverse;
use recif_core::apercu::Jeton;
use recif_core::chemin::CleDeChemin;
use recif_core::distant::{DemandeDistante, Hote};

use crate::com::ComSta;
use crate::incidents;
use crate::surveillance::{Temoin, lacher_sous};
pub use archive::{BilanDArchive, Cites, Manque};
use bilan::erreur_interne;
pub use bilan::{Avancee, Bilan};
pub use carnet::{Carnet, Reparation};
use conduite::executer;
pub(crate) use corbeille::effacer_la_fiche;
#[cfg(any(test, feature = "garde-essais"))]
pub use corbeille::retirer_de_la_corbeille;
pub use drapeaux::{ConfirmationCorbeille, drapeaux};
use empreinte::ecarter_les_modifies;
pub use empreinte::{Empreinte, Somme};
pub use eveil::Eveil;
pub use garant::{Garant, Garants};
pub use mise_en_file::{LONGUEUR_MAX as CHEMIN_MAX, trop_long};
pub use provisoires::{
    Attente, Menage, Patience, Provisoire, Provisoires, eprouver, est_un_provisoire, place_libre,
};
use rappel::Rappel;
pub use recolte::{chemins_de, departs, departs_distants, hors_de_la_racine};
use recolte::{refus_d_un_nom_change, refus_hors_de_la_racine};

/// Ce que crée `Demande::Creer`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Genre {
    Dossier,
    FichierTexte,
}

/// Une opération demandée. Une source peut être le contenu `$R…` d'un élément jeté : il arrive sous son nom
/// d'origine, et sa fiche `$I…` s'efface dès qu'il a quitté la corbeille (`mise_en_file.rs`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Demande {
    Copier {
        sources: Vec<PathBuf>,
        dossier: PathBuf,
    },
    Deplacer {
        sources: Vec<PathBuf>,
        dossier: PathBuf,
    },
    /// Mettre à la corbeille ; Windows demande avant d'effacer pour de bon ce qui ne peut pas y
    /// aller.
    Corbeille {
        cibles: Vec<PathBuf>,
    },
    /// Supprimer pour de bon, sans autre question (Récif a déjà demandé).
    Supprimer {
        cibles: Vec<PathBuf>,
    },
    Renommer {
        chemin: PathBuf,
        nom: OsString,
    },
    Creer {
        dossier: PathBuf,
        nom: OsString,
        genre: Genre,
    },
    /// Renommer plusieurs éléments ensemble ; chaque couple est `(avant, après)`, en chemins complets. Un nom peut
    /// passer de l'un à l'autre (R1713).
    RenommerEnLot {
        paires: Vec<(PathBuf, PathBuf)>,
    },
    /// Faire de `sources` l'archive zip `archive`.
    Compresser {
        sources: Vec<PathBuf>,
        archive: PathBuf,
    },
    /// Extraire `archive` dans `dossier`. Son mot de passe n'est pas ici : cette demande se garde et s'affiche.
    Extraire {
        archive: PathBuf,
        dossier: PathBuf,
    },
    /// Ce qu'un hôte distant a à lire ou à changer.
    Distante(DemandeDistante),
    /// Défaire une opération (Ctrl+Z).
    Inverse(Inverse),
}

impl Demande {
    /// Vrai si un hôte distant y a sa part, un Ctrl+Z compris : le moteur de Windows ne la mène pas.
    pub fn est_distante(&self) -> bool {
        matches!(
            self,
            Self::Distante(_) | Self::Inverse(Inverse::RenommageDistant { .. })
        )
    }

    /// L'hôte distant qui y a sa part.
    pub fn hote(&self) -> Option<&Hote> {
        match self {
            Self::Distante(demande) => Some(demande.hote()),
            Self::Inverse(Inverse::RenommageDistant { paires }) => {
                paires.first().map(|(de, _)| &de.hote)
            }
            _ => None,
        }
    }
}

/// Pourquoi [`lancer`] ne mène pas `demande` ; `None` s'il la mène.
fn menee_ailleurs(demande: &Demande) -> Option<&'static str> {
    Some(match demande {
        // Windows ne le fait pas : l'appli s'en charge (R1700).
        Demande::Compresser { .. } | Demande::Extraire { .. } => {
            "Le moteur de Windows ne mène pas les archives."
        }
        // Rien chez un hôte n'est un chemin (R2200).
        Demande::Distante(_) | Demande::Inverse(Inverse::RenommageDistant { .. }) => {
            "Le moteur de Windows ne mène rien dans les lieux distants."
        }
        Demande::Copier { .. }
        | Demande::Deplacer { .. }
        | Demande::Corbeille { .. }
        | Demande::Supprimer { .. }
        | Demande::Renommer { .. }
        | Demande::RenommerEnLot { .. }
        | Demande::Creer { .. }
        | Demande::Inverse(
            Inverse::Corbeille(_)
            | Inverse::Deplacer(_)
            | Inverse::RenommerEnLot { .. }
            | Inverse::Restaurer(_),
        ) => return None,
    })
}

/// La façon de mener l'opération.
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// La fenêtre (HWND) qui porte les boîtes de Windows.
    pub proprietaire: Option<isize>,
    /// Essais seulement : aucune fenêtre de Windows (`FOF_NO_UI`), et un conflit renomme
    /// toujours (`FOF_RENAMEONCOLLISION`), jamais n'écrase. Sans effet hors de `cfg(test)` et
    /// de `garde-essais` : une opération de Récif ne passe jamais par `FOF_NO_UI`, qui
    /// effacerait pour de bon sans question ce qui ne peut pas aller à la corbeille.
    pub sans_fenetre: bool,
    /// Essais sans fenêtre seulement : un conflit remplace le fichier déjà là, comme « Remplacer »
    /// dans la boîte de Windows, au lieu de renommer.
    pub remplacer: bool,
    /// Toute source et toute destination doit être sous ce dossier (garde-fou des essais).
    pub racine: Option<PathBuf>,
    /// Essais seulement : l'essai retirera de la corbeille de Windows ce que l'opération y met. Sans cette
    /// promesse, y mettre quoi que ce soit panique (garde-fou des essais).
    pub ramasse: bool,
    /// Pour une mise à la corbeille : ce que Windows effacerait pour de bon arrête l'opération, et rien ne se
    /// confirme. Sans elle, Windows demande.
    pub corbeille_ou_rien: bool,
    /// Pour des doublons : celui qui reste à la place de chacun, revu juste avant que Windows ne le prenne.
    pub garants: Garants,
    /// Pour une suppression, le témoin de chaque cible, dans l'ordre, telle qu'elle a été demandée : si l'une
    /// n'est plus la même juste avant d'agir, rien ne se fait (`Bilan::autre_element`).
    pub temoins: Option<Vec<Temoin>>,
    /// Pour défaire une copie, l'empreinte de ce qui est apparu : ce qui a changé depuis, ou n'en a pas, reste (`Bilan::modifies`).
    pub empreintes: Vec<(PathBuf, Option<Empreinte>)>,
    /// Pour défaire un déplacement, les places où l'élément est déjà en partie : il s'y fond, pour finir de revenir. Ailleurs,
    /// un dossier ne se fond jamais dans celui qui a pris sa place.
    pub en_deux: HashSet<CleDeChemin>,
    /// Windows consulte les extensions de copie avant de toucher à un dossier. Seulement pour des sources
    /// posées par un autre programme : WinSCP apprend par la sienne où l'on a lâché ses fichiers. Deux
    /// opérations qui les consultent ne vont jamais ensemble, l'appelant y veille (R934).
    pub avec_extensions: bool,
    /// Le temps laissé à un verrou bref (un antivirus) avant de retenter ce qu'un renommage en lot n'a pas pu finir.
    pub repit: Duration,
    /// Où un renommage en lot note ce qu'il met en route, au cas où il serait coupé ; sans lui, rien ne se note.
    pub carnet: Option<Arc<Carnet>>,
    /// Essais seulement : l'opération attend que la retenue soit lâchée avant d'agir.
    pub retenue: Option<Retenue>,
}

/// Vrai si une suppression ne vise plus les éléments que disent ses témoins.
fn vise_autre_chose(demande: &Demande, temoins: Option<&[Temoin]>) -> bool {
    let (Some(temoins), Demande::Corbeille { cibles } | Demande::Supprimer { cibles }) =
        (temoins, demande)
    else {
        return false;
    };
    cibles.len() != temoins.len()
        || (cibles.iter().zip(temoins))
            .any(|(cible, temoin)| Temoin::de(cible).as_ref() != Some(temoin))
}

/// Retient une opération avant qu'elle n'agisse, aussi longtemps que le test le veut, sans
/// compter sur la vitesse de la machine. Neuve, elle est tenue.
#[derive(Clone, Debug)]
pub struct Retenue(Arc<(Mutex<bool>, Condvar)>);

impl Retenue {
    pub fn new() -> Self {
        Self(Arc::new((Mutex::new(true), Condvar::new())))
    }

    /// Laisse partir l'opération retenue.
    pub fn lacher(&self) {
        let (tenue, signal) = &*self.0;
        *tenue.lock().unwrap_or_else(PoisonError::into_inner) = false;
        signal.notify_all();
    }

    /// Attend que la retenue soit lâchée.
    pub fn attendre(&self) {
        let (tenue, signal) = &*self.0;
        let mut garde = tenue.lock().unwrap_or_else(PoisonError::into_inner);
        while *garde {
            garde = signal.wait(garde).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl Default for Retenue {
    /// Tenue, comme [`Retenue::new`].
    fn default() -> Self {
        Self::new()
    }
}

/// L'arrêt demandé d'une opération : un fichier en cours de copie s'arrête aussi, sans rien laisser à
/// l'arrivée, et les éléments suivants ne se font pas.
#[derive(Clone, Debug, Default)]
pub struct Annulation(Arc<AtomicU64>);

impl Annulation {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn annuler(&self) {
        self.0.store(1, Ordering::SeqCst);
    }

    pub fn est_levee(&self) -> bool {
        self.0.load(Ordering::SeqCst) != 0
    }

    /// Le même arrêt, pour un lecteur qui ne connaît que les jetons (R260).
    pub fn jeton(&self) -> Jeton {
        Jeton::new(Arc::clone(&self.0), 0)
    }
}

/// Vrai si ce programme a le garde-fou des essais : hors de lui, `Options::sans_fenetre` est sans
/// effet, et un essai ne doit lancer aucune vraie opération.
pub const GARDE_DES_ESSAIS: bool = cfg!(any(test, feature = "garde-essais"));

/// Vrai pour un essai sans fenêtre ; toujours faux hors des essais, quoi que dise `options`.
fn essai_sans_fenetre(options: &Options) -> bool {
    GARDE_DES_ESSAIS && options.sans_fenetre
}

/// Lance l'opération et rend la main tout de suite. Un fil « recif-operation » la mène en STA ;
/// `rappel` y est appelé, dans l'ordre des événements, et `Avancee::Fin` vient toujours en
/// dernier, une seule fois, même si le moteur panique (la fin dit alors l'erreur interne). Seule
/// exception : si le rappel lui-même panique, l'opération s'arrête et plus rien ne lui est
/// appelé, pas même la fin ; la panique est signalée aux incidents (R135).
///
/// Le garde-fou est vérifié ici, sur le fil de l'appelant, avant de créer le fil : une
/// opération qui sort de `options.racine` ne fait rien et rend aussitôt, par le rappel et sur ce
/// fil, un `Bilan` vide avec l'erreur « Hors de la racine d'essai : <chemin> ». En essai
/// (`garde-essais`), une opération sans racine, ou hors du dossier temporaire, panique.
///
/// Rend une erreur si le fil n'a pas pu être créé, ou si la demande ne se mène pas ici : rien n'est
/// fait, et le rappel n'est pas appelé.
pub fn lancer(
    demande: Demande,
    options: Options,
    annulation: Annulation,
    rappel: Box<dyn Fn(Avancee) + Send>,
) -> io::Result<()> {
    #[cfg(any(test, feature = "garde-essais"))]
    recolte::garde_des_essais(&demande, &options);
    let refus = refus_hors_de_la_racine(&demande, &options);
    if let Some(bilan) = refus.or_else(|| refus_d_un_nom_change(&demande)) {
        rappel(Avancee::Fin(Box::new(bilan)));
        return Ok(());
    }
    if let Some(raison) = menee_ailleurs(&demande) {
        return Err(io::Error::new(io::ErrorKind::Unsupported, raison));
    }
    #[cfg(test)]
    let essai = reglages_d_essai::lire();
    thread::Builder::new()
        .name("recif-operation".into())
        .spawn(move || {
            let rappel = Rc::new(Rappel::new(rappel));
            let pour_le_puits = rappel.clone();
            // Une panique du moteur (hors des événements de Windows, que le puits garde
            // lui-même) n'empêche pas la fin : COM est rendu en remontant (`ComSta`, après
            // l'opération et le puits), puis la fin dit l'erreur interne.
            let mener = || {
                #[cfg(test)]
                reglages_d_essai::poser(essai);
                if let Some(retenue) = &options.retenue {
                    retenue.attendre();
                }
                if vise_autre_chose(&demande, options.temoins.as_deref()) {
                    return Bilan {
                        autre_element: true,
                        ..Bilan::default()
                    };
                }
                let empreintes = &options.empreintes;
                let (demande, modifies) = ecarter_les_modifies(demande.clone(), empreintes);
                if !modifies.is_empty() && departs(&demande).is_empty() {
                    return Bilan {
                        modifies,
                        ..Bilan::default()
                    };
                }
                let _com = ComSta::initialiser();
                let drapeaux = drapeaux(&demande, &options, ConfirmationCorbeille::de_windows());
                #[cfg(test)]
                let drapeaux = essai.conflit.appliquer(drapeaux);
                let bilan = executer(&demande, &options, drapeaux, annulation, pour_le_puits);
                Bilan { modifies, ..bilan }
            };
            // Rendues après la fin : l'appli sait alors où est leur dossier.
            let _laches = lacher_sous(&departs(&demande));
            let bilan = incidents::intercepter("Opération sur les fichiers", mener).unwrap_or_else(
                |message| Bilan {
                    erreurs: vec![erreur_interne(&message)],
                    restes: trace::restes(&demande, None),
                    ..Bilan::default()
                },
            );
            rappel.finir(bilan);
        })?;
    Ok(())
}
