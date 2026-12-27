//! Extraire une archive sans danger : juger un chemin, borner ce qui s'écrit, nommer l'arrivée (R1706 à R1709). Logique
//! pure.

use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::noms::{ErreurNom, caractere_interdit, raccourci, verifier_nom};

pub mod volumes;

#[cfg(test)]
mod tests;

/// Une archive qui a plusieurs éléments à sa racine s'extrait dans un dossier à son nom.
const DOSSIER_SI_PLUSIEURS: bool = true;

/// Les dossiers emboîtés d'un chemin, l'élément compris, au plus.
pub const PROFONDEUR_MAX: usize = 64;
/// La mémoire qu'un sommaire ou un dictionnaire peut demander pour une liste, en Kio (R406).
pub const MEMOIRE_MAX_KIO: u32 = 160 << 10;
/// De même pour extraire : un dictionnaire de 256 Mio, et ce que son décodeur prend autour.
const MEMOIRE_D_EXTRACTION_KIO: u32 = 272 << 10;
/// Les éléments d'une archive, au plus.
pub const ENTREES_MAX: u64 = 200_000;
/// Les octets de noms gardés pendant une extraction, au plus.
const NOMS_MAX: u64 = 64 << 20;
/// Ce qu'une archive laisse libre, au plus.
const PLACE_GARDEE: u64 = 1 << 30;

/// Ce qu'une archive laisse libre sur un disque qui a `place_libre` octets libres : peu, sur une petite clé USB, pour qu'elle serve encore.
pub fn place_gardee(place_libre: u64) -> u64 {
    PLACE_GARDEE.min(place_libre / 10)
}

/// Pourquoi un chemin d'archive ne s'extrait pas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refus {
    /// Il remonte par « .. ».
    Sortant,
    /// Il part d'une racine, d'un disque ou d'un partage.
    Absolu,
    TropProfond,
}

/// La borne qui arrête une extraction (R1707).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Borne {
    Place,
    Entrees,
    Profondeur,
    /// Le contenu est démesuré pour la taille de l'archive : la seule qu'on peut lever.
    Taux,
    Memoire,
    /// Trop d'octets rangés à côté des fichiers, dans des flux que Récif n'extrait pas.
    FluxCaches,
}

/// Au-delà de `a_partir_de` octets, un contenu de plus de `fois` fois la taille de l'archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Taux {
    pub a_partir_de: u64,
    pub fois: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bornes {
    /// Les octets qui peuvent s'écrire.
    pub place: u64,
    /// Les entrées lues, et les dossiers créés sans que l'archive les déclare.
    pub entrees: u64,
    pub taux: Option<Taux>,
    /// La mémoire d'un sommaire ou d'un dictionnaire, en Kio.
    pub memoire_kio: u32,
    /// Les octets de noms gardés en mémoire pour ne rien écraser.
    pub noms: u64,
}

impl Bornes {
    /// Celles d'une extraction sur un disque qui a `place_libre` octets libres.
    pub fn pour(place_libre: u64) -> Self {
        Self {
            place: place_libre.saturating_sub(place_gardee(place_libre)),
            entrees: ENTREES_MAX,
            taux: Some(Taux {
                a_partir_de: 1 << 30,
                fois: 1000,
            }),
            memoire_kio: MEMOIRE_D_EXTRACTION_KIO,
            noms: NOMS_MAX,
        }
    }

    /// « Continuer quand même » : les autres bornes restent.
    pub fn sans_taux(self) -> Self {
        Self { taux: None, ..self }
    }
}

/// Ce qu'une extraction a vraiment lu et écrit, face à ses bornes. Aucune annonce de l'archive n'y entre.
#[derive(Debug)]
pub struct Compte {
    place: u64,
    entrees_max: u64,
    /// Les octets que le taux permet.
    taux: u64,
    entrees: u64,
    ecrits: u64,
    /// Les octets décompressés, écrits ou jetés.
    lus: u64,
    /// Les octets de noms qui se gardent encore.
    noms: u64,
}

