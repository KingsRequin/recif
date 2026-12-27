//! Un lieu qui n'est pas sur ce PC : un serveur, joint par SSH, ou un téléphone, joint par adb.
//!
//! Il ne se déguise jamais en chemin de Windows (R2200) : ses types n'ont ni `AsRef<Path>`, ni `From` vers un
//! `PathBuf`, et ne compilent donc pas là où un disque est attendu. Un nom y est une suite d'octets, dont la casse
//! compte ; seul [`noms`] le fait entrer dans une liste, et l'en fait sortir (R2201).
//!
//! Aucun `Debug` d'ici ne montre un hôte, un nom ou un chemin : ils n'iront pas au journal par mégarde. L'écran, lui,
//! prend `affiche` ou `texte`.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::signes::trompeurs;

pub mod adb;
pub mod apercu;
pub mod arrivee;
mod chemin;
pub mod commande;
pub mod connus;
pub mod copie;
mod demande;
pub mod docker;
mod element;
pub mod hotes;
pub mod noms;
pub mod ouvrable;
mod panne;
mod presse_papiers;
pub mod regles;
pub mod sftp;

pub use chemin::{CheminDistant, NomDistant, est_un_nom_provisoire, nom_provisoire};
pub use demande::{
    AEffacer, BilanDistant, Defaut, DemandeDistante, Manquant, Rapporte, Recense, SiPris, Venu,
};
pub use element::{EntreeDistante, Etat, Genre, Original, Place, Voulu};
pub use panne::Panne;
pub use presse_papiers::{OCTETS_AU_PLUS, Poses};

/// Le plus long nom d'hôte ou numéro de série qui se prenne.
const LONGUEUR_D_UN_HOTE: usize = 255;

/// Un serveur, par son alias de `~/.ssh/config` : c'est OpenSSH qui sait le reste. Il se donne à `ssh.exe` tel quel ;
/// un texte qui y serait lu comme une option, un motif ou une commande n'en est donc pas un (R2205).
/// Les crochets non plus : ils entourent un alias qui se lirait comme un disque (R2253).
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Alias(String);

impl Alias {
    pub fn new(texte: &str) -> Option<Self> {
        let defendu = |c: char| {
            c.is_whitespace() || c.is_control() || r#"*?!'`"$\;&<>|(){}[]/@#,"#.contains(c)
        };
        let bon = !texte.is_empty()
            && texte.len() <= LONGUEUR_D_UN_HOTE
            && !texte.starts_with('-')
            && !texte.contains(defendu)
            && !trompeurs(texte).any(|(_, trompe)| trompe);
        bon.then(|| Self(texte.to_owned()))
    }

    /// Pour l'écran et pour `ssh.exe` ; jamais pour le journal.
    pub fn texte(&self) -> &str {
        &self.0
    }
}

/// Un téléphone, par le numéro de série que lui donne adb. Celui d'un appareil joint en Wi-Fi peut porter des espaces.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Serie(String);

impl Serie {
    pub fn new(texte: &str) -> Option<Self> {
        let bon = !texte.trim().is_empty()
            && texte.len() <= LONGUEUR_D_UN_HOTE
            && !texte.contains(char::is_control);
        bon.then(|| Self(texte.to_owned()))
    }

    /// Pour adb ; ni pour l'écran, qui montre le nom de l'appareil, ni pour le journal.
    pub fn texte(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Alias {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("…")
    }
}

impl fmt::Debug for Serie {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("…")
    }
}

/// À qui parler.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Hote {
    Serveur(Alias),
    Telephone(Serie),
}

impl Hote {
    /// Tout ce que le journal peut en dire.
    pub fn genre(&self) -> &'static str {
        match self {
            Self::Serveur(_) => "un serveur",
            Self::Telephone(_) => "un téléphone",
        }
    }

    pub fn est_un_telephone(&self) -> bool {
        matches!(self, Self::Telephone(_))
    }
}

/// Un dossier ou un fichier d'un hôte. Deux lieux sont égaux octet par octet.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "LieuEcrit", into = "LieuEcrit")]
pub struct LieuDistant {
    pub hote: Hote,
    pub chemin: CheminDistant,
}

impl LieuDistant {
    /// Au même endroit du même hôte, l'élément `nom` de ce dossier.
    pub fn joindre(&self, nom: &NomDistant) -> Self {
        self.avec(self.chemin.joindre(nom))
    }

    /// Un autre chemin du même hôte.
    pub fn avec(&self, chemin: CheminDistant) -> Self {
        Self {
            hote: self.hote.clone(),
            chemin,
        }
    }

    pub fn parent(&self) -> Option<Self> {
        Some(self.avec(self.chemin.parent()?))
    }

