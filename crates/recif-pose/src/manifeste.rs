//! `recif.json`, ce que contient une version, et ce qui le fait croire (R3013) : la signature d'abord, puis la version, puis
//! les noms et les tailles. Un seul doute, et rien ne s'installe.

use std::fmt;
use std::str::FromStr;

use minisign_verify::{Error, PublicKey, Signature};
use serde::{Deserialize, Serialize};

use crate::cles::Cle;

/// Le programme lui-même : toute version en a un, et un seul.
pub const EXE: &str = "recif.exe";
/// Le début du nom du lecteur vidéo, qui porte son empreinte (R3009).
pub const LECTEUR: &str = "libmpv-";
/// Bien plus qu'aucun manifeste.
pub const TAILLE_DU_MANIFESTE: u64 = 64 * 1024;
pub const TAILLE_DE_LA_SIGNATURE: u64 = 4 * 1024;
const FICHIERS: usize = 32;
/// Un fichier au plus : le lecteur vidéo en fait 123.
const TAILLE_D_UN_FICHIER: u64 = 400 * 1024 * 1024;

/// « 1.2.3 », et rien d'autre : ni version d'essai, ni suffixe.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Version {
    pub majeure: u32,
    pub mineure: u32,
    pub correctif: u32,
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.majeure, self.mineure, self.correctif)
    }
}

impl FromStr for Version {
    type Err = &'static str;

    fn from_str(texte: &str) -> Result<Self, Self::Err> {
        const FAUX: &str = "un numéro de version s'écrit 1.2.3";
        let nombre = |mot: &str| {
            let ecrit =
                mot.bytes().all(|o| o.is_ascii_digit()) && (mot == "0" || !mot.starts_with('0'));
            mot.parse().ok().filter(|_| ecrit).ok_or(FAUX)
        };
        let mots: Vec<&str> = texte.split('.').collect();
        let [majeure, mineure, correctif] = mots[..] else {
            return Err(FAUX);
        };
        Ok(Self {
            majeure: nombre(majeure)?,
            mineure: nombre(mineure)?,
            correctif: nombre(correctif)?,
        })
    }
}

impl TryFrom<String> for Version {
    type Error = &'static str;

    fn try_from(texte: String) -> Result<Self, Self::Error> {
        texte.parse()
    }
}

