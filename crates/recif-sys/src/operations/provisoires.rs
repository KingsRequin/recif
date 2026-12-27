//! Les dossiers provisoires où une archive s'écrit, à côté de son arrivée (R1706) : cachés, marqués, et notés avant d'exister, pour
//! que le Récif suivant efface celui d'un Récif tué. Un dossier ne s'efface que si son nom et sa marque sont ceux qu'on a notés ;
//! au moindre doute, il reste.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::hash::{BuildHasher, RandomState};
use std::io::{self, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use recif_core::chemin::{chemin_exact, memes_composants};
use recif_core::entree::attr;
pub use recif_core::extraction::est_un_provisoire;
use recif_core::extraction::{DEBUT_D_UN_PROVISOIRE, TAILLE_D_UNE_MARQUE, est_une_marque};
use recif_core::noms::Distincts;
use recif_core::session::CheminRetenu;
use recif_core::stockage::{ecrire_json, lire_octets, mettre_de_cote};
use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION};
use windows::Win32::Storage::FileSystem::{
    DELETE, FILE_FLAG_DELETE_ON_CLOSE, FILE_GENERIC_WRITE, GetDiskFreeSpaceExW, MOVE_FILE_FLAGS,
    MoveFileExW,
};
use windows::core::{HSTRING, PCWSTR};

pub use self::patience::{Attente, Patience};
use super::Annulation;
use crate::attributs;
use crate::disques::SansReveil;
use crate::erreurs::erreur_io;
use crate::incidents::signaler;
use crate::liste::vers_wide;

/// Le fichier qui porte la marque.
const MARQUEUR: &str = "marque";
/// Le dossier, vide au départ, où l'archive s'écrit.
const CONTENU: &str = "contenu";

/// Un antivirus tient un moment ce qui vient de s'écrire.
const ESSAIS: usize = 40;
const ENTRE_DEUX_ESSAIS: Duration = Duration::from_millis(50);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Note {
    arrivee: CheminRetenu,
    marque: String,
}

impl Note {
    /// Un fichier retouché à la main ne désigne rien d'autre qu'un provisoire. À prendre à la lettre ([`chemin_exact`]).
    fn chemin(&self) -> Option<PathBuf> {
        let arrivee = PathBuf::from(&self.arrivee);
        (arrivee.is_absolute() && est_une_marque(&self.marque))
            .then(|| chemin_exact(&arrivee).join(format!("{DEBUT_D_UN_PROVISOIRE}{}", self.marque)))
    }
}

/// Les provisoires de ce Récif, et ceux qu'un autre a laissés. Le fichier n'existe que s'il y en a ; un seul processus l'ouvre.
#[derive(Debug, Default)]
pub struct Provisoires {
    /// Aucun : un Récif qui n'est pas l'instance ne note rien.
    fichier: Option<PathBuf>,
    notes: Mutex<Notes>,
}

#[derive(Debug, Default)]
struct Notes {
    /// Ceux d'un Récif qui n'est plus là, ou que celui-ci n'a pas pu effacer.
    laisses: Vec<Note>,
    en_cours: Vec<Note>,
}

/// Ce que [`Provisoires::faire_le_menage`] a fait, en nombres.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Menage {
    pub effaces: usize,
    /// Sur un disque endormi, absent, ou un partage : au lancement suivant, ou quand une archive ira au même endroit.
    pub gardes: usize,
    /// Rien ne prouve qu'ils sont à nous : ils restent, et s'oublient.
    pub etrangers: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sort {
    Parti,
    Garde,
    Etranger,
}

impl Provisoires {
    /// Lit `fichier` ; abîmé, il est mis de côté. En erreur, il ne doit pas être réécrit.
    pub fn lire(fichier: PathBuf) -> io::Result<Self> {
        let laisses = match lire_octets(&fichier)? {
            None => Vec::new(),
            Some(lu) => match serde_json::from_slice(&lu) {
                Ok(laisses) => laisses,
                Err(_) => {
                    mettre_de_cote(&fichier)?;
                    fs::remove_file(&fichier)?;
                    signaler("Le fichier des archives en cours est abîmé : il est mis de côté");
                    Vec::new()
                }
            },
        };
        let notes = Notes {
            laisses,
            ..Notes::default()
        };
        Ok(Self {
            fichier: Some(fichier),
            notes: Mutex::new(notes),
        })
    }

