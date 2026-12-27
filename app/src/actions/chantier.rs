//! Le chantier : les opérations en cours, le journal d'annulation (un seul pour toutes les
//! fenêtres, R49) et les fichiers coupés, sur le fil de l'interface. Il lance chaque opération
//! par l'extérieur (`exterieur::avec(|e| e.operer(..))`), lit le presse-papiers par lui, et
//! reçoit leurs nouvelles (avancée, fin, lecture) par son `retour` : dans l'appli, la boucle
//! d'événements de Slint ; dans les tests, un canal.
//!
//! Il ne touche à aucune fenêtre : ce qu'il faut leur montrer revient en [`Suite`], que la
//! liaison remet à chacune (`liaison::actions::appliquer`). Il tient aussi l'arrêt de l'appli
//! tant qu'une opération tourne (R126) : `--quit` attend la fin de la dernière.

pub mod archives;
mod avis;
mod chaine;
mod collage;
mod conduite;
mod copie;
mod corbeille;
mod depart;
mod doublons;
mod fil;
mod fin;
mod fin_de_depot;
mod garde;
mod gestes;
mod la_bas;
mod operation;
mod passage;
mod preparation;
mod relecture;
mod reserve;
mod seule_copie;
mod suivi;

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use recif_core::annulation::{Entree, Faite, Journal, inverse};
use recif_core::chemin::CleDeChemin;
use recif_core::depot::EffetsDepot;
use recif_core::distant::LieuDistant;
use recif_core::etiquettes::Retrait;
use recif_core::format::accorder;
use recif_core::pages::GesteDePage;
use recif_sys::donnees::{ErreurPressePapiers, Fichiers};
use recif_sys::operations::{Demande, Empreinte, Genre};

use crate::exterieur::{self, Exterieur, Relu, Temoins};
use crate::liaison;
use crate::ouvriers::Retour;
use crate::ouvriers::corbeille::{IssueDuVidage, donner};
use avis::elements_participe;
use operation::{LectureEnCours, Lue, Nature, Operation, SansEffet};
use reserve::pour_de_bon;

pub use avis::{AvisDArrivee, noms_changes};
pub use collage::laisser_le_presse_papiers;
pub use copie::FinDeCopie;
pub use corbeille::{
    CORBEILLE_OCCUPEE, Promesse, Sinon, Vidage, message_du_vidage, nom_du_volume, noms_des_volumes,
};
pub use doublons::{DesJetes, FinDesJetes};
pub use fil::{
    agir_au_chantier, avec_chantier, chantier_libre, laisser_sans_reponse, oublier_la_question,
};
pub use fin::FinDOperation;
pub use fin_de_depot::FinDeDepot;
pub use garde::Origine;
#[cfg(test)]
pub use garde::retenues;
pub use la_bas::{AvisDeManque, HoteChange, Laisses, Originaux};
pub use operation::GenreOperation;
pub use preparation::DuGlisser;
pub use relecture::{ARenommer, NomVoulu, Poses, avis_des_disparus};

/// Une opération plus jeune que ce délai ne se montre pas dans la barre (dessin D, R45) : la
/// plupart sont finies avant.
pub const DELAI_PROGRESSION: Duration = Duration::from_millis(400);

pub const RIEN_A_COLLER: &str = "Rien à coller : le presse-papiers ne contient pas de fichiers.";
const RIEN_A_ANNULER: &str = "Rien à annuler.";
const EFFACEMENT_SANS_RETOUR: &str = "L'effacement des Récents ne se défait pas.";
const ANNULER_APRES: &str = "Une opération est en cours : Ctrl+Z après sa fin.";