impl Compte {
    pub fn new(bornes: &Bornes, taille_de_l_archive: u64) -> Self {
        let taux = bornes.taux.map_or(u64::MAX, |taux| {
            let permis = taille_de_l_archive.saturating_mul(taux.fois);
            permis.max(taux.a_partir_de)
        });
        Self {
            place: bornes.place,
            entrees_max: bornes.entrees,
            taux,
            entrees: 0,
            ecrits: 0,
            lus: 0,
            noms: bornes.noms,
        }
    }

    /// Une entrée de plus.
    pub fn entree(&mut self) -> Result<(), Borne> {
        if self.entrees >= self.entrees_max {
            return Err(Borne::Entrees);
        }
        self.entrees += 1;
        Ok(())
    }

    /// `octets` vont s'écrire : à demander avant de les écrire.
    pub fn ecrire(&mut self, octets: u64) -> Result<(), Borne> {
        let ecrits = self.ecrits.saturating_add(octets);
        // La place d'abord : lever le taux n'y changerait rien.
        if ecrits > self.place {
            return Err(Borne::Place);
        }
        self.jeter(octets)?;
        self.ecrits = ecrits;
        Ok(())
    }

    /// `octets` se sont décompressés sans devoir s'écrire.
    pub fn jeter(&mut self, octets: u64) -> Result<(), Borne> {
        let lus = self.lus.saturating_add(octets);
        if lus > self.taux {
            return Err(Borne::Taux);
        }
        self.lus = lus;
        Ok(())
    }

    /// `octets` de noms vont rester en mémoire jusqu'à la fin.
    pub fn garder(&mut self, octets: u64) -> Result<(), Borne> {
        self.noms = self.noms.checked_sub(octets).ok_or(Borne::Memoire)?;
        Ok(())
    }
}

/// Les noms d'un chemin d'archive, de la racine à l'élément : sans vide, ni « . ».
pub fn morceaux(nom: &str) -> impl Iterator<Item = &str> {
    nom.split(['/', '\\'])
        .filter(|morceau| !matches!(*morceau, "" | "."))
}

/// Le chemin relatif où ranger l'entrée `nom`, fait de noms que Windows accepte (R1709), ou le refus de toute l'archive.
/// Il a un composant par morceau de `nom` ([`morceaux`]) ; il est vide pour la racine (« ./ »), jamais pour un fichier.
pub fn juger(nom: &str, est_dossier: bool) -> Result<PathBuf, Refus> {
    let disque = matches!(nom.as_bytes(), [lettre, b':', ..] if lettre.is_ascii_alphabetic());
    if disque || nom.starts_with(['/', '\\']) {
        return Err(Refus::Absolu);
    }
    let mut chemin = PathBuf::new();
    let mut morceaux = morceaux(nom).peekable();
    let mut profondeur = 0;
    while let Some(morceau) = morceaux.next() {
        // Entouré d'espaces aussi : personne n'appelle ainsi un dossier.
        if morceau.trim_matches(' ') == ".." {
            return Err(Refus::Sortant);
        }
        profondeur += 1;
        if profondeur > PROFONDEUR_MAX {
            return Err(Refus::TropProfond);
        }
        chemin.push(corriger(morceau, est_dossier || morceaux.peek().is_some()));
    }
    if profondeur == 0 && !est_dossier {
        chemin.push("_");
    }
    Ok(chemin)
}

/// Le début du nom d'un dossier provisoire, avant sa marque.
pub const DEBUT_D_UN_PROVISOIRE: &str = "~recif-";
/// Les chiffres hexadécimaux d'une marque.
pub const TAILLE_D_UNE_MARQUE: usize = 32;

/// Vrai si `nom` est celui d'un dossier provisoire : Récif ne le montre ni ne le compresse.
pub fn est_un_provisoire(nom: &OsStr) -> bool {
    let nom = nom.to_str();
    let marque = nom.and_then(|nom| nom.strip_prefix(DEBUT_D_UN_PROVISOIRE));
    marque.is_some_and(est_une_marque)
}