impl From<Version> for String {
    fn from(version: Version) -> Self {
        version.to_string()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Fichier {
    /// Un nom simple, sans dossier.
    pub nom: String,
    pub taille: u64,
    /// En chiffres minuscules.
    pub sha256: String,
    pub comprime: Comprime,
}

/// Ce qui voyage à la place d'un fichier : lui-même, comprimé par xz, sous le nom que dit [`Fichier::envoye`].
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Comprime {
    pub taille: u64,
    pub sha256: String,
}

impl Fichier {
    pub fn envoye(&self) -> String {
        format!("{}.xz", self.nom)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Manifeste {
    pub version: Version,
    pub fichiers: Vec<Fichier>,
}

/// Pourquoi une version proposée ne s'installe pas.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refus {
    /// La signature ne se lit pas, n'est pas celle de ce manifeste, ou n'est d'aucune de nos clés.
    Signature,
    /// Le manifeste, bien signé, ne se comprend pas.
    Illisible(&'static str),
    /// Pas plus récente que celle qui tourne.
    PasPlusRecente(Version),
    /// Rangée sous l'étiquette d'une autre version.
    Etiquette(Version),
    /// Ce fichier n'a pas la taille ou l'empreinte promises.
    Fichier(String),
}

impl fmt::Display for Refus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Signature => f.write_str("la signature n'est pas la nôtre"),
            Self::Illisible(quoi) => write!(f, "manifeste refusé : {quoi}"),
            Self::PasPlusRecente(version) => {
                write!(f, "la version {version} n'est pas plus récente")
            }
            Self::Etiquette(version) => {
                write!(
                    f,
                    "la version {version} est rangée sous une autre étiquette"
                )
            }
            Self::Fichier(nom) => write!(f, "{nom} n'est pas celui qui est signé"),
        }
    }
}

/// Le manifeste de ces octets, si l'une de ces clés l'a signé et s'il est plus récent que la version `actuelle`. Rien n'en est
/// lu avant que la signature soit vérifiée. `signatures` en porte une, ou deux à la suite (R3196).
pub fn lire(
    octets: &[u8],
    signatures: &str,
    cles: &[Cle],
    actuelle: Version,
) -> Result<Manifeste, Refus> {
    if !signe(octets, signatures, cles) {
        return Err(Refus::Signature);
    }
    let manifeste = analyser(octets)?;
    if manifeste.version <= actuelle {
        return Err(Refus::PasPlusRecente(manifeste.version));
    }
    Ok(manifeste)
}

/// La seconde signature ne se lit que si la première vient d'une clé inconnue : fausse sous une clé connue, elle refuse.
fn signe(octets: &[u8], signatures: &str, cles: &[Cle]) -> bool {
    /// Ce qu'une signature de minisign occupe dans son fichier.
    const LIGNES: usize = 4;
    let lignes: Vec<&str> = signatures.lines().collect();
    lignes
        .chunks(LIGNES)
        .take(2)
        .find_map(|une| juger(octets, &une.join("\n"), cles))
        .unwrap_or(false)
}

/// Vrai si cette signature est juste ; `None` si elle vient d'une clé que ce Récif ne connaît pas.
fn juger(octets: &[u8], signature: &str, cles: &[Cle]) -> Option<bool> {
    let Ok(signature) = Signature::decode(signature) else {
        return Some(false);
    };
    let mut connues = (cles.iter())
        .filter_map(|cle| PublicKey::from_base64(cle.0).ok())
        // Sans l'ancien format, qui signe les octets eux-mêmes : aucun de nos outils ne l'écrit.
        .map(|cle| cle.verify(octets, &signature, false))
        .filter(|issue| !matches!(issue, Err(Error::UnexpectedKeyId)))
        .peekable();
    connues.peek()?;
    Some(connues.any(|issue| issue.is_ok()))
}

pub(crate) fn analyser(octets: &[u8]) -> Result<Manifeste, Refus> {
    let manifeste: Manifeste = serde_json::from_slice(octets)
        .map_err(|_| Refus::Illisible("ce n'est pas un manifeste"))?;
    let refuser = |quoi| Err(Refus::Illisible(quoi));
    let fichiers = &manifeste.fichiers;
    if fichiers.len() > FICHIERS {
        return refuser("trop de fichiers");
    }
    for (i, fichier) in fichiers.iter().enumerate() {
        if !nom_sur(&fichier.nom) {
            return refuser("un nom de fichier interdit");
        }
        if fichiers[..i]
            .iter()
            .any(|autre| autre.nom.eq_ignore_ascii_case(&fichier.nom))
        {
            return refuser("deux fichiers du même nom");
        }
        let comprime = &fichier.comprime;
        for (taille, sha256) in [
            (fichier.taille, &fichier.sha256),
            (comprime.taille, &comprime.sha256),
        ] {
            if taille == 0 || taille > TAILLE_D_UN_FICHIER {
                return refuser("une taille impossible");
            }
            let chiffre = |o: u8| matches!(o, b'0'..=b'9' | b'a'..=b'f');
            if sha256.len() != 64 || !sha256.bytes().all(chiffre) {
                return refuser("une empreinte impossible");
            }
        }
    }
    if !fichiers.iter().any(|fichier| fichier.nom == EXE) {
        return refuser("il n'y a pas recif.exe");
    }
    Ok(manifeste)
}

/// Un nom que Windows range où l'on croit : ni dossier, ni flux, ni point final, ni périphérique, ni l'un des nôtres.
fn nom_sur(nom: &str) -> bool {
    let lettre = |o: u8| o.is_ascii_alphanumeric() || matches!(o, b'-' | b'_' | b'.');
    let (debut, extension) = nom.rsplit_once('.').unwrap_or((nom, ""));
    let permise = ["exe", "dll", "msix", "xml", "ps1", "json", "txt", "png"].contains(&extension);
    let racine = debut
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let numerote = |nom: &str| {
        let suite = racine.strip_prefix(nom);
        suite.is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit())
    };
    let peripherique =
        ["con", "prn", "aux", "nul"].contains(&&*racine) || numerote("com") || numerote("lpt");
    nom.len() <= 80
        && nom.bytes().all(lettre)
        && permise
        && !racine.is_empty()
        && !peripherique
        && !nom.eq_ignore_ascii_case("recif.json")
        && (nom == EXE || !nom.eq_ignore_ascii_case(EXE))
}

#[cfg(test)]
mod tests;
