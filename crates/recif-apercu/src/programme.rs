//! La fiche d'un programme (sa ressource de version) et ce que dit un raccourci (R285). Rien n'est
//! lancé, et la cible d'un raccourci n'est ni cherchée ni touchée.

use std::ffi::{OsString, c_void};
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};

use recif_core::apercu::texte::decoder;
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READ,
};
use windows::Win32::UI::Shell::{IShellLinkDataList, IShellLinkW, SLDF_HAS_DARWINID, ShellLink};
use windows::core::{HSTRING, Interface};

use crate::Echec;

/// Les signes gardés d'une valeur : elle tient sur une ligne de la fiche.
const VALEUR_MAX: usize = 300;
/// La ressource de version la plus lourde qui se lise.
const VERSION_MAX: u32 = 1 << 20;
/// Le raccourci le plus lourd qui se lise : un vrai en fait quelques Ko.
const RACCOURCI_MAX: u64 = 1 << 20;
/// La place laissée à un chemin ou aux arguments d'un raccourci, en unités UTF-16.
const CHAMP_MAX: usize = 32_768;

/// Ce que dit la `VERSIONINFO` d'un programme.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FicheProgramme {
    pub produit: Option<String>,
    pub editeur: Option<String>,
    pub version: Option<String>,
    pub description: Option<String>,
    pub copyright: Option<String>,
}

/// Ce que dit un raccourci : un `.lnk` a une cible, un `.url` une adresse.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Raccourci {
    /// Aucune quand il mène à autre chose qu'un fichier (une appli du Store, un réglage), ou à un
    /// programme que seul son installateur sait trouver.
    pub cible: Option<PathBuf>,
    pub arguments: OsString,
    pub dossier: Option<PathBuf>,
    pub adresse: Option<String>,
}

/// La fiche du programme `chemin` ; `None` s'il n'a pas de `VERSIONINFO`.
pub fn fiche_programme(chemin: &Path) -> Option<FicheProgramme> {
    let ressource = Ressource::lire(chemin)?;
    // Les textes viennent dans la première langue déclarée ; à défaut, celles que les outils
    // posent sans la déclarer (anglais, neutre).
    let langues: Vec<String> = ressource
        .binaire(r"\VarFileInfo\Translation")
        .unwrap_or_default()
        .as_chunks()
        .0
        .iter()
        .map(|[langue, page]| format!("{langue:04x}{page:04x}"))
        .chain(["040904b0", "040904e4", "000004b0"].map(str::to_owned))
        .collect();
    let texte = |nom: &str| {
        langues.iter().find_map(|langue| {
            let valeur = ressource.texte(&format!(r"\StringFileInfo\{langue}\{nom}"))?;
            propre(&String::from_utf16_lossy(valeur))
        })
    };
    // Le numéro fixe d'abord, celui que l'explorateur de Windows montre : le texte y ajoute
    // souvent autre chose (« 10.0.26100.1 (WinBuild.160101.0800) »).
    let version = ressource.numero().or_else(|| texte("FileVersion"));
    Some(FicheProgramme {
        produit: texte("ProductName"),
        editeur: texte("CompanyName"),
        version,
        description: texte("FileDescription"),
        copyright: texte("LegalCopyright"),
    })
}

/// La ressource de version d'un fichier, en unités de 16 bits (elle est alignée sur 32).
struct Ressource(Vec<u32>);

impl Ressource {
    fn lire(chemin: &Path) -> Option<Self> {
        let chemin = HSTRING::from(chemin.as_os_str());
        // SAFETY: chemin en UTF-16 terminé, vivant pendant l'appel.
        let taille = unsafe { GetFileVersionInfoSizeW(&chemin, None) };
        if taille == 0 || taille > VERSION_MAX {
            return None;
        }
        let mut donnees = vec![0u32; taille.div_ceil(4) as usize];
        // SAFETY: le tampon a au moins `taille` octets.
        unsafe { GetFileVersionInfoW(&chemin, None, taille, donnees.as_mut_ptr().cast()) }.ok()?;
        Some(Self(donnees))
    }

