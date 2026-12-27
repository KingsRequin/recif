//! Le journal de Récif : `%APPDATA%\Recif\recif.log` (`recif-essai.log` pour l'essai de
//! fluidité, qui tourne en même temps que l'instance installée), qui tourne à 1 Mo (trois
//! fichiers gardés : `recif.log`, `.1` et `.2`). Niveau `info`, ou `debug` avec
//! `RECIF_LOG=debug`. Une instance d'un autre nom a le sien (`vie::nom`).
//!
//! Un fil à lui écrit le fichier. Écrire une ligne ne fait qu'envoyer un message : aucune
//! entrée-sortie sur le fil appelant, qui peut être le fil de l'interface ou une procédure de
//! fenêtre (crochet CBT, écouteur des volumes, barre de titre). Rien ici ne dépend de Slint.
//! Seule une panique écrit elle-même, si le fil du journal ne répond pas : elle doit être sur
//! le disque avant que son fil ne remonte, et le processus peut s'arrêter juste après (une
//! panique du fil de l'interface, ou d'une procédure de fenêtre).

use std::fmt::Display;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::thread::{self, ThreadId};
use std::time::Duration;

use recif_core::sans_nom;
use recif_sys::temps::{HeureLocale, heure_locale};

/// Le niveau d'une ligne.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Niveau {
    Debug,
    Info,
    Avertissement,
    Erreur,
}

impl Niveau {
    fn etiquette(self) -> &'static str {
        match self {
            Niveau::Debug => "DEBUG ",
            Niveau::Info => "INFO  ",
            Niveau::Avertissement => "AVERT ",
            Niveau::Erreur => "ERREUR",
        }
    }
}

/// Le niveau demandé par la valeur de `RECIF_LOG` : `debug` (sans casse) donne le détail, tout
/// le reste `info`.
pub fn niveau_demande(valeur: Option<&str>) -> Niveau {
    match valeur {
        Some(v) if v.eq_ignore_ascii_case("debug") => Niveau::Debug,
        _ => Niveau::Info,
    }
}

/// Au-delà, le journal tourne.
const TAILLE_MAX: u64 = 1024 * 1024;
/// Les fichiers gardés : le journal et ses deux prédécesseurs.
const FICHIERS: usize = 3;
/// Le temps laissé au fil du journal pour écrire ce qu'il a reçu, avant l'arrêt.
const ATTENTE_VIDAGE: Duration = Duration::from_secs(2);

enum Message {
    Ligne(String),
    /// Répond quand tout ce qui précède est écrit.
    Vider(Sender<()>),
}

struct Journal {
    envoi: Sender<Message>,
    niveau: Niveau,
    chemin: PathBuf,
    fil: ThreadId,
}

static JOURNAL: OnceLock<Journal> = OnceLock::new();

/// Tant qu'elle vit, le journal reçoit ; son `Drop` attend que tout soit écrit.
pub struct Garde(());

impl Drop for Garde {
    fn drop(&mut self) {
        vider();
    }
}

/// Démarre le journal dans `chemin`, au niveau `niveau` : une fois pour tout le processus.
/// Sans journal (avant, ou s'il n'a pas pu démarrer), les lignes vont sur la sortie d'erreur.
pub fn demarrer(chemin: PathBuf, niveau: Niveau) -> io::Result<Garde> {
    let (envoi, reception) = mpsc::channel::<Message>();
    let fil = {
        let chemin = chemin.clone();
        thread::Builder::new()
            .name("recif-journal".into())
            .spawn(move || {
                let mut fichier = Fichier::new(chemin, TAILLE_MAX);
                // Le fichier reste ouvert le temps d'une salve de lignes, puis se ferme : une
                // rotation faite par un autre lancement est suivie à la salve suivante.
                while let Ok(premier) = reception.recv() {
                    let mut message = Some(premier);
                    while let Some(m) = message.take() {
                        match m {
                            Message::Ligne(ligne) => fichier.ecrire(&ligne),
                            Message::Vider(fait) => {
                                fichier.fermer();
                                let _ = fait.send(());
                            }
                        }
                        message = reception.try_recv().ok();
                    }
                    fichier.fermer();
                }
            })?
    };
    let journal = Journal {
        envoi,
        niveau,
        chemin,
        fil: fil.thread().id(),
    };
    JOURNAL
        .set(journal)
        .map_err(|_| io::Error::other("le journal est déjà démarré"))?;
    Ok(Garde(()))
}

