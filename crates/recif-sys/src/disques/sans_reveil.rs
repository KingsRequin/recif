//! Savoir si un disque répondrait tout de suite, sans le réveiller ni toucher au réseau : ce qui n'est montré
//! que pour mémoire ne vaut pas qu'un disque dur redémarre.
//!
//! `GetDevicePowerState` le dit d'un volume ouvert sans aucun droit : mesuré sur un disque dur arrêté, que la
//! demande n'a pas réveillé. Un chemin peut aussi mener ailleurs : une lettre de `subst`, un volume monté dans un
//! dossier, une jonction. Chaque étape se suit, et rien ne se lit d'un disque avant de savoir qu'il tourne.

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::io;
use std::path::{Component, Path, PathBuf};

use recif_core::chemin::lettre_du_chemin;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    QueryDosDeviceW,
};
use windows::core::{BOOL, HSTRING};

use crate::liste::chemin_etendu;

/// Au-delà, des liens tournent en rond.
const LIENS_AU_PLUS: usize = 8;

/// Ce qu'une série de chemins a déjà appris : un disque et un dossier ne se demandent qu'une fois. À garder le
/// temps d'une demande, pas plus : un disque s'endort.
#[derive(Default)]
pub struct SansReveil {
    volumes: HashMap<String, bool>,
    /// Ceux qui ne mènent nulle part ailleurs.
    dossiers: HashSet<PathBuf>,
}

impl SansReveil {
    /// Vrai si lire `chemin` ne réveillerait rien : chaque disque sur sa route est à ce PC, et tourne. Un partage
    /// n'est jamais demandé, même sous une lettre. Ce que Windows ne sait pas dire vaut non. D'un lien, seul le lien
    /// compte : avant de lire ce que contient un dossier, demander un nom dans ce dossier. À appeler depuis un ouvrier.
    pub fn repond(&mut self, chemin: &Path) -> bool {
        self.suivre(&mut Windows, chemin.to_path_buf())
    }

    fn suivre(&mut self, carte: &mut impl Carte, mut chemin: PathBuf) -> bool {
        for _ in 0..LIENS_AU_PLUS {
            match self.une_etape(carte, &chemin) {
                Etape::Arrivee => return true,
                Etape::Ailleurs(suite) => chemin = suite,
                Etape::Inconnue => return false,
            }
        }
        false
    }

    /// Du disque de `chemin` jusqu'au premier dossier qui mène ailleurs. L'élément lui-même, fût-il un lien, se
    /// lit sans être suivi.
    fn une_etape(&mut self, carte: &mut impl Carte, chemin: &Path) -> Etape {
        let mut suite = chemin.components();
        let Some(prefixe) = suite.next() else {
            return Etape::Inconnue;
        };
        let volume = if let Some(lettre) = lettre_du_chemin(chemin) {
            match carte.designe(lettre) {
                Some(cible) if cible.starts_with(r"\Device\HarddiskVolume") => {
                    format!(r"\\.\{lettre}:")
                }
                // Une lettre de `subst` : `\??\D:\dossier`.
                Some(cible) => {
                    let Some(dossier) = cible.strip_prefix(r"\??\") else {
                        return Etape::Inconnue;
                    };
                    return Etape::Ailleurs(la_suite(dossier.into(), suite.as_path()));
                }
                None => return Etape::Inconnue,
            }
        } else {
            let nom = prefixe.as_os_str().to_string_lossy();
            if !nom.starts_with(r"\\?\Volume{") {
                return Etape::Inconnue;
            }
            nom.into_owned()
        };
        let entree = self.volumes.entry(volume);
        if !*entree.or_insert_with_key(|volume| carte.tourne(volume) == Some(true)) {
            return Etape::Inconnue;
        }
        let mut dossier = PathBuf::from(prefixe.as_os_str());
        while let Some(pas) = suite.next() {
            if pas == Component::ParentDir {
                dossier.pop();
                continue;
            }
            dossier.push(pas);
            if suite.as_path().as_os_str().is_empty() {
                break;
            }
            if pas == Component::RootDir || self.dossiers.contains(&dossier) {
                continue;
            }
            match carte.lien(&dossier) {
                Ok(None) => {
                    self.dossiers.insert(dossier.clone());
                }
                Ok(Some(cible)) => {
                    let ici = dossier.parent().unwrap_or(Path::new(""));
                    return Etape::Ailleurs(la_suite(ici.join(cible), suite.as_path()));
                }
                Err(_) => return Etape::Inconnue,
            }
        }
        Etape::Arrivee
    }
}