/// Ce qui revient au chantier d'un ouvrier.
#[derive(Debug)]
pub enum Nouvelle {
    /// L'avancée de l'opération `id`.
    Avancee { id: u64, fait: u32, total: u32 },
    /// Sa fin.
    Finie { id: u64, fin: Box<FinDOperation> },
    /// La lecture du presse-papiers pour un collage dans `dossier`.
    PressePapiers {
        /// La place du collage dans l'ordre des opérations.
        id: u64,
        fenetre: u64,
        dossier: PathBuf,
        lecture: Result<Option<Fichiers>, ErreurPressePapiers>,
        /// Le collage demandé (Ctrl+V), avant la lecture.
        demandee: Instant,
    },
    /// L'identité des cibles de la suppression `id`, qui attend.
    Temoins { id: u64, temoins: Temoins },
    /// Les résultats que vise `demande` sont relus, à la place `id`.
    Relus {
        id: u64,
        origine: Origine,
        demande: Demande,
        relus: Vec<Relu>,
        demandee: Instant,
    },
    /// Ceux qui viennent d'aller au presse-papiers le sont aussi.
    PosesRelues { poses: Poses, relus: Vec<Relu> },
    /// Ce qui se préparait est arrêté : l'avis à en dire.
    Renoncee { fenetre: u64, texte: &'static str },
    /// Le vidage `id` de la corbeille est fini.
    Videe { id: u64, issues: Vec<IssueDuVidage> },
}

/// Ce que les fenêtres, ou l'appli, ont à montrer ou à faire après une action ou une nouvelle.
#[derive(Clone, Debug, PartialEq)]
pub enum Suite {
    /// Un avis dans la barre d'état de la fenêtre.
    Avis { fenetre: u64, texte: String },
    /// Celui d'une copie venue d'ailleurs où il manque quelque chose : il attend d'être lu, avec la liste de ce qui manque.
    Manque { fenetre: u64, manque: AvisDeManque },
    /// L'avis que la fenêtre vient de recevoir promet que Ctrl+Z défera ce geste : `sinon` le remplace dès
    /// que ce n'est plus vrai ([`Chantier::tient`]).
    Promesse {
        fenetre: u64,
        promesse: Promesse,
        sinon: Sinon,
    },
    /// Celui d'un envoi fini, ou d'une archive créée ou extraite, qui dépend du dossier où il se lit.
    Arrivee {
        fenetre: u64,
        avis: AvisDArrivee,
        /// L'opération que son bouton « Annuler » défait ([`Chantier::annuler_l_operation`]).
        annulable: Option<u64>,
    },
    /// Les opérations en cours de la fenêtre ont changé (lancée, avancée, finie).
    Progression { fenetre: u64 },
    /// Les éléments apparus, à choisir à leur arrivée ; `renommer` : le premier passe en
    /// renommage (un élément créé). `lancee` : quand l'utilisateur l'a demandée (Ctrl+V d'un
    /// collage, avant la lecture du presse-papiers) ; un choix qu'il a fait depuis tient (R132).
    Choisir {
        fenetre: u64,
        chemins: Vec<PathBuf>,
        renommer: bool,
        lancee: Instant,
    },
    /// Un élément a changé de place (déplacé ou renommé, y compris par un inverse), pour toutes
    /// les fenêtres : un onglet sur ce dossier ou dessous le suit, son historique aussi
    /// (`Navigation::chemins_deplaces`, avec les autres déplacements de la même opération).
    Deplace { ancien: PathBuf, nouveau: PathBuf },
    /// Ces éléments n'existent plus : les résultats de toutes les fenêtres les perdent, avant l'avis qui
    /// le dit.
    Disparus { chemins: Vec<PathBuf> },
    /// Une opération a changé un hôte distant : chaque onglet qui le montre se relit, une fois.
    HoteChange(HoteChange),
    /// Ce qui y est apparu, à choisir comme [`Suite::Choisir`].
    ChoisirAilleurs {
        fenetre: u64,
        lieux: Vec<LieuDistant>,
        renommer: bool,
        lancee: Instant,
    },
    /// Un fichier d'ailleurs est arrivé pour s'ouvrir, ou sa copie est renvoyée (`ailleurs::ouverts`).
    Copie {
        fenetre: u64,
        numero: u64,
        fin: Box<FinDeCopie>,
    },
    /// Une opération vient de changer ces chemins : les résultats de toutes les fenêtres les relisent.
    Touches { chemins: Vec<PathBuf> },
    /// Le nom demandé pour ce résultat est déjà pris dans son dossier.
    NomPris {
        fenetre: u64,
        chemin: PathBuf,
        nom: OsString,
    },
    /// Ctrl+Z défait ce geste sur sa page : les pages le font, hors du chantier, et le lui rendent
    /// ([`Chantier::rendre_a_la_page`]) si leur fichier ne s'est pas encore laissé lire.
    DefaireSurLaPage {
        fenetre: u64,
        rang: u64,
        geste: GesteDePage,
    },
    /// Ctrl+Z rend ces étiquettes : elles le font, hors du chantier, et le lui rendent
    /// ([`Chantier::rendre_aux_etiquettes`]) si leur fichier ne s'est pas encore laissé lire.
    DefaireSurLesEtiquettes {
        fenetre: u64,
        rang: u64,
        retrait: Retrait,
    },
    /// Une archive demande quelque chose avant d'aller plus loin (mot de passe, taux dépassé, nuage).
    Question {
        fenetre: u64,
        question: archives::Question,
    },
    /// L'archive de cette question a changé de main : elle n'attend plus de réponse.
    QuestionRetiree { fenetre: u64, operation: u64 },
    /// Les fichiers coupés ont changé : les listes de toutes les fenêtres se redessinent.
    Coupes,
    /// Le chantier vient de se mettre au travail, ou au repos ([`Chantier::occupe`]) : l'appli
    /// retient la fin de la session et répond à `--quit` en conséquence. La nouvelle ne porte
    /// pas l'état : l'appli le relit en l'appliquant, une nouvelle appliquée en retard ne peut
    /// donc pas défaire une plus récente.
    Occupation,
    /// L'opération, qui a attendu les aperçus, est finie : ils reprennent (R477).
    Reprise { operation: u64 },
    /// Où en est l'opération de la boîte des doublons que `marque` désigne.
    Doublons {
        fenetre: u64,
        marque: u64,
        quoi: DesJetes,
    },
    /// Un dépôt est fini, raté ou refusé : sa source asynchrone l'apprend ([`FinDeDepot`]).
    FinDeDepot {
        fin: FinDeDepot,
        effet: Option<EffetsDepot>,
    },
}

/// Un dépôt de fichiers (glisser-déposer entrant) : `sources` copiées ou déplacées (`effet`)
/// dans `dossier`, et ce qu'en apprend une source asynchrone à sa fin.
#[derive(Debug)]
pub struct Depot {
    /// La fenêtre qui le demande, et si ses sources sont les fiches d'une page.
    pub origine: Origine,
    pub sources: Vec<PathBuf>,
    pub dossier: PathBuf,
    pub effet: EffetsDepot,
    pub fin: Option<FinDeDepot>,
    /// Choisi après la fin du glisser (le menu du bouton droit, R217) : une source qui n'attend
    /// pas a pu reprendre ses fichiers entre-temps, et l'avis de l'échec le dit.
    pub apres_le_glisse: bool,
    /// Un autre programme a posé ces sources : ses extensions de copie sont consultées
    /// (`Options::avec_extensions`).
    pub d_ailleurs: bool,
}

/// Une opération en cours d'une fenêtre, telle que sa ligne la montre.
#[derive(Clone, Debug, PartialEq)]
pub struct EnCours {
    /// Ce qu'« Arrêter » donne à [`Chantier::arreter`].
    pub id: u64,
    pub genre: GenreOperation,
    /// « Copie de 3 éléments », ou « En attente : copie de 3 éléments ».
    pub libelle: String,
    /// La part faite, de 0 à 1.
    pub part: f32,
    /// Les autres opérations en cours de la fenêtre.
    pub autres: usize,
    /// Quand elle a été lancée.
    pub depuis: Instant,
}

/// Vrai si une opération lancée à `depuis` se montre à `maintenant` : passé 400 ms (dessin D).
pub fn montrer_la_progression(depuis: Instant, maintenant: Instant) -> bool {
    maintenant.saturating_duration_since(depuis) > DELAI_PROGRESSION
}

/// Les opérations, le journal d'annulation et les fichiers coupés de toutes les fenêtres.
pub struct Chantier {
    retour: Retour<Nouvelle>,
    journal: Journal,
    /// Les opérations en cours, dans l'ordre où elles ont été lancées.
    operations: Vec<Operation>,
    /// Les lectures en cours, du presse-papiers ou de résultats : chacune garde la place de son opération,
    /// que tout ce qui est demandé après attend, faute de savoir ce qu'elle touchera (R678).
    lectures: Vec<LectureEnCours>,
    /// Les suppressions définitives dont la boîte attend sa réponse (`reserve.rs`) : elles ne comptent
    /// pour rien en cours, et rien ne les attend. Ce qui se prépare pour un hôte distant y est aussi (`preparation.rs`).
    reservees: Vec<Operation>,
    /// Les fichiers que Récif a coupés, tant qu'ils sont sur le presse-papiers, par leur clé :
    /// chaque ligne montrée demande si elle l'est (`est_coupe`), sur le fil de l'interface.
    coupes: HashSet<CleDeChemin>,
    /// De même de ceux d'un lieu distant (`collage.rs`) ; jamais les deux à la fois.
    coupe_la_bas: Option<collage::CoupeLaBas>,
    /// Combien de fois Récif a écrit sur le presse-papiers.
    pose: u64,
    /// Le numéro de la dernière opération demandée.
    dernier: u64,
    /// Celui du dernier vidage de la corbeille.
    dernier_vidage: u64,
    /// Les contenus de la corbeille effacés pour de bon un par un : aucune promesse ne les reprend plus.
    effaces: HashSet<CleDeChemin>,
    /// La corbeille se vide.
    vidage: Option<corbeille::VidageEnCours>,
    /// Les archives qui attendent une réponse (`archives.rs`), par le numéro de l'opération qui l'a demandée.
    en_suspens: HashMap<u64, archives::EnSuspens>,
    /// Ce qui dit si les arrivées d'une archive ont changé, par le rang de son entrée au journal.
    empreintes: HashMap<u64, Vec<(PathBuf, Option<Empreinte>)>>,
    /// Les places d'origine où un élément déplacé est encore en partie (`Options::en_deux`), par le rang de son entrée.
    en_deux: HashMap<u64, HashSet<CleDeChemin>>,
    /// D'où viennent les arrivées d'une copie d'ailleurs, par le rang de son entrée au journal (`seule_copie.rs`).
    venus: HashMap<u64, Vec<seule_copie::Rapportee>>,
    /// Fait lâcher aux aperçus ce qu'une opération va toucher ; vrai si elle doit attendre
    /// [`Chantier::partir`].
    lacher: Lacher,
}

/// Voir `liaison::lacher_avant`.
pub(crate) type Lacher = Box<dyn Fn(u64, &[PathBuf]) -> bool>;

/// Des éléments à copier ou à couper ; `noms` : ceux qu'ils auront chez un autre programme, s'ils ne gardent pas
/// le leur (voir `recif_sys::donnees::nommees`).
#[derive(Debug, Clone, Default)]
pub struct APoser {
    pub chemins: Vec<PathBuf>,
    pub noms: Vec<OsString>,
}

impl From<Vec<PathBuf>> for APoser {
    fn from(chemins: Vec<PathBuf>) -> Self {
        Self {
            chemins,
            noms: Vec::new(),
        }
    }
}

impl Chantier {
    /// Un chantier vide ; `retour` rapporte les nouvelles de ses ouvriers.
    pub fn new(retour: Retour<Nouvelle>) -> Self {
        Self::avec_apercus(retour, Box::new(liaison::lacher_avant))
    }