/// Écrit `texte` au niveau `niveau`, s'il n'est pas sous celui du journal.
pub fn ecrire(niveau: Niveau, texte: impl Display) {
    #[cfg(test)]
    essai::retenir(&texte);
    match JOURNAL.get() {
        Some(journal) if niveau >= journal.niveau => {
            let _ = journal.envoi.send(Message::Ligne(ligne(
                heure_locale(),
                niveau,
                &texte.to_string(),
            )));
        }
        Some(_) => {}
        None => eprintln!("{texte}"),
    }
}

/// Ce que les essais du processus ont écrit, quel que soit le fil : chacun y cherche ses lignes par un texte
/// qui lui est propre.
#[cfg(test)]
pub mod essai {
    use std::fmt::Display;
    use std::sync::{Mutex, PoisonError};
    use std::thread::{self, ThreadId};

    static LIGNES: Mutex<Vec<(ThreadId, String)>> = Mutex::new(Vec::new());

    pub(super) fn retenir(texte: &impl Display) {
        let mut lignes = LIGNES.lock().unwrap_or_else(PoisonError::into_inner);
        lignes.push((thread::current().id(), texte.to_string()));
    }

    /// Celles qui contiennent `quoi`.
    pub fn lignes_avec(quoi: &str) -> Vec<String> {
        let lignes = LIGNES.lock().unwrap_or_else(PoisonError::into_inner);
        let siennes = lignes.iter().filter(|(_, ligne)| ligne.contains(quoi));
        siennes.map(|(_, ligne)| ligne.clone()).collect()
    }

    /// Combien de celles qu'a écrites ce fil contiennent `quoi` : pour un texte que d'autres essais écrivent aussi.
    pub fn combien_ici(quoi: &str) -> usize {
        let ici = thread::current().id();
        let lignes = LIGNES.lock().unwrap_or_else(PoisonError::into_inner);
        let siennes = lignes
            .iter()
            .filter(|(fil, ligne)| *fil == ici && ligne.contains(quoi));
        siennes.count()
    }
}

/// Vrai dans le rendu hors écran seulement.
static NOMS: AtomicBool = AtomicBool::new(false);

/// Le rendu hors écran ne montre que des éléments inventés : son journal les nomme.
pub fn nommer_les_elements() {
    NOMS.store(true, Ordering::Relaxed);
}

/// Un dossier tel que le journal le dit : sans son nom (voir [`sans_nom`]).
pub fn dossier(chemin: &Path) -> String {
    match NOMS.load(Ordering::Relaxed) {
        true => chemin.display().to_string(),
        false => sans_nom::dossier(chemin),
    }
}

/// Un élément tel que le journal le dit : son disque, et l'extension d'un fichier ; son seul nom dans le rendu.
pub fn element(chemin: &Path, est_dossier: bool) -> String {
    if NOMS.load(Ordering::Relaxed) {
        let nom = chemin.file_name().unwrap_or(chemin.as_os_str());
        return nom.to_string_lossy().into_owned();
    }
    match est_dossier {
        true => sans_nom::dossier(chemin),
        false => sans_nom::fichier(chemin),
    }
}

/// Vrai si une ligne `debug` serait écrite : pour ne pas préparer un détail pour rien. Toujours dans un essai, qui
/// les lit toutes.
pub fn detaille() -> bool {
    cfg!(test) || JOURNAL.get().is_some_and(|j| j.niveau <= Niveau::Debug)
}

pub fn debug(texte: impl Display) {
    ecrire(Niveau::Debug, texte);
}

pub fn info(texte: impl Display) {
    ecrire(Niveau::Info, texte);
}

pub fn avertissement(texte: impl Display) {
    ecrire(Niveau::Avertissement, texte);
}

pub fn erreur(texte: impl Display) {
    ecrire(Niveau::Erreur, texte);
}

/// Un nombre à `chiffres` décimales, à la française (« 12,7 »).
pub fn decimale(x: f64, chiffres: usize) -> String {
    format!("{x:.chiffres$}").replace('.', ",")
}