enum Etape {
    /// Tout est sur ce disque, et il tourne.
    Arrivee,
    Ailleurs(PathBuf),
    /// Un disque arrêté, un partage, ou ce que Windows ne sait pas dire.
    Inconnue,
}

/// `reste`, privé de la barre qui l'ouvre, dans `dossier`.
fn la_suite(dossier: PathBuf, reste: &Path) -> PathBuf {
    dossier.join(reste.strip_prefix(r"\").unwrap_or(reste))
}

/// Ce que Windows sait des disques et des liens.
trait Carte {
    /// Ce que désigne une lettre, sans rien demander à son disque.
    fn designe(&mut self, lettre: char) -> Option<String>;
    /// Vrai si le disque de `volume` tourne ; `None` s'il ne le dit pas.
    fn tourne(&mut self, volume: &str) -> Option<bool>;
    /// Où mène ce dossier, si c'est un lien ou un volume monté. Lit le disque qui le porte, jamais sa cible.
    fn lien(&mut self, dossier: &Path) -> io::Result<Option<PathBuf>>;
}

/// Ce que désigne une lettre (`QueryDosDeviceW`), sans rien demander à son disque ni au réseau.
pub(crate) fn designe(lettre: char) -> Option<String> {
    let mut tampon = [0u16; 1024];
    // SAFETY: le nom est terminé par un zéro ; Windows écrit au plus la taille du tampon.
    let lus = unsafe {
        QueryDosDeviceW(&HSTRING::from(format!("{lettre}:")), Some(&mut tampon)) as usize
    };
    let cible = tampon[..lus].split(|unite| *unite == 0).next()?;
    (!cible.is_empty()).then(|| String::from_utf16_lossy(cible))
}

/// Vrai si la lettre de `chemin` est celle d'un disque de ce PC, et non d'un partage, `subst` suivi. Seule la table des
/// lettres se lit : ni disque ni réseau, on peut le demander du fil de l'interface. Un lien sur la route ne se voit pas.
pub fn est_a_ce_pc(chemin: &Path) -> bool {
    lettre_a_ce_pc(chemin, designe)
}

fn lettre_a_ce_pc(chemin: &Path, designe: impl Fn(char) -> Option<String>) -> bool {
    let mut lettre = lettre_du_chemin(chemin);
    for _ in 0..LIENS_AU_PLUS {
        let Some(cible) = lettre.and_then(&designe) else {
            return false;
        };
        let Some(ailleurs) = cible.strip_prefix(r"\??\") else {
            // Un lecteur réseau : `\Device\LanmanRedirector\;Z:0000…\serveur\partage`, quel que soit son redirecteur.
            return !cible.contains(r"\;") && !cible.starts_with(r"\Device\Mup");
        };
        lettre = lettre_du_chemin(ailleurs);
    }
    false
}

struct Windows;

impl Carte for Windows {
    fn designe(&mut self, lettre: char) -> Option<String> {
        designe(lettre)
    }

    fn tourne(&mut self, volume: &str) -> Option<bool> {
        // Sa fonction de `windows` (`Win32_System_Power`) recompilerait Slint : la voici.
        windows::core::link!("kernel32.dll" "system" fn GetDevicePowerState(appareil: *mut c_void, allume: *mut BOOL) -> BOOL);
        // SAFETY: le nom est terminé par un zéro. Sans aucun droit demandé, rien n'est lu du volume, et son disque ne
        // démarre pas. La poignée, à nous, se ferme avant de sortir.
        unsafe {
            let appareil = CreateFileW(
                &HSTRING::from(volume),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                None::<HANDLE>,
            )
            .ok()?;
            let mut allume = BOOL(0);
            let su = GetDevicePowerState(appareil.0, &mut allume).as_bool();
            let _ = CloseHandle(appareil);
            su.then(|| allume.as_bool())
        }
    }

    fn lien(&mut self, dossier: &Path) -> io::Result<Option<PathBuf>> {
        let dossier = chemin_etendu(dossier);
        match std::fs::symlink_metadata(&dossier) {
            Ok(lu) if lu.file_type().is_symlink() => std::fs::read_link(dossier).map(Some),
            Ok(_) => Ok(None),
            // Ce qui n'existe plus ne mène nulle part : la lecture le dira.
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests;
