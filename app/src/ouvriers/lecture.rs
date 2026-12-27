//! La lecture d'un dossier sur un ouvrier : sa surveillance d'abord (voir `surveillance.rs`),
//! puis des lots triés, puis la fin.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io;
use std::ops::ControlFlow;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use recif_core::distant::docker::{PanneDocker, Parc};
use recif_core::distant::{LieuDistant, Panne, Place};
use recif_core::entree::Entree;
use recif_core::projet::Projet;
use recif_core::tri::Tri;
use recif_distant::Appareil;
use recif_sys::liste::{BilanAPlat, ErreurListe, lister, vraie_casse};
use recif_sys::patience::dit_muet;
use recif_sys::surveillance::Changement;

use super::a_plat::lire_a_plat;
use super::corbeille::DeLaCorbeille;
use super::distant::Lue;
use super::envoi::Envoi;
use super::recherche::{Tailles, Trouvailles};
use super::surveillance::{Garde, armer_surveillance};
use super::{Retour, erreur_de_lancement, lancer};
use crate::exterieur::{self, Relu};
use crate::incidents::signaler;
use crate::journal;

/// Taille des lots que `lister` remet.
pub(super) const LOT: usize = 256;
/// Ce qu'une lecture de dossier, puis sa surveillance, rendent à leur panneau.
#[derive(Debug)]
pub enum Lecture {
    /// Le chemin tel que le disque l'écrit (casse, noms longs), quand il diffère de la demande ;
    /// envoyé avant tout lot.
    Emplacement { generation: u64, chemin: PathBuf },
    /// Des entrées lues, triées selon `tri`.
    Lot {
        generation: u64,
        tri: Tri,
        entrees: Vec<Entree>,
    },
    /// La lecture est finie : tous ses lots sont partis avant.
    Fin {
        generation: u64,
        resultat: Result<(), ErreurListe>,
        /// Celui d'une vue à plat lue sans erreur.
        bilan: Option<BilanAPlat>,
    },
    /// L'hôte a dit où est le dossier de départ demandé ([`Ailleurs::Depart`](recif_core::distant::Ailleurs)) ; envoyé avant
    /// tout lot.
    DepartAilleurs { generation: u64, lieu: LieuDistant },
    /// La lecture d'un lieu distant est finie, connexion comprise : tous ses lots sont partis avant, et ils valent même
    /// si elle a échoué.
    FinAilleurs {
        generation: u64,
        resultat: Result<Lue, Panne>,
    },
    /// L'hôte de ce lieu distant vient d'ouvrir, et ce qui dure encore est la lecture ; ou sa session vient de mourir, et
    /// c'est la connexion.
    HoteJoint { generation: u64 },
    /// La place du volume de ce lieu distant, si son hôte la dit ; après une fin sans panne.
    PlaceAilleurs {
        generation: u64,
        place: Option<Place>,
    },
    /// Les téléphones joints à ce PC, prêts ou non.
    Telephones {
        generation: u64,
        resultat: Result<Vec<Appareil>, Panne>,
    },
    /// Les conteneurs d'un serveur.
    Docker {
        generation: u64,
        resultat: Result<Parc, PanneDocker>,
    },
    /// La surveillance du dossier, armée avant sa lecture : aucun changement survenu après le
    /// début de la lecture n'est perdu.
    Surveillance { generation: u64, garde: Garde },
    /// La vue à plat de cette lecture peut se relire (voir `panneau::a_plat`).
    RelireAPlat { generation: u64 },
    /// Des changements du dossier, avec l'entrée relue de chaque nom ajouté, modifié ou renommé
    /// (absent : disparu ou caché de la liste depuis).
    Changements {
        generation: u64,
        changements: Vec<Changement>,
        lus: HashMap<OsString, Entree>,
    },
    /// Une réponse de la recherche de l'onglet, qui a sa propre génération.
    Trouvailles(Trouvailles),
    /// Des éléments de la recherche de ce numéro, relus sur le disque sous le nom qu'ils y ont.
    Relus {
        recherche: u64,
        partout: bool,
        relus: Vec<(OsString, Relu)>,
    },
    /// Il est temps que la recherche de ce numéro se relance (voir `panneau::resultats::fraicheur`).
    Relancer { recherche: u64 },
    /// Everything, lancé pour la recherche de ce numéro, répond, ou n'a pas répondu à temps ; `lance` : faux
    /// s'il n'a pas pu l'être.
    EverythingLance { recherche: u64, lance: bool },
    /// Les tailles des sous-dossiers, qui ont leur propre génération.
    Tailles(Tailles),
    /// Des éléments d'une page, tous d'un même disque, vérifiés pour la demande `numero`, chacun sous le nom
    /// de son entrée (voir `panneau::page`).
    Fiches {
        numero: u64,
        relus: Vec<(OsString, Relu)>,
    },
    /// Ce que dit la racine de dossiers d'une page, tous d'un même disque, pour la demande `numero` ; `None` :
    /// elle n'a pas pu se lire (voir `panneau::page::projets`).
    Projets {
        numero: u64,
        vus: Vec<(OsString, Option<Projet>)>,
    },
    /// Ce qu'un ouvrier de la corbeille numéro `numero` en dit (voir `panneau::corbeille`).
    Corbeille { numero: u64, quoi: DeLaCorbeille },
    /// Des éléments des Récents, tous d'un même disque, vérifiés pour la demande `numero`, chacun sous le nom
    /// de son entrée (voir `panneau::recents`).
    Recents {
        numero: u64,
        relus: Vec<(OsString, Relu)>,
    },
    /// Il est temps de redemander les éléments de la page dont le disque n'a pas répondu.
    RedemanderLesFiches,
    /// Il est peut-être temps que la page Jeux montre le dernier relevé (voir `panneau::page::jeux`).
    PrendreLeReleve,
    /// Il est temps que ce panneau redemande les tailles (voir `panneau::tailles`).
    MesurerLesDossiers { panneau: u64 },
}