    /// Un chantier dont `lacher` fait lâcher les aperçus (ceux d'un essai dans les tests).
    pub(crate) fn avec_apercus(retour: Retour<Nouvelle>, lacher: Lacher) -> Self {
        Self {
            retour,
            journal: Journal::default(),
            operations: Vec::new(),
            lectures: Vec::new(),
            reservees: Vec::new(),
            coupes: HashSet::new(),
            coupe_la_bas: None,
            pose: 0,
            dernier: 0,
            dernier_vidage: 0,
            effaces: HashSet::new(),
            vidage: None,
            en_suspens: HashMap::new(),
            empreintes: HashMap::new(),
            en_deux: HashMap::new(),
            venus: HashMap::new(),
            lacher,
        }
    }

    /// Copie `chemins` dans le presse-papiers ; les fichiers coupés avant ne le sont plus.
    #[must_use = "ses suites vont aux fenêtres et à l'appli (`liaison::actions::appliquer`)"]
    pub fn copier(&mut self, origine: impl Into<Origine>, quoi: impl Into<APoser>) -> Vec<Suite> {
        self.poser(origine.into(), quoi.into(), false)
    }

    /// Coupe `chemins` : ils vont au presse-papiers et se montrent coupés. Si le presse-papiers
    /// refuse, rien n'est marqué coupé.
    #[must_use = "ses suites vont aux fenêtres et à l'appli (`liaison::actions::appliquer`)"]
    pub fn couper(&mut self, origine: impl Into<Origine>, quoi: impl Into<APoser>) -> Vec<Suite> {
        self.poser(origine.into(), quoi.into(), true)
    }