pub fn est_une_marque(marque: &str) -> bool {
    let chiffre = |o| matches!(o, b'0'..=b'9' | b'a'..=b'f');
    marque.len() == TAILLE_D_UNE_MARQUE && marque.bytes().all(chiffre)
}

/// `nom`, changé juste assez pour que Windows l'accepte, et que Récif le montre.
pub(crate) fn corriger(nom: &str, est_dossier: bool) -> String {
    let mut nom = nom.to_owned();
    loop {
        match verifier_nom(&nom) {
            Ok(()) if est_un_provisoire(OsStr::new(&nom)) => nom.insert(0, '_'),
            Ok(()) => return nom,
            Err(ErreurNom::CaracteresInterdits) => {
                nom = nom
                    .chars()
                    .map(|c| if caractere_interdit(c) { '_' } else { c })
                    .collect();
            }
            Err(ErreurNom::TropLong) => {
                let court = raccourci(OsStr::new(&nom), est_dossier);
                nom = court.to_string_lossy().into_owned();
            }
            Err(ErreurNom::FinInvalide) => {
                nom.pop();
                nom.push('_');
            }
            Err(ErreurNom::Reserve(_) | ErreurNom::Vide | ErreurNom::Points) => nom.insert(0, '_'),
        }
    }
}

/// La dernière barrière avant le disque, si une correction avait un trou : un seul composant, que Windows prend tel quel.
pub fn est_un_nom(nom: &OsStr) -> bool {
    let mut composants = Path::new(nom).components();
    matches!(composants.next(), Some(Component::Normal(seul)) if seul == nom)
        && composants.next().is_none()
        && nom.to_str().is_some_and(|nom| verifier_nom(nom).is_ok())
}

/// Où en est le mot de passe d'une archive qui en veut un.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mot {
    /// Aucun n'a été donné.
    Absent,
    /// L'archive a de quoi reconnaître le sien : celui donné n'est pas le bon.
    Faux,
    /// Celui donné ne l'ouvre pas ; abîmée, elle ne s'ouvrirait pas davantage, et rien ne distingue les deux.
    Douteux,
}

impl Mot {
    /// Ce qui n'allait pas dans celui qui a été donné.
    pub fn refus(self) -> Option<&'static str> {
        match self {
            Self::Absent => None,
            Self::Faux => Some("Ce mot de passe n'est pas le bon."),
            Self::Douteux => Some("Ce mot de passe n'ouvre pas l'archive."),
        }
    }
}

/// Où va le contenu d'une archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Arrivee {
    /// Ses racines arrivent telles quelles.
    Telle,
    /// Elles arrivent dans un dossier de ce nom, à départager de ce qui existe déjà.
    Dossier(String),
}

/// Où va le contenu de l'archive nommée `nom`, dont les éléments de premier niveau sont `racines`.
pub fn arrivee(nom: &str, racines: &[String]) -> Arrivee {
    if racines.len() == 1 || !DOSSIER_SI_PLUSIEURS {
        return Arrivee::Telle;
    }
    Arrivee::Dossier(corriger(sans_extension(nom), true))
}

/// `nom` sans l'extension d'une archive (« .tar.gz » en est une seule), ni le numéro d'un volume de RAR.
fn sans_extension(nom: &str) -> &str {
    let couper = |nom| match str::rsplit_once(nom, '.') {
        Some((debut, fin)) if !debut.is_empty() => (debut, fin),
        _ => (nom, ""),
    };
    let (debut, extension) = couper(nom);
    let (plus_court, avant) = couper(debut);
    let double = avant.eq_ignore_ascii_case("tar")
        || extension.eq_ignore_ascii_case("rar") && volumes::numero(avant).is_some();
    if double { plus_court } else { debut }
}