    /// Ce que Windows trouve sous `nom` : son adresse, dans la ressource, et sa longueur, en
    /// octets pour une valeur binaire, en unités UTF-16 pour un texte.
    fn trouver(&self, nom: &str) -> Option<(*const c_void, usize)> {
        let (mut valeur, mut longueur) = (std::ptr::null_mut(), 0u32);
        // SAFETY: la ressource vient de `GetFileVersionInfoW` ; les sorties sont locales.
        let trouvee = unsafe {
            VerQueryValueW(
                self.0.as_ptr().cast(),
                &HSTRING::from(nom),
                &mut valeur,
                &mut longueur,
            )
        };
        (trouvee.as_bool() && !valeur.is_null()).then_some((valeur, longueur as usize))
    }

    /// Le texte `nom`.
    fn texte(&self, nom: &str) -> Option<&[u16]> {
        let (valeur, unites) = self.trouver(nom)?;
        self.mots(valeur, unites)
    }

    /// La valeur binaire `nom`, par unités de 16 bits.
    fn binaire(&self, nom: &str) -> Option<&[u16]> {
        let (valeur, octets) = self.trouver(nom)?;
        self.mots(valeur, octets / 2)
    }

    /// Les `longueur` unités à l'adresse `valeur`, sans sortir de la ressource même si sa
    /// longueur ment.
    fn mots(&self, valeur: *const c_void, longueur: usize) -> Option<&[u16]> {
        // SAFETY: les mêmes octets, vus par unités de 16 bits, moins alignées.
        let tout: &[u16] =
            unsafe { std::slice::from_raw_parts(self.0.as_ptr().cast(), self.0.len() * 2) };
        let debut = (valeur as usize).checked_sub(tout.as_ptr() as usize)? / 2;
        let reste = tout.get(debut..)?;
        Some(&reste[..longueur.min(reste.len())])
    }

    /// Le numéro de version fixe.
    fn numero(&self) -> Option<String> {
        const MOTS: usize = size_of::<VS_FIXEDFILEINFO>() / 2;
        let fixe = self.binaire(r"\")?;
        if fixe.len() < MOTS {
            return None;
        }
        // SAFETY: `fixe` a la taille d'un VS_FIXEDFILEINFO, fait d'entiers seulement ; lu sans
        // supposer son alignement.
        let fixe = unsafe { fixe.as_ptr().cast::<VS_FIXEDFILEINFO>().read_unaligned() };
        numero(fixe.dwFileVersionMS, fixe.dwFileVersionLS)
    }
}

/// « 1.2.3 », ou « 1.2.3.4 » si le quatrième nombre n'est pas nul ; `None` pour un numéro nul.
fn numero(haut: u32, bas: u32) -> Option<String> {
    if (haut, bas) == (0, 0) {
        return None;
    }
    let (a, b, c, d) = (haut >> 16, haut & 0xFFFF, bas >> 16, bas & 0xFFFF);
    Some(if d == 0 {
        format!("{a}.{b}.{c}")
    } else {
        format!("{a}.{b}.{c}.{d}")
    })
}

/// `texte` tel qu'une ligne de la fiche le montre : jusqu'à son premier zéro, sur une ligne,
/// 300 signes au plus ; `None` s'il n'en reste rien.
pub fn propre(texte: &str) -> Option<String> {
    let texte = texte.split('\0').next().unwrap_or_default();
    // Un peu plus que la borne : les blancs repliés ne la font pas manquer d'habitude.
    let debut: String = texte.chars().take(4 * VALEUR_MAX).collect();
    let mots: Vec<&str> = debut
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|mot| !mot.is_empty())
        .collect();
    let ligne: String = mots.join(" ").chars().take(VALEUR_MAX).collect();
    (!ligne.is_empty()).then_some(ligne)
}

/// Lit le raccourci `chemin`, sans chercher ni toucher sa cible (COM entré sur le fil).
pub fn lire_raccourci(chemin: &Path) -> Result<Raccourci, Echec> {
    if fs::metadata(chemin).map_err(|_| Echec::Illisible)?.len() > RACCOURCI_MAX {
        return Err(Echec::Illisible);
    }
    let internet = chemin
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("url"));
    if internet {
        lire_url(chemin)
    } else {
        lire_lnk(chemin).map_err(|_| Echec::Illisible)
    }
}