    pub fn a_ranger(&self) -> bool {
        !self.notes().laisses.is_empty()
    }

    fn notes(&self) -> MutexGuard<'_, Notes> {
        self.notes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn ecrire(&self, notes: &Notes) {
        let Some(fichier) = &self.fichier else {
            return;
        };
        let toutes: Vec<&Note> = notes.laisses.iter().chain(&notes.en_cours).collect();
        let ecrit = if toutes.is_empty() {
            match fs::remove_file(fichier) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                autre => autre,
            }
        } else {
            ecrire_json(fichier, &toutes)
        };
        if let Err(e) = ecrit {
            signaler(format_args!(
                "Le fichier des archives en cours ne s'est pas écrit : {e}"
            ));
        }
    }

    /// Un dossier provisoire neuf dans `arrivee`. Ce qu'un autre Récif y avait laissé s'efface d'abord : ce disque sert.
    pub fn creer(self: &Arc<Self>, arrivee: &Path) -> io::Result<Provisoire> {
        self.ranger(|note| memes_composants(&PathBuf::from(&note.arrivee), arrivee));
        let note = Note {
            arrivee: arrivee.into(),
            marque: marque_neuve(),
        };
        let dossier = (note.chemin()).ok_or(io::ErrorKind::InvalidInput)?;
        // Noté avant d'exister : coupé entre les deux, il n'y a rien à effacer.
        let mut notes = self.notes();
        notes.en_cours.push(note.clone());
        self.ecrire(&notes);
        drop(notes);
        let cree = fs::create_dir(&dossier);
        let provisoire = Provisoire {
            contenu: dossier.join(CONTENU),
            dossier,
            note,
            registre: Arc::clone(self),
        };
        cree?;
        let marqueur = provisoire.dossier.join(MARQUEUR);
        if let Err(e) = marquer(&marqueur, &provisoire.note.marque) {
            // Sans sa marque, il ne serait plus reconnu.
            let _ = fs::remove_file(&marqueur);
            let _ = fs::remove_dir(&provisoire.dossier);
            return Err(e);
        }
        // Jamais montré dans une liste. Un disque qui refuse l'attribut n'empêche rien.
        let _ = attributs::poser(&provisoire.dossier, attr::CACHE | attr::SYSTEME);
        fs::create_dir(&provisoire.contenu)?;
        Ok(provisoire)
    }

    /// Efface ce qu'un autre Récif a laissé, sans réveiller aucun disque ni interroger aucun partage. À appeler depuis un ouvrier.
    pub fn faire_le_menage(&self) -> Menage {
        let mut disques = SansReveil::default();
        self.ranger(|note| disques.repond(&PathBuf::from(&note.arrivee)))
    }

    /// Range les notes laissées que `accessible` permet d'aller voir.
    fn ranger(&self, mut accessible: impl FnMut(&Note) -> bool) -> Menage {
        let laisses = self.notes().laisses.clone();
        let mut fait = Menage::default();
        let mut oubliees = Vec::new();
        for note in laisses {
            let sort = match note.chemin() {
                None => Sort::Etranger,
                Some(_) if !accessible(&note) => Sort::Garde,
                Some(dossier) => effacer(&dossier, &note.marque),
            };
            match sort {
                Sort::Parti => fait.effaces += 1,
                Sort::Garde => fait.gardes += 1,
                Sort::Etranger => fait.etrangers += 1,
            }
            if sort != Sort::Garde {
                oubliees.push(note);
            }
        }
        if !oubliees.is_empty() {
            let mut notes = self.notes();
            notes.laisses.retain(|note| !oubliees.contains(note));
            self.ecrire(&notes);
        }
        fait
    }
}

