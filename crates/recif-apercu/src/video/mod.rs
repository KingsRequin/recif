//! Le lecteur de vidéo et de son : libmpv, chargée à la demande (R274) dans un processus à part, qui
//! se tue pour tout rendre (R437). Récif tient un [`Poste`] (`poste.rs`) ; au bout de ses tubes
//! (`echange.rs`), `service.rs` tient les [`Lecteur`] : une instance de mpv chacun, avec la fenêtre
//! où elle dessine, ou de son seul (R276).
//!
//! Chaque fichier donné à lire porte un numéro, et chaque événement le rend (R428) : ce que mpv dit
//! encore d'un fichier quitté ne passe jamais pour une nouvelle du suivant.
//!
//! L'API de mpv est dans `ffi.rs`, ses options dans `options.rs`, ce que veulent dire ses événements
//! dans `suivi.rs`, la fenêtre où il dessine se tâte dans `pouls.rs`.

mod echange;
mod ffi;
mod options;
mod poste;
mod pouls;
mod service;
mod suivi;

use std::ffi::c_int;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

pub use echange::Nouvelle;
pub use poste::{ARGUMENT, Poste, Postes, SANS_SON};
pub use service::servir;

use crate::Echec;
use ffi::{FILE_PLEINE, Instance};
use options::{options_de_depart, sans_son};
use suivi::{Signal, Suivi};

/// Le temps laissé à mpv pour rendre une place dans sa file.
const PLACE: Duration = Duration::from_millis(2);

/// La DLL de mpv, à côté de l'exe : les 12 premiers chiffres de l'empreinte de celle que Récif distribue, la même que dans
/// `scripts/lecteur-mpv.ps1`. Récif charge ce nom sans comparer le fichier à son empreinte : sa licence laisse l'utilisateur
/// la remplacer (R3009).
const NOM_DE_LA_DLL: &str = "libmpv-3d69287d6484.dll";

/// Ce que lit une instance de mpv.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModeLecture {
    /// Dans une fenêtre enfant.
    Video,
    /// Sans aucune sortie vidéo.
    Son,
}

/// Ce que le lecteur annonce du fichier demandé.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EvenementLecteur {
    /// Le fichier est ouvert.
    Pret,
    /// Sa lecture est partie : une vidéo montre son image.
    PremiereImage,
    Position {
        secondes: f64,
        /// 0 si elle n'est pas connue.
        duree: f64,
    },
    EnPause(bool),
    /// Le bout du fichier ; la dernière image reste.
    Fin,
    /// Le fichier ne se lit pas.
    Erreur,
    /// Le fichier est sain, mais n'a rien pour ce mode : une vidéo sans image (une pochette n'en est
    /// pas une), un son sans piste son.
    RienALire,
    /// La DLL de mpv, ou `vulkan-1.dll` dont elle dépend, n'est pas là.
    Absent,
    /// Plus aucune instance de ce mode ne vit : ce qu'elle portait peut se détruire (R295). Dit par
    /// Récif, jamais par le processus.
    Libere(ModeLecture),
}

/// La DLL à charger : celle que `RECIF_MPV` nomme, sinon celle posée à côté de l'exe.
pub fn chemin_de_la_dll() -> PathBuf {
    match std::env::var_os("RECIF_MPV") {
        Some(chemin) if !chemin.is_empty() => chemin.into(),
        // Sans chemin de l'exe, un nom seul : `demarrer` le refuse, faute d'être absolu.
        _ => std::env::current_exe()
            .unwrap_or_default()
            .with_file_name(NOM_DE_LA_DLL),
    }
}

/// Ce que le fil des événements partage avec les ordres.
struct Partage {
    instance: Instance,
    dire: Dire,
    /// Le chargement demandé en dernier ; 0 après un arrêt.
    voulu: AtomicU64,
    mode: ModeLecture,
    /// Le lecteur se lâche : le fil des événements finit.
    fini: AtomicBool,
}

impl Partage {
    fn dit(&self, chargement: u64, evenement: EvenementLecteur) {
        (self.dire)(Nouvelle::Dit {
            chargement,
            evenement,
        });
    }