    fn poser(&mut self, origine: Origine, quoi: APoser, coupes: bool) -> Vec<Suite> {
        let APoser { chemins, noms } = quoi;
        let fenetre = origine.fenetre;
        if chemins.is_empty() {
            return Vec::new();
        }
        if coupes && let Some(refus) = garde::retenir_la_coupe(origine) {
            return vec![Suite::Avis {
                fenetre,
                texte: refus.to_owned(),
            }];
        }
        if let Err(e) = exterieur::avec(|e| e.copier_fichiers(&chemins, &noms, coupes)) {
            return vec![Suite::Avis {
                fenetre,
                texte: e.to_string(),
            }];
        }
        if coupes {
            donner(&chemins);
        }
        self.pose += 1;
        let n = chemins.len();
        if !coupes {
            let texte = format!("{}.", elements_participe(n, "copié"));
            let mut suites = vec![Suite::Avis { fenetre, texte }];
            suites.extend(self.oublier_les_coupes());
            return suites;
        }
        let texte = format!(
            "{}. Ctrl+V pour {} coller.",
            elements_participe(n, "coupé"),
            accorder(n as u64, "le", "les")
        );
        self.coupes = chemins.iter().map(CleDeChemin::de).collect();
        self.coupe_la_bas = None;
        vec![Suite::Avis { fenetre, texte }, Suite::Coupes]
    }