/// Un dossier provisoire en service ; lâché, il s'efface avec tout ce qui n'a pas été mis en place.
#[derive(Debug)]
pub struct Provisoire {
    dossier: PathBuf,
    contenu: PathBuf,
    note: Note,
    registre: Arc<Provisoires>,
}

impl Provisoire {
    /// Le dossier où écrire, vide au départ.
    pub fn contenu(&self) -> &Path {
        &self.contenu
    }

    /// Met en place `element`, écrit ici, sous `nom` dans le dossier d'arrivée ; pris, il devient « nom (2) ». Rien ne s'écrase.
    /// Tenu par un autre programme, il attend ce qu'`attente` permet.
    pub fn mettre_en_place(
        &self,
        element: &Path,
        nom: &OsStr,
        est_dossier: bool,
        annulation: &Annulation,
        attente: &Attente,
    ) -> io::Result<PathBuf> {
        let arrivee = PathBuf::from(&self.note.arrivee);
        let mut distincts = Distincts::default();
        loop {
            let voulu = arrivee.join(distincts.nommer(nom, est_dossier));
            match deplacer(element, &voulu, annulation, &mut || attente.attendre()) {
                Ok(()) => {
                    attente.aboutir();
                    attente.patience().noter(Ok(()));
                    return Ok(voulu);
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => {
                    attente.patience().noter(Err(&e));
                    return Err(e);
                }
            }
        }
    }
}

impl Drop for Provisoire {
    fn drop(&mut self) {
        let sort = effacer(&self.dossier, &self.note.marque);
        let mut notes = self.registre.notes();
        notes.en_cours.retain(|note| *note != self.note);
        if sort == Sort::Garde {
            notes.laisses.push(self.note.clone());
        }
        self.registre.ecrire(&notes);
    }
}

/// Écrit la marque, jusqu'au disque : ce qui suit ne s'écrit pas avant elle, même si le courant se coupe.
fn marquer(marqueur: &Path, marque: &str) -> io::Result<()> {
    let mut fichier = File::create_new(marqueur)?;
    fichier.write_all(marque.as_bytes())?;
    fichier.sync_all()
}

/// Efface le provisoire `dossier` s'il porte sa `marque`. Un lien ou une jonction dedans s'efface sans se suivre.
fn effacer(dossier: &Path, marque: &str) -> Sort {
    match fs::symlink_metadata(dossier) {
        Ok(vu) if vu.is_dir() => {}
        Ok(_) => return Sort::Etranger,
        // Sans son dossier d'arrivée, c'est peut-être un autre disque sous la même lettre.
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let la = dossier.parent().is_some_and(|arrivee| arrivee.is_dir());
            return if la { Sort::Parti } else { Sort::Garde };
        }
        Err(_) => return Sort::Garde,
    }
    let marqueur = dossier.join(MARQUEUR);
    let est_un_fichier = |vu: fs::Metadata| vu.is_file() && vu.len() == TAILLE_D_UNE_MARQUE as u64;
    match fs::symlink_metadata(&marqueur).map(est_un_fichier) {
        Ok(true) => {}
        Ok(false) => return Sort::Etranger,
        // Coupé avant sa marque, il est vide : `remove_dir` ne sait rien effacer d'autre.
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return match fs::remove_dir(dossier) {
                Ok(()) => Sort::Parti,
                Err(e) if e.kind() == io::ErrorKind::DirectoryNotEmpty => Sort::Etranger,
                Err(_) => Sort::Garde,
            };
        }
        Err(_) => return Sort::Garde,
    }
    match fs::read(&marqueur) {
        Ok(lue) if lue == marque.as_bytes() => {}
        Ok(_) => return Sort::Etranger,
        Err(_) => return Sort::Garde,
    }
    for essai in 1..=ESSAIS {
        match vider(dossier) {
            Ok(()) => return Sort::Parti,
            Err(_) if essai < ESSAIS => thread::sleep(ENTRE_DEUX_ESSAIS),
            Err(_) => {}
        }
    }
    Sort::Garde
}