impl Lecture {
    pub fn generation(&self) -> u64 {
        match self {
            Lecture::Emplacement { generation, .. }
            | Lecture::Lot { generation, .. }
            | Lecture::Fin { generation, .. }
            | Lecture::DepartAilleurs { generation, .. }
            | Lecture::FinAilleurs { generation, .. }
            | Lecture::HoteJoint { generation }
            | Lecture::PlaceAilleurs { generation, .. }
            | Lecture::Telephones { generation, .. }
            | Lecture::Docker { generation, .. }
            | Lecture::Surveillance { generation, .. }
            | Lecture::RelireAPlat { generation }
            | Lecture::Changements { generation, .. }
            | Lecture::Relus {
                recherche: generation,
                ..
            }
            | Lecture::Relancer {
                recherche: generation,
            }
            | Lecture::EverythingLance {
                recherche: generation,
                ..
            }
            | Lecture::MesurerLesDossiers {
                panneau: generation,
            }
            | Lecture::Fiches {
                numero: generation, ..
            }
            | Lecture::Projets {
                numero: generation, ..
            }
            | Lecture::Corbeille {
                numero: generation, ..
            }
            | Lecture::Recents {
                numero: generation, ..
            } => *generation,
            // Aucune : le panneau regarde s'il en a encore besoin.
            Lecture::RedemanderLesFiches | Lecture::PrendreLeReleve => 0,
            Lecture::Trouvailles(trouvailles) => trouvailles.generation(),
            Lecture::Tailles(tailles) => tailles.generation,
        }
    }
}

/// Une demande de lecture d'un dossier.
#[derive(Debug, Clone)]
pub struct DemandeLecture {
    pub chemin: PathBuf,
    pub voir_caches: bool,
    pub tri: Tri,
    pub generation: u64,
    /// Armer une surveillance avant la lecture ; sinon, celle du panneau reste (une relecture
    /// qu'elle a demandée, R252).
    pub surveiller: bool,
    /// Les fichiers du dossier et ceux de ses sous-dossiers, `limite` au plus.
    pub a_plat: bool,
    pub limite: usize,
    /// Tout rendre en un seul lot, à la fin : une liste déjà montrée attend la lecture entière.
    pub d_un_bloc: bool,
}