    /// Colle dans `dossier` les fichiers du presse-papiers : la lecture se fait sur un ouvrier
    /// (par l'extérieur), et la suite à son retour ([`Chantier::recevoir`]).
    #[must_use = "ses suites vont aux fenêtres et à l'appli (`liaison::actions::appliquer`)"]
    pub fn coller(&mut self, fenetre: u64, dossier: PathBuf) -> Vec<Suite> {
        let demandee = Instant::now();
        self.suivre(|chantier| {
            let id = chantier.garder_une_place(Lue::PressePapiers);
            let retour = chantier.retour.clone();
            exterieur::avec(|e| {
                e.lire_fichiers(Arc::new(move |lecture| {
                    retour(Nouvelle::PressePapiers {
                        id,
                        fenetre,
                        dossier: dossier.clone(),
                        lecture,
                        demandee,
                    });
                }));
            });
            Vec::new()
        })
    }

    /// Fait le dépôt `depot` (copie ou déplacement), sauf refus : une opération comme une autre, qui
    /// attend celles auxquelles elle est liée (le nom validé par le geste du dépôt : R150, R675).
    #[must_use = "ses suites vont aux fenêtres et à l'appli (`liaison::actions::appliquer`)"]
    pub fn deposer(&mut self, depot: Depot) -> Vec<Suite> {
        self.suivre(|chantier| chantier.deposer_sans_suivi(depot))
    }