/// La marque part après le contenu : coupé au milieu, l'effacement peut reprendre.
fn vider(dossier: &Path) -> io::Result<()> {
    for entree in fs::read_dir(dossier)? {
        let entree = entree?;
        if entree.file_name() == MARQUEUR {
            continue;
        }
        let (chemin, genre) = (entree.path(), entree.file_type()?);
        if genre.is_dir() {
            // Celui de la bibliothèque standard ne suit aucun lien.
            fs::remove_dir_all(chemin)?;
        } else if fs::remove_file(&chemin).is_err() {
            // Un lien vers un dossier s'enlève comme un dossier.
            fs::remove_dir(&chemin)?;
        }
    }
    let marqueur = fs::remove_file(dossier.join(MARQUEUR));
    marqueur.or_else(|e| match e.kind() {
        io::ErrorKind::NotFound => Ok(()),
        _ => Err(e),
    })?;
    fs::remove_dir(dossier)
}

/// Vrai si Windows dit un élément tenu par un autre programme ; ou son dossier interdit, il ne les distingue pas.
fn peut_se_lever(e: &io::Error) -> bool {
    let codes = [ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION];
    codes
        .iter()
        .any(|code| e.raw_os_error() == Some(code.0 as i32))
}

/// Déplace `de` vers `vers`, sur le même volume ; un nom pris est une erreur, jamais remplacé. Tenu par un autre programme, il
/// s'essaie de nouveau tant qu'`attendre` rend vrai. L'annulation l'interrompt.
fn deplacer(
    de: &Path,
    vers: &Path,
    annulation: &Annulation,
    attendre: &mut dyn FnMut() -> bool,
) -> io::Result<()> {
    let [de, vers] = [de, vers].map(|chemin| vers_wide(chemin_exact(chemin).as_os_str()));
    loop {
        if annulation.est_levee() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        // SAFETY: deux chemins terminés par 0, vivants pendant l'appel.
        let fait = unsafe {
            MoveFileExW(
                PCWSTR(de.as_ptr()),
                PCWSTR(vers.as_ptr()),
                MOVE_FILE_FLAGS(0),
            )
        };
        let Err(e) = fait else {
            return Ok(());
        };
        let e = erreur_io(e);
        if !peut_se_lever(&e) || !attendre() {
            return Err(e);
        }
    }
}

fn marque_neuve() -> String {
    let alea = RandomState::new();
    format!("{:016x}{:016x}", alea.hash_one(0), alea.hash_one(1))
}

/// L'erreur de Windows si `dossier` n'accepte aucun fichier : la racine de `C:\` prend un dossier neuf d'un compte ordinaire, pas un
/// fichier. Celui de l'essai, vide et caché, s'efface en se fermant, même si Récif est tué.
pub fn eprouver(dossier: &Path) -> io::Result<()> {
    let nom = format!("{DEBUT_D_UN_PROVISOIRE}{}", marque_neuve());
    File::options()
        .write(true)
        .access_mode(FILE_GENERIC_WRITE.0 | DELETE.0)
        .create_new(true)
        .attributes(attr::CACHE | attr::SYSTEME)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE.0)
        .open(chemin_exact(dossier).join(nom))
        .map(drop)
}

/// Ce que l'utilisateur peut encore écrire dans `dossier`, en octets ; `None` si Windows ne le dit pas.
pub fn place_libre(dossier: &Path) -> Option<u64> {
    let mut libre = 0;
    let mut nom = chemin_exact(dossier).into_os_string();
    // Un partage le demande.
    if !nom.as_encoded_bytes().ends_with(b"\\") {
        nom.push("\\");
    }
    // SAFETY: chemin terminé par 0, vivant pendant l'appel ; sortie locale.
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(nom), Some(&mut libre), None, None) }.ok()?;
    Some(libre)
}

mod patience;
#[cfg(test)]
mod tests;