/// Lit un dossier sur un ouvrier : sa surveillance d'abord (si elle est demandée), puis des lots
/// triés, puis la fin.
/// `courante` est la génération en cours du demandeur : dès qu'elle n'est plus celle de la
/// demande, l'ouvrier n'envoie plus rien et s'arrête au lot suivant. Une surveillance armée pour
/// une demande déjà périmée s'arrête sur l'ouvrier, sans être remise ; remise, elle ne se tait
/// qu'au lâcher de sa [`Garde`] (R257), quelle que soit la génération. Une panique sur
/// l'ouvrier (liste de Windows, tri, rappel) rend quand même la fin, `ErreurListe::Interne`,
/// si elle n'était pas partie : sans elle, le panneau resterait en chargement (R313).
pub fn lire_dossier(demande: DemandeLecture, courante: Arc<AtomicU64>, retour: Retour<Lecture>) {
    let generation = demande.generation;
    let feu = exterieur::avec(|e| e.feu_vert(&demande.chemin));
    let ouvrier = {
        let retour = retour.clone();
        move || {
            if feu.is_some_and(|feu| !feu.attendre()) {
                return retour(Lecture::Fin {
                    generation,
                    resultat: Err(ErreurListe::NeRepondPas),
                    bilan: None,
                });
            }
            let chemin = demande.chemin.clone();
            let finie = AtomicBool::new(false);
            let lecture = catch_unwind(AssertUnwindSafe(|| {
                lire_et_surveiller(demande, &courante, &retour, &finie);
            }));
            if lecture.is_err() && !finie.load(Ordering::Relaxed) {
                signaler(format_args!(
                    "Lecture de {} : panique, la lecture s'arrête",
                    journal::dossier(&chemin)
                ));
                retour(Lecture::Fin {
                    generation,
                    resultat: Err(ErreurListe::Interne),
                    bilan: None,
                });
            }
        }
    };
    if let Err(e) = lancer("recif-lecture", ouvrier) {
        retour(Lecture::Fin {
            generation,
            resultat: Err(erreur_de_lancement(&e)),
            bilan: None,
        });
    }
}

/// Le travail de l'ouvrier de [`lire_dossier`] ; `finie` passe à vrai quand la fin part.
fn lire_et_surveiller(
    demande: DemandeLecture,
    courante: &Arc<AtomicU64>,
    retour: &Retour<Lecture>,
    finie: &AtomicBool,
) {
    let debut = Instant::now();
    let surveillance = demande
        .surveiller
        .then(|| armer_surveillance(&demande, courante, retour));
    let armee = debut.elapsed();
    let chemin = &demande.chemin;
    // Pour le journal détaillé : quand le premier lot part.
    let premier_lot = OnceLock::new();
    let retour_mesure = |lecture: Lecture| {
        match lecture {
            Lecture::Lot { .. } => {
                premier_lot.get_or_init(|| debut.elapsed());
            }
            Lecture::Fin { .. } => finie.store(true, Ordering::Relaxed),
            _ => {}
        }
        retour(lecture);
    };
    // Un partage déjà muet : sa liste attendrait autant que sa surveillance, pour le même silence.
    let lu = match &surveillance {
        Some(Err(e)) if dit_muet(e) => finir(
            &demande,
            courante,
            &retour_mesure,
            Err(ErreurListe::NeRepondPas),
        ),
        _ => lire(&demande, courante, &retour_mesure),
    };
    if journal::detaille() {
        noter_la_lecture(
            chemin,
            surveillance.as_ref(),
            armee,
            premier_lot.get(),
            debut,
        );
    }
    // Un dossier illisible n'a pas de surveillance, et sa lecture dit pourquoi ; un dossier lu
    // sans surveillance ne suivra pas ses changements : c'est un incident.
    if let (Some(Err(e)), true) = (surveillance, lu) {
        signaler(format_args!(
            "{} ne sera pas surveillé : {e}",
            journal::dossier(chemin)
        ));
    }
}

/// Le détail d'une lecture au journal : ce que la surveillance (et son inscription aux annonces
/// du volume) a pris avant la lecture, puis l'arrivée de la liste. `surveillance` : `None` pour
/// une relecture sous la surveillance en place.
fn noter_la_lecture(
    chemin: &Path,
    surveillance: Option<&io::Result<Duration>>,
    armee: Duration,
    premier_lot: Option<&Duration>,
    debut: Instant,
) {
    let ms = |d: Duration| format!("{} ms", journal::decimale(d.as_secs_f64() * 1000.0, 2));
    let armement = match surveillance {
        Some(Ok(d)) => format!(
            "surveillance armée en {} (dont inscription {})",
            ms(armee),
            ms(*d)
        ),
        Some(Err(_)) => format!("surveillance armée en {} (sans surveillance)", ms(armee)),
        None => "surveillance gardée".to_owned(),
    };
    let premier = premier_lot.map_or_else(|| "aucun".to_owned(), |d| ms(*d));
    journal::debug(format_args!(
        "Lecture de {} : {armement}, premier lot après {premier}, liste complète après {}",
        journal::dossier(chemin),
        ms(debut.elapsed()),
    ));
}