    /// Met `chemins` à la corbeille, ou les supprime pour de bon (`definitif` : Récif a déjà
    /// demandé).
    #[must_use = "ses suites vont aux fenêtres et à l'appli (`liaison::actions::appliquer`)"]
    pub fn supprimer(
        &mut self,
        origine: impl Into<Origine>,
        chemins: Vec<PathBuf>,
        definitif: bool,
    ) -> Vec<Suite> {
        let origine = origine.into();
        if chemins.is_empty() {
            return Vec::new();
        }
        let (demande, nature) = if definitif {
            pour_de_bon(chemins)
        } else {
            (Demande::Corbeille { cibles: chemins }, Nature::Corbeille)
        };
        self.suivre(|chantier| {
            chantier.lancer(origine, demande, nature, Instant::now());
            Vec::new()
        })
    }

    /// Renomme `chemin` en `nom`.
    #[must_use = "ses suites vont aux fenêtres et à l'appli (`liaison::actions::appliquer`)"]
    pub fn renommer(
        &mut self,
        origine: impl Into<Origine>,
        chemin: PathBuf,
        nom: OsString,
    ) -> Vec<Suite> {
        let origine = origine.into();
        self.suivre(|chantier| {
            chantier.lancer(
                origine,
                Demande::Renommer { chemin, nom },
                Nature::Renommage,
                Instant::now(),
            );
            Vec::new()
        })
    }

    /// Crée un dossier ou un fichier `nom` dans `dossier` ; il sera choisi et passera en
    /// renommage à son arrivée.
    #[must_use = "ses suites vont aux fenêtres et à l'appli (`liaison::actions::appliquer`)"]
    pub fn creer(
        &mut self,
        fenetre: u64,
        dossier: PathBuf,
        genre: Genre,
        nom: OsString,
    ) -> Vec<Suite> {
        self.suivre(|chantier| {
            let demande = Demande::Creer {
                dossier,
                nom,
                genre,
            };
            let origine = Origine::sans_liste(fenetre);
            chantier.lancer(origine, demande, Nature::Creation, Instant::now());
            Vec::new()
        })
    }

    /// Ctrl+Z, au clavier, où rien ne nomme ce qui va se défaire : [`Self::annuler`], sauf juste après l'effacement
    /// des Récents, où il prévient une fois avant de toucher à ce qui précède.
    #[must_use = "ses suites vont aux fenêtres et à l'appli (`liaison::actions::appliquer`)"]
    pub fn annuler_au_clavier(&mut self, fenetre: u64) -> Vec<Suite> {
        if self.occupe() || !self.journal.passer_l_effacement() {
            return self.annuler(fenetre);
        }
        let texte = match self.annulable() {
            Some(quoi) => format!("{EFFACEMENT_SANS_RETOUR} Un autre Ctrl+Z annulera {quoi}."),
            None => EFFACEMENT_SANS_RETOUR.to_owned(),
        };
        vec![Suite::Avis { fenetre, texte }]
    }

    /// Vrai si Ctrl+Z a quelque chose à dire même sans rien à défaire : une opération court, les Récents
    /// viennent d'être effacés, ou ce qu'il jetterait n'existe plus que sur ce PC.
    pub fn repond_a_ctrl_z(&self) -> bool {
        self.occupe() || self.journal.finit_par_un_effacement() || self.le_dernier_est_seul()
    }