/// Des octets en mégaoctets, à une décimale ; « illisible » sans valeur.
pub fn mo(octets: Option<u64>) -> String {
    octets.map_or_else(
        || "illisible".to_owned(),
        |o| format!("{} Mo", decimale(o as f64 / (1024.0 * 1024.0), 1)),
    )
}

/// Attend (au plus [`ATTENTE_VIDAGE`]) que le fil du journal ait écrit tout ce qu'il a reçu ;
/// faux s'il n'a pas répondu à temps.
fn vider() -> bool {
    let Some(journal) = JOURNAL.get() else {
        return true;
    };
    let (fait, attente) = mpsc::channel();
    journal.envoi.send(Message::Vider(fait)).is_ok() && attente.recv_timeout(ATTENTE_VIDAGE).is_ok()
}

/// Note chaque panique, message et emplacement, avant qu'elle ne remonte son fil (R313) : celle
/// qu'un `catch_unwind` rattrape comme celle qui arrête le processus. Le crochet d'avant (la
/// sortie d'erreur) suit.
pub fn noter_les_paniques() {
    let precedent = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let charge = info.payload();
        let message = charge
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| charge.downcast_ref::<String>().map(String::as_str))
            .unwrap_or("panique sans message");
        let lieu = info.location().map_or_else(String::new, |l| {
            format!(" ({}:{}:{})", l.file(), l.line(), l.column())
        });
        let fil = thread::current();
        let texte = format!(
            "panique sur le fil {} : {message}{lieu}",
            fil.name().unwrap_or("sans nom")
        );
        noter_sur_le_disque(&texte);
        precedent(info);
    }));
}

/// Une panique, ou la fin forcée d'un essai : la ligne doit être sur le disque avant un éventuel arrêt. Le fil du journal
/// l'écrit et le confirme ; s'il ne répond pas, ou si c'est lui qui panique, elle s'écrit ici.
pub fn noter_sur_le_disque(texte: &str) {
    let Some(journal) = JOURNAL.get() else {
        eprintln!("{texte}");
        return;
    };
    let ligne = ligne(heure_locale(), Niveau::Erreur, texte);
    let par_le_fil = thread::current().id() != journal.fil
        && journal.envoi.send(Message::Ligne(ligne.clone())).is_ok()
        && vider();
    if !par_le_fil {
        let _ = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&journal.chemin)
            .and_then(|mut f| f.write_all(ligne.as_bytes()));
    }
}

/// `2026-12-16 14:03:12,345 INFO   texte`, fin de ligne comprise.
fn ligne(h: HeureLocale, niveau: Niveau, texte: &str) -> String {
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02},{:03} {} {texte}\n",
        h.annee,
        h.mois,
        h.jour,
        h.heure,
        h.minute,
        h.seconde,
        h.milli,
        niveau.etiquette()
    )
}

/// Le fichier du journal, sur le fil du journal : il tourne quand une ligne le ferait
/// dépasser sa taille.
struct Fichier {
    chemin: PathBuf,
    taille_max: u64,
    fichier: Option<File>,
    taille: u64,
}

impl Fichier {
    fn new(chemin: PathBuf, taille_max: u64) -> Self {
        Self {
            chemin,
            taille_max,
            fichier: None,
            taille: 0,
        }
    }

    /// Écrit `ligne` ; un échec va sur la sortie d'erreur (le journal n'a pas d'autre recours)
    /// et la ligne suivante réessaie d'ouvrir le fichier.
    fn ecrire(&mut self, ligne: &str) {
        if let Err(e) = self.essayer(ligne) {
            self.fichier = None;
            eprintln!(
                "journal {} : {e} ; ligne perdue : {ligne}",
                self.chemin.display()
            );
        }
    }

    fn essayer(&mut self, ligne: &str) -> io::Result<()> {
        if self.fichier.is_none() {
            self.ouvrir()?;
        }
        let longueur = ligne.len() as u64;
        if self.taille > 0 && self.taille + longueur > self.taille_max {
            self.fichier = None;
            tourner(&self.chemin);
            self.ouvrir()?;
        }
        if let Some(fichier) = self.fichier.as_mut() {
            fichier.write_all(ligne.as_bytes())?;
            self.taille += longueur;
        }
        Ok(())
    }