/// Rend vrai si le dossier a été lu jusqu'au bout pour la génération en cours.
fn lire(
    demande: &DemandeLecture,
    courante: &AtomicU64,
    retour: &(dyn Fn(Lecture) + Send + Sync),
) -> bool {
    let (chemin, generation) = (&demande.chemin, demande.generation);
    let a_jour = || courante.load(Ordering::Relaxed) == generation;
    // Un chemin tapé (`e:\visuels`, `PETITR~1`) s'affiche comme le disque l'écrit.
    match vraie_casse(chemin) {
        Ok(vrai) if vrai.as_os_str() != chemin.as_os_str() && a_jour() => {
            retour(Lecture::Emplacement {
                generation,
                chemin: vrai,
            });
        }
        Err(e) if dit_muet(&e) => {
            return finir(demande, courante, retour, Err(ErreurListe::NeRepondPas));
        }
        _ => {}
    }
    let envoi = Envoi::nouveau(demande, retour, &a_jour);
    let lu = if demande.a_plat {
        lire_a_plat(demande, &a_jour, &envoi).map(Some)
    } else {
        lister(chemin, demande.voir_caches, LOT, &mut |lot| {
            // Périmé (dossier quitté, onglet fermé) : la lecture s'arrête au lot suivant.
            if !a_jour() {
                return ControlFlow::Break(());
            }
            envoi.ajouter(lot);
            ControlFlow::Continue(())
        })
        .map(|()| None)
    };
    if a_jour() {
        envoi.tout_envoyer();
    }
    finir(demande, courante, retour, lu)
}

/// Envoie la fin de la lecture, si elle est encore attendue ; vrai si le dossier a été lu jusqu'au bout.
fn finir(
    demande: &DemandeLecture,
    courante: &AtomicU64,
    retour: &(dyn Fn(Lecture) + Send + Sync),
    lu: Result<Option<BilanAPlat>, ErreurListe>,
) -> bool {
    let generation = demande.generation;
    if courante.load(Ordering::Relaxed) != generation {
        return false;
    }
    let (resultat, bilan) = match lu {
        Ok(bilan) => (Ok(()), bilan),
        Err(e) => (Err(e), None),
    };
    let lu = resultat.is_ok();
    retour(Lecture::Fin {
        generation,
        resultat,
        bilan,
    });
    lu
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{self, RecvTimeoutError};

    use crate::ouvriers::nouvelle_generation;

    /// Contre un blocage seulement.
    const GARDE_FOU: Duration = Duration::from_secs(30);

    #[test]
    fn une_lecture_qui_panique_rend_sa_fin() {
        let dossier = tempfile::tempdir().unwrap();
        std::fs::write(dossier.path().join("a.txt"), "a").unwrap();
        let (envoi, recues) = mpsc::channel();
        // Le rappel panique au premier lot, au milieu de la lecture.
        let retour: Retour<Lecture> = Arc::new(move |lecture: Lecture| {
            assert!(
                !matches!(lecture, Lecture::Lot { .. }),
                "panique voulue au premier lot"
            );
            let _ = envoi.send(lecture);
        });
        let generation = nouvelle_generation();
        let demande = DemandeLecture {
            chemin: dossier.path().to_path_buf(),
            voir_caches: false,
            tri: Tri::default(),
            generation,
            surveiller: false,
            a_plat: false,
            limite: 0,
            d_un_bloc: false,
        };
        lire_dossier(demande, Arc::new(AtomicU64::new(generation)), retour);
        let fin = loop {
            match recues.recv_timeout(GARDE_FOU).expect("la fin arrive") {
                // Le dossier temporaire peut s'écrire autrement sur le disque (nom court).
                Lecture::Emplacement { .. } => {}
                autre => break autre,
            }
        };
        assert!(
            matches!(
                fin,
                Lecture::Fin { generation: g, resultat: Err(ErreurListe::Interne), .. } if g == generation
            ),
            "{fin:?}"
        );
        // L'ouvrier fini lâche le rappel : rien d'autre n'est venu, pas même une seconde fin.
        assert!(matches!(
            recues.recv_timeout(GARDE_FOU),
            Err(RecvTimeoutError::Disconnected)
        ));
    }
}