    /// Ctrl+Z : lance l'inverse de la dernière opération et la retire du journal, ou rend le geste à défaire
    /// sur une page ou les étiquettes ; à la fin, ce qu'il n'a pas défait y revient, sauf après deux échecs
    /// sans progrès (`AAnnuler::apres`). Refusé pendant une opération (ou la lecture d'un collage).
    /// Le moteur contrôle le disque avant d'agir : un élément qui manque, ou qui n'est plus dans la
    /// corbeille, échoue avec un avis, sans rien toucher d'autre.
    #[must_use = "ses suites vont aux fenêtres et à l'appli (`liaison::actions::appliquer`)"]
    pub fn annuler(&mut self, fenetre: u64) -> Vec<Suite> {
        if self.occupe() {
            return vec![Suite::Avis {
                fenetre,
                texte: ANNULER_APRES.to_owned(),
            }];
        }
        let (rang, mut a_annuler) = match self.journal.retirer() {
            Some((rang, Entree::Operation(a_annuler))) => (rang, a_annuler),
            Some((rang, Entree::Page(geste))) => {
                return vec![Suite::DefaireSurLaPage {
                    fenetre,
                    rang,
                    geste,
                }];
            }
            Some((rang, Entree::Etiquettes(retrait))) => {
                return vec![Suite::DefaireSurLesEtiquettes {
                    fenetre,
                    rang,
                    retrait,
                }];
            }
            None => {
                return vec![Suite::Avis {
                    fenetre,
                    texte: RIEN_A_ANNULER.to_owned(),
                }];
            }
        };
        let seules = self.garder_les_seules(rang, &mut a_annuler, fenetre);
        if matches!(&a_annuler.faite, Faite::Copie { copies } if copies.is_empty()) {
            return seules.into_iter().collect();
        }
        self.suivre(|chantier| {
            let demande = Demande::Inverse(inverse(&a_annuler.faite));
            chantier.lancer(
                Origine::sans_liste(fenetre),
                demande,
                Nature::Inverse { rang, a_annuler },
                Instant::now(),
            );
            seules.into_iter().collect()
        })
    }

    /// Une nouvelle d'un ouvrier ; ce que les fenêtres ont à montrer.
    #[must_use = "ses suites vont aux fenêtres et à l'appli (`liaison::actions::appliquer`)"]
    pub fn recevoir(&mut self, nouvelle: Nouvelle) -> Vec<Suite> {
        self.suivre(|chantier| chantier.recevoir_sans_suivi(nouvelle))
    }

    /// Ce que Ctrl+Z défera : « la copie de 3 éléments », pour le libellé d'« Annuler » ; un nom
    /// cité garde ses délimiteurs : le menu l'abrège au milieu (R167, R194).
    pub fn annulable(&self) -> Option<String> {
        if self.le_dernier_est_seul() {
            return None;
        }
        (self.journal.dernier()).map(|entree| entree.libelle().defini())
    }

    /// Vrai si `chemin` est coupé (montré éteint) : un repli de casse et une recherche, quel que
    /// soit le nombre de fichiers coupés.
    pub fn est_coupe(&self, chemin: &Path) -> bool {
        !self.coupes.is_empty() && self.coupes.contains(&CleDeChemin::de(chemin))
    }

    /// Le presse-papiers a changé (`WM_CLIPBOARDUPDATE`) : si nos fichiers coupés n'y sont plus
    /// (une autre appli y a posé autre chose), ils ne sont plus coupés.
    #[must_use = "ses suites vont aux fenêtres et à l'appli (`liaison::actions::appliquer`)"]
    pub fn presse_papiers_change(&mut self) -> Vec<Suite> {
        let rien = self.coupes.is_empty() && self.coupe_la_bas.is_none();
        if rien || exterieur::avec(Exterieur::coupe_a_nous) {
            return Vec::new();
        }
        self.oublier_les_coupes()
    }