    /// Pourquoi `signal` dit une erreur.
    fn cause(&self, signal: Signal) -> String {
        match signal {
            Signal::Refuse { erreur, .. }
            | Signal::Fini {
                rate: Some(erreur), ..
            } => format!("fichier non lu ({})", self.instance.dire_l_erreur(erreur)),
            _ => "mpv s'est arrêté de lui-même".into(),
        }
    }
}

/// Reçoit les nouvelles d'un lecteur.
type Dire = Box<dyn Fn(Nouvelle) + Send + Sync>;

/// Une instance de mpv. Son `Drop` attend la fin de mpv, sans limite si un fichier est coincé sur un
/// partage absent.
struct Lecteur {
    /// Pris par le `Drop` seulement.
    partage: Option<Arc<Partage>>,
    fil: Option<JoinHandle<()>>,
}

impl Lecteur {
    /// Charge `dll` (chemin absolu) à la première fois, puis crée une instance qui dessine dans la
    /// fenêtre `wid`, ou de son seul ; `muet`, elle ne fera jamais rien entendre. `dire` est appelé
    /// sur un fil à elle, et ne doit pas y lâcher le lecteur.
    fn demarrer(
        dll: &Path,
        wid: Option<isize>,
        fond: &str,
        cache: Option<&Path>,
        muet: bool,
        dire: Dire,
    ) -> Result<Lecteur, Refus> {
        let instance =
            Instance::demarrer(dll, &options_de_depart(wid, fond, cache, sans_son(muet)))?;
        let partage = Arc::new(Partage {
            instance,
            dire,
            voulu: AtomicU64::new(0),
            mode: if wid.is_some() {
                ModeLecture::Video
            } else {
                ModeLecture::Son
            },
            fini: AtomicBool::new(false),
        });
        let fil = {
            let partage = Arc::clone(&partage);
            thread::Builder::new()
                .name("recif-mpv-evenements".into())
                .spawn(move || ecouter(&partage))
                .map_err(|e| Refus::illisible(format!("aucun fil pour écouter mpv ({e})")))?
        };
        Ok(Lecteur {
            partage: Some(partage),
            fil: Some(fil),
        })
    }

    /// Lit `chemin` depuis le début, muet, à la place de ce qui se lisait. `chargement` le désigne
    /// dans les événements : un numéro neuf, jamais 0. Un son garde sa piste, muette : sans elle, mpv
    /// n'aurait rien à lire.
    fn charger(&self, chemin: &Path, chargement: u64) {
        self.partage().voulu.store(chargement, Ordering::Release);
        self.regler("mute", "yes");
        self.regler(
            "aid",
            match self.partage().mode {
                ModeLecture::Video => "no",
                ModeLecture::Son => "auto",
            },
        );
        // Un chemin absolu ne passe jamais pour une adresse ; mpv veut de l'Unicode valide.
        let demande = match chemin.to_str() {
            Some(chemin) if Path::new(chemin).is_absolute() => {
                self.commander(chargement, &["loadfile", chemin, "replace"])
            }
            _ => {
                self.noter("un chemin que mpv ne lit pas (relatif, ou hors d'Unicode)".into());
                false
            }
        };
        if !demande {
            self.partage().dit(chargement, EvenementLecteur::Erreur);
        }
        // Le fichier d'avant a pu laisser la pause, à la main ou en arrivant au bout.
        self.pause(false);
    }

    fn pause(&self, oui: bool) {
        self.regler("pause", oui_ou_non(oui));
    }

    /// Va à `secondes` du début.
    fn chercher(&self, secondes: f64) {
        if secondes.is_finite() {
            let secondes = secondes.max(0.0).to_string();
            self.commander(0, &["seek", &secondes, "absolute+exact"]);
        }
    }

    /// Fait entendre le fichier, ou le rend muet (R275).
    fn son(&self, oui: bool) {
        if oui {
            self.regler("aid", "auto");
            self.regler("mute", "no");
        } else {
            self.regler("mute", "yes");
            // Un son sans sa piste s'arrêterait.
            if self.partage().mode == ModeLecture::Video {
                self.regler("aid", "no");
            }
        }
    }