    /// Ce que donne « Copier le chemin » : l'adresse au signe près, pour la coller ailleurs. `None` si elle n'est pas du
    /// texte, ou porte un signe de contrôle : collé dans un terminal, un retour à la ligne y lancerait la suite.
    pub fn a_copier(&self) -> Option<String> {
        let chemin = str::from_utf8(self.chemin.octets()).ok()?;
        (!chemin.contains(char::is_control)).then(|| self.avec_l_hote(chemin))
    }

    /// Ce que montre l'adresse : « serveur:/srv/x », ou « /sdcard/x ».
    pub fn affiche(&self) -> String {
        self.avec_l_hote(&self.chemin.affiche())
    }

    /// Un alias d'une lettre passerait pour un disque de Windows, et un alias à deux-points se lirait de deux façons :
    /// ceux-là se mettent entre crochets, comme pour `scp`.
    fn avec_l_hote(&self, chemin: &str) -> String {
        let Hote::Serveur(alias) = &self.hote else {
            return chemin.to_owned();
        };
        let alias = alias.texte();
        match alias.contains(':') || alias.len() == 1 {
            true => format!("[{alias}]:{chemin}"),
            false => format!("{alias}:{chemin}"),
        }
    }
}

/// Où peut être un onglet hors de ce PC. Seul un dossier connu a une adresse, et se retient dans la session.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Ailleurs {
    Dossier(LieuDistant),
    /// Le dossier de départ de cet hôte, tant qu'il ne l'a pas dit.
    Depart(Hote),
    /// Les conteneurs Docker de ce serveur : ni un dossier, ni une liste d'éléments.
    Docker(Alias),
    /// Plusieurs téléphones sont joints : lequel ?
    QuelTelephone,
}

impl Ailleurs {
    pub fn dossier(&self) -> Option<&LieuDistant> {
        match self {
            Self::Dossier(lieu) => Some(lieu),
            Self::Depart(_) | Self::Docker(_) | Self::QuelTelephone => None,
        }
    }

    /// `None` tant que le téléphone n'est pas choisi.
    pub fn hote(&self) -> Option<Hote> {
        match self {
            Self::Dossier(lieu) => Some(lieu.hote.clone()),
            Self::Depart(hote) => Some(hote.clone()),
            Self::Docker(alias) => Some(Hote::Serveur(alias.clone())),
            Self::QuelTelephone => None,
        }
    }

    /// Le serveur dont se montrent les conteneurs.
    pub fn docker(&self) -> Option<&Alias> {
        match self {
            Self::Docker(alias) => Some(alias),
            Self::Dossier(_) | Self::Depart(_) | Self::QuelTelephone => None,
        }
    }
}

impl From<LieuDistant> for Ailleurs {
    fn from(lieu: LieuDistant) -> Self {
        Self::Dossier(lieu)
    }
}

/// Un lieu tel qu'il s'écrit dans la session : `{ "serveur": …, "chemin": … }` ou `{ "telephone": …, "chemin": … }`. Un champ
/// venu d'une version suivante s'ignore : refusé, il ferait perdre toute la session (R3118).
#[derive(Serialize, Deserialize)]
struct LieuEcrit {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    serveur: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    telephone: Option<String>,
    chemin: OctetsEcrits,
}

/// Le texte d'un chemin, ou ses octets s'ils ne sont pas de l'UTF-8.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum OctetsEcrits {
    Texte(String),
    Octets(Vec<u8>),
}

impl OctetsEcrits {
    fn de(octets: Vec<u8>) -> Self {
        String::from_utf8(octets).map_or_else(|e| Self::Octets(e.into_bytes()), Self::Texte)
    }

    fn octets(self) -> Vec<u8> {
        match self {
            Self::Texte(texte) => texte.into_bytes(),
            Self::Octets(octets) => octets,
        }
    }
}

impl From<LieuDistant> for LieuEcrit {
    fn from(lieu: LieuDistant) -> Self {
        let chemin = OctetsEcrits::de(lieu.chemin.octets().to_vec());
        let (serveur, telephone) = match lieu.hote {
            Hote::Serveur(Alias(alias)) => (Some(alias), None),
            Hote::Telephone(Serie(serie)) => (None, Some(serie)),
        };
        Self {
            serveur,
            telephone,
            chemin,
        }
    }
}

impl TryFrom<LieuEcrit> for LieuDistant {
    /// Sans citer ce qui a été lu : l'erreur va au journal.
    type Error = &'static str;

    fn try_from(ecrit: LieuEcrit) -> Result<Self, Self::Error> {
        let hote = match (ecrit.serveur, ecrit.telephone) {
            (Some(alias), None) => Alias::new(&alias).map(Hote::Serveur),
            (None, Some(serie)) => Serie::new(&serie).map(Hote::Telephone),
            _ => None,
        };
        let octets = ecrit.chemin.octets();
        Ok(Self {
            hote: hote.ok_or("un hôte impossible")?,
            chemin: CheminDistant::new(&octets).ok_or("un chemin distant impossible")?,
        })
    }
}

#[cfg(test)]
mod regles_des_noms;
#[cfg(test)]
mod tests;