    fn fermer(&mut self) {
        self.fichier = None;
    }

    fn ouvrir(&mut self) -> io::Result<()> {
        if let Some(dossier) = self.chemin.parent() {
            fs::create_dir_all(dossier)?;
        }
        let fichier = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.chemin)?;
        self.taille = fichier.metadata()?.len();
        self.fichier = Some(fichier);
        Ok(())
    }
}

/// `recif.log.<n>` à côté de `chemin`.
fn numerote(chemin: &Path, n: usize) -> PathBuf {
    let mut nom = chemin.as_os_str().to_owned();
    nom.push(format!(".{n}"));
    PathBuf::from(nom)
}

/// Décale les fichiers : le plus ancien part, `recif.log` devient `recif.log.1`.
fn tourner(chemin: &Path) {
    let _ = fs::remove_file(numerote(chemin, FICHIERS - 1));
    for n in (1..FICHIERS - 1).rev() {
        let _ = fs::rename(numerote(chemin, n), numerote(chemin, n + 1));
    }
    let _ = fs::rename(chemin, numerote(chemin, 1));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chiffres_du_journal_a_la_francaise() {
        assert_eq!(decimale(23.04, 1), "23,0");
        assert_eq!(decimale(0.046, 2), "0,05");
        assert_eq!(mo(Some(41 * 1024 * 1024 + 300 * 1024)), "41,3 Mo");
        assert_eq!(mo(None), "illisible");
    }

    #[test]
    fn niveau_info_sauf_recif_log_debug() {
        assert_eq!(niveau_demande(None), Niveau::Info);
        assert_eq!(niveau_demande(Some("info")), Niveau::Info);
        assert_eq!(niveau_demande(Some("debug")), Niveau::Debug);
        assert_eq!(niveau_demande(Some("DEBUG")), Niveau::Debug);
        assert_eq!(niveau_demande(Some("bavard")), Niveau::Info);
    }

    #[test]
    fn ligne_horodatee_a_la_milliseconde() {
        let heure = HeureLocale {
            annee: 2026,
            mois: 12,
            jour: 6,
            heure: 9,
            minute: 5,
            seconde: 3,
            milli: 42,
        };
        assert_eq!(
            ligne(heure, Niveau::Info, "Récif démarre"),
            "2026-12-06 09:05:03,042 INFO   Récif démarre\n"
        );
        assert_eq!(
            ligne(heure, Niveau::Erreur, "x"),
            "2026-12-06 09:05:03,042 ERREUR x\n"
        );
    }

    fn lire(chemin: &Path) -> String {
        fs::read_to_string(chemin).unwrap_or_default()
    }

    #[test]
    fn rotation_garde_trois_fichiers() {
        let dossier = tempfile::tempdir().unwrap();
        let chemin = dossier.path().join("recif.log");
        let mut fichier = Fichier::new(chemin.clone(), 20);
        // Chaque ligne fait 10 octets : deux par fichier.
        for i in 0..7 {
            fichier.ecrire(&format!("ligne {i}..\n"));
        }
        drop(fichier);
        assert_eq!(lire(&chemin), "ligne 6..\n");
        assert_eq!(
            lire(&dossier.path().join("recif.log.1")),
            "ligne 4..\nligne 5..\n"
        );
        assert_eq!(
            lire(&dossier.path().join("recif.log.2")),
            "ligne 2..\nligne 3..\n"
        );
        assert!(!dossier.path().join("recif.log.3").exists());
    }

    #[test]
    fn un_journal_existant_continue_a_sa_taille() {
        let dossier = tempfile::tempdir().unwrap();
        let chemin = dossier.path().join("recif.log");
        fs::write(&chemin, "ancienne.\n").unwrap();
        let mut fichier = Fichier::new(chemin.clone(), 20);
        fichier.ecrire("ligne 1..\n");
        fichier.ecrire("ligne 2..\n");
        drop(fichier);
        assert_eq!(lire(&chemin), "ligne 2..\n");
        assert_eq!(
            lire(&dossier.path().join("recif.log.1")),
            "ancienne.\nligne 1..\n"
        );
    }
}