    /// Arrête la lecture et lâche le fichier ; plus aucun événement n'en vient.
    fn arreter(&self) {
        self.partage().voulu.store(0, Ordering::Release);
        self.commander(0, &["stop"]);
    }

    fn partage(&self) -> &Partage {
        self.partage.as_ref().expect("pris par le Drop seulement")
    }

    /// Donne la commande `mots` à mpv ; faux s'il la refuse.
    fn commander(&self, reponse_a: u64, mots: &[&str]) -> bool {
        let instance = &self.partage().instance;
        self.donner(mots[0], || instance.commander(reponse_a, mots))
    }

    fn regler(&self, nom: &str, valeur: &str) {
        let instance = &self.partage().instance;
        self.donner(nom, || instance.regler(nom, valeur));
    }

    fn donner(&self, nom: &str, ordre: impl FnMut() -> Result<(), c_int>) -> bool {
        let donne = insister(ordre, || thread::sleep(PLACE));
        if let Err(code) = donne {
            let cause = self.partage().instance.dire_l_erreur(code);
            self.noter(format!("mpv refuse l'ordre {nom} ({cause})"));
        }
        donne.is_ok()
    }

    fn noter(&self, note: String) {
        (self.partage().dire)(Nouvelle::Note(note));
    }
}

impl Drop for Lecteur {
    fn drop(&mut self) {
        if let Some(partage) = &self.partage {
            partage.voulu.store(0, Ordering::Release);
            partage.fini.store(true, Ordering::Release);
            partage.instance.reveiller();
        }
        if let Some(fil) = self.fil.take() {
            let _ = fil.join();
        }
        // Le fil fini, c'est la dernière référence : `mpv_terminate_destroy` se fait ici.
        self.partage.take();
    }
}

/// Pourquoi mpv ne démarre pas : ce que l'aperçu en dit, et la cause pour le journal, sans nom de
/// fichier.
#[derive(Debug, PartialEq)]
struct Refus {
    echec: Echec,
    cause: String,
}

impl Refus {
    fn absent(cause: impl Into<String>) -> Self {
        let (echec, cause) = (Echec::Absent, cause.into());
        Self { echec, cause }
    }

    fn illisible(cause: impl Into<String>) -> Self {
        let (echec, cause) = (Echec::Illisible, cause.into());
        Self { echec, cause }
    }
}

/// Fait `ordre`, en recommençant après `attendre` tant que mpv n'a pas la place de le prendre : un bon
/// fichier n'y est pour rien. Si mpv ne rend plus jamais de place, Récif tue ce processus.
fn insister(
    mut ordre: impl FnMut() -> Result<(), c_int>,
    mut attendre: impl FnMut(),
) -> Result<(), c_int> {
    loop {
        match ordre() {
            Err(FILE_PLEINE) => attendre(),
            fini => return fini,
        }
    }
}

fn oui_ou_non(oui: bool) -> &'static str {
    if oui { "yes" } else { "no" }
}

/// Le fil des événements, jusqu'au lâcher du lecteur ou à l'arrêt de mpv.
fn ecouter(partage: &Partage) {
    let mut suivi = Suivi::default();
    let mut observe = None;
    while !partage.fini.load(Ordering::Acquire) {
        let Some(signal) = partage.instance.attendre(partage.mode) else {
            continue;
        };
        let voulu = partage.voulu.load(Ordering::Acquire);
        for evenement in suivi.recevoir(signal, voulu) {
            if evenement == EvenementLecteur::Erreur {
                (partage.dire)(Nouvelle::Note(partage.cause(signal)));
            }
            partage.dit(voulu, evenement);
        }
        match signal {
            // Chaque fichier a ses propres observations : une valeur de celui d'avant, encore en
            // route, porte l'ancien numéro.
            Signal::Debut { .. } => {
                if let Some(avant) = observe.take() {
                    partage.instance.ne_plus_observer(avant);
                }
                observe = suivi.en_cours();
                if let Some(chargement) = observe {
                    partage.instance.observer(chargement);
                    (partage.dire)(Nouvelle::Commence {
                        mode: partage.mode,
                        chargement,
                    });
                }
            }
            Signal::Arret => break,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