fn lire_url(chemin: &Path) -> Result<Raccourci, Echec> {
    let mut octets = Vec::new();
    File::open(chemin)
        .and_then(|f| f.take(RACCOURCI_MAX).read_to_end(&mut octets))
        .map_err(|_| Echec::Illisible)?;
    let (texte, _) = decoder(&octets).ok_or(Echec::Illisible)?;
    let adresse = texte
        .lines()
        .map(str::trim)
        .skip_while(|l| !l.eq_ignore_ascii_case("[InternetShortcut]"))
        .skip(1)
        .take_while(|l| !l.starts_with('['))
        .filter_map(|l| l.split_once('='))
        .find(|(cle, _)| cle.trim().eq_ignore_ascii_case("URL"))
        .map(|(_, adresse)| adresse.trim())
        .filter(|adresse| !adresse.is_empty())
        .ok_or(Echec::Illisible)?;
    Ok(Raccourci {
        adresse: Some(adresse.to_owned()),
        ..Raccourci::default()
    })
}

fn nouveau_lien() -> windows::core::Result<IShellLinkW> {
    // SAFETY: CLSID et contexte constants ; COM rend une interface comptée.
    unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }
}

fn charger(chemin: &Path) -> windows::core::Result<IShellLinkW> {
    let lien = nouveau_lien()?;
    // SAFETY: chemin en UTF-16 terminé, vivant pendant l'appel.
    unsafe {
        lien.cast::<IPersistFile>()?
            .Load(&HSTRING::from(chemin.as_os_str()), STGM_READ)
    }?;
    Ok(lien)
}

/// Vrai si `lien` est annoncé par un installateur (MSI) : il ne donne que le chemin de son icône,
/// dans `C:\Windows\Installer`. L'installateur connaît le vrai, mais le lui demander peut lancer
/// une réparation.
fn est_annonce(lien: &IShellLinkW) -> windows::core::Result<bool> {
    // SAFETY: appel COM sur une interface valide.
    let drapeaux = unsafe { lien.cast::<IShellLinkDataList>()?.GetFlags() }?;
    Ok(drapeaux & SLDF_HAS_DARWINID.0 as u32 != 0)
}

fn lire_lnk(chemin: &Path) -> windows::core::Result<Raccourci> {
    let lien = charger(chemin)?;
    let annonce = est_annonce(&lien)?;
    // `Resolve`, qui chercherait une cible déplacée, n'est jamais appelé.
    // SAFETY: chaque tampon vit pendant l'appel, sa longueur est donnée avec lui.
    let (cible, arguments, dossier) = unsafe {
        (
            (!annonce).then(|| champ(|t| lien.GetPath(t, std::ptr::null_mut(), 0))),
            champ(|t| lien.GetArguments(t)),
            champ(|t| lien.GetWorkingDirectory(t)),
        )
    };
    let chemin = |champ: OsString| (!champ.is_empty()).then(|| PathBuf::from(champ));
    Ok(Raccourci {
        cible: cible.and_then(chemin),
        arguments,
        dossier: chemin(dossier),
        adresse: None,
    })
}

/// Le texte que `lire` écrit dans un tampon ; vide s'il échoue.
fn champ(lire: impl FnOnce(&mut [u16]) -> windows::core::Result<()>) -> OsString {
    let mut tampon = vec![0u16; CHAMP_MAX];
    if lire(&mut tampon).is_err() {
        return OsString::new();
    }
    let fin = tampon.iter().position(|&u| u == 0).unwrap_or(CHAMP_MAX);
    OsString::from_wide(&tampon[..fin])
}

/// Écrit le raccourci `lien` vers `cible` (COM entré sur le fil) : pour les essais et le rendu.
pub fn creer_raccourci(lien: &Path, cible: &Path) -> io::Result<()> {
    let ecrire = || -> windows::core::Result<()> {
        let raccourci = nouveau_lien()?;
        // SAFETY: chemins en UTF-16 terminés, vivants pendant les appels.
        unsafe {
            raccourci.SetPath(&HSTRING::from(cible.as_os_str()))?;
            raccourci
                .cast::<IPersistFile>()?
                .Save(&HSTRING::from(lien.as_os_str()), false)
        }
    };
    ecrire().map_err(io::Error::from)
}

#[cfg(test)]
mod tests;