    /// La plus ancienne opération en cours de la fenêtre, et le nombre des autres.
    pub fn en_cours(&self, fenetre: u64) -> Option<EnCours> {
        let gardees = (self.reservees.iter()).filter(|o| o.se_prepare_sous_les_yeux());
        let siennes = self.operations.iter().chain(gardees);
        let siennes = siennes.filter(|o| o.fenetre == fenetre);
        let premiere = siennes.clone().min_by_key(|o| o.id)?;
        Some(EnCours {
            id: premiere.id,
            genre: premiere.genre,
            libelle: premiere.libelle_montre(),
            part: premiere.part,
            autres: siennes.count() - 1,
            depuis: premiere.depuis,
        })
    }

    /// Copie dans le presse-papiers le chemin de chaque élément, entre guillemets, un par ligne,
    /// comme « Copier en tant que chemin d'accès » (R52) ; un nom hors Unicode passe tel quel.
    /// L'appelant donne le dossier courant quand rien n'est choisi.
    #[must_use = "ses suites vont aux fenêtres et à l'appli (`liaison::actions::appliquer`)"]
    pub fn copier_chemin(&mut self, fenetre: u64, chemins: Vec<PathBuf>) -> Vec<Suite> {
        if chemins.is_empty() {
            return Vec::new();
        }
        let mut texte = OsString::new();
        for (rang, chemin) in chemins.iter().enumerate() {
            if rang > 0 {
                texte.push("\r\n");
            }
            texte.push("\"");
            texte.push(chemin);
            texte.push("\"");
        }
        self.copier_les_adresses(fenetre, chemins.len(), &texte)
    }

    /// Copie dans le presse-papiers ce `texte`, l'adresse de `combien` éléments.
    #[must_use = "ses suites vont aux fenêtres et à l'appli (`liaison::actions::appliquer`)"]
    pub fn copier_les_adresses(
        &mut self,
        fenetre: u64,
        combien: usize,
        texte: &OsStr,
    ) -> Vec<Suite> {
        match exterieur::avec(|e| e.copier_texte(texte)) {
            Ok(()) => {
                self.pose += 1;
                let texte = match combien {
                    1 => "Chemin copié.".to_owned(),
                    n => format!("{n} chemins copiés."),
                };
                // Le texte a pris la place des fichiers coupés sur le presse-papiers.
                let mut suites = vec![Suite::Avis { fenetre, texte }];
                suites.extend(self.oublier_les_coupes());
                suites
            }
            Err(e) => vec![Suite::Avis {
                fenetre,
                texte: e.to_string(),
            }],
        }
    }

    /// Vrai pendant une opération, même en attente, ou la lecture d'un collage : Ctrl+Z et l'arrêt
    /// attendent.
    pub fn occupe(&self) -> bool {
        !self.operations.is_empty() || !self.lectures.is_empty()
    }

    /// Des éléments coupés attendent d'être collés.
    pub fn a_des_coupes(&self) -> bool {
        !self.coupes.is_empty() || self.coupe_la_bas.is_some()
    }

    /// Ce que sont les opérations en cours, dans l'ordre de leur lancement (et les lectures d'un
    /// collage), pour le journal : vide au repos. `--quit` n'arrête pas l'appli tant qu'il y en a
    /// (R126).
    pub fn libelles_en_cours(&self) -> Vec<String> {
        let operations = self.operations.iter();
        let mut libelles: Vec<String> = operations.map(Operation::libelle_montre).collect();
        let combien = |quoi| self.lectures.iter().filter(|l| l.quoi == quoi).count();
        for (n, quoi) in [
            (combien(Lue::PressePapiers), "du presse-papiers"),
            (combien(Lue::Resultats), "de résultats"),
        ] {
            if n > 0 {
                let lectures = accorder(n as u64, "lecture", "lectures");
                libelles.push(format!("{lectures} {quoi}"));
            }
        }
        if self.vidage.is_some() {
            libelles.push("vidage de la corbeille".to_owned());
        }
        libelles
    }
}
