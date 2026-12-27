//! Les jeux que les magasins disent installés : Steam, Epic, Xbox, GOG, EA et Ubisoft. Rien ne se lit
//! ici sur le disque ni dans le registre : leur contenu arrive en paramètre, et n'est pas cru sur parole.
//! Un fichier abîmé, un identifiant ou un dossier douteux écarte ce jeu-là, avec sa [`Raison`], jamais les autres.
//!
//! Un magasin déclare aussi des jeux qui ne sont plus là : [`releve`] ne garde que ceux dont le dossier est présent.

mod chemins;
pub mod ea;
pub mod epic;
pub mod gog;
mod lancement;
pub mod releve;
pub mod steam;
pub mod ubisoft;
mod vdf;
pub mod xbox;

pub use lancement::{
    ArticleEpic, Cible, ContenuEa, Galaxy, Lancement, LogicielXbox, Numero, NumeroSteam,
    ProgrammeChoisi, ProgrammeGog,
};

use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::apercu::texte::decoder;
use crate::chemin::CleDeChemin;

/// Au plus ces octets d'un fichier de magasin : les vrais font quelques Ko. Un lecteur s'arrête à un de plus.
pub const TAILLE_MAX: usize = 1024 * 1024;
/// Au plus ces octets d'un fichier XML (Xbox, EA) : forgé, il se lit en un temps qui croît comme le carré de sa
/// taille.
pub const XML_MAX: usize = 128 * 1024;
/// Au plus ces dossiers de jeux déclarés par un même fichier.
const DOSSIERS_MAX: usize = 64;
/// Un nom plus long, en caractères, se coupe.
const NOM_MAX: usize = 200;

/// D'où vient un jeu. L'ordre compte : un dossier que deux magasins déclarent revient au premier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Magasin {
    Steam,
    Epic,
    Xbox,
    Gog,
    Ea,
    Ubisoft,
}

impl Magasin {
    const TOUS: [Self; 6] = [
        Self::Steam,
        Self::Epic,
        Self::Xbox,
        Self::Gog,
        Self::Ea,
        Self::Ubisoft,
    ];

    /// Son nom dans les fichiers de Récif : il ne change jamais.
    pub fn cle(self) -> &'static str {
        match self {
            Self::Steam => "steam",
            Self::Epic => "epic",
            Self::Xbox => "xbox",
            Self::Gog => "gog",
            Self::Ea => "ea",
            Self::Ubisoft => "ubisoft",
        }
    }

    /// Celui que [`Self::cle`] nomme ainsi.
    pub fn de(cle: &str) -> Option<Self> {
        Self::TOUS.into_iter().find(|magasin| magasin.cle() == cle)
    }

    /// Son nom, à montrer.
    pub fn nom(self) -> &'static str {
        match self {
            Self::Steam => "Steam",
            Self::Epic => "Epic Games",
            Self::Xbox => "Xbox",
            Self::Gog => "GOG",
            Self::Ea => "EA",
            Self::Ubisoft => "Ubisoft",
        }
    }
}

/// Un jeu qu'un magasin dit installé.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Jeu {
    pub source: Magasin,
    /// Ne change pas d'un relevé à l'autre, et ne sert qu'à un jeu de ce magasin.
    pub id: String,
    pub nom: String,
    pub dossier: PathBuf,
    pub lancement: Lancement,
    /// Le programme dont prendre l'icône, si le magasin le dit : un `.exe` de `dossier`, qui peut manquer. Ce n'est
    /// pas ce qui lance le jeu.
    pub programme: Option<PathBuf>,
    /// Le magasin a une mise à jour à finir ; seul Steam l'écrit.
    pub a_mettre_a_jour: bool,
}

/// Pourquoi un jeu, ou un dossier de jeux, est écarté. Elle ne cite aucune valeur lue : elle peut aller au journal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Raison {
    /// Plus de [`TAILLE_MAX`], ou de [`XML_MAX`].
    TropGros,
    /// Plus de [`DOSSIERS_MAX`] : les suivants ne se lisent pas.
    TropDeDossiers,
    /// Ni le texte ni la forme attendus : vide, coupé, abîmé.
    Illisible,
    /// Ce champ est absent ou vide.
    Manque(&'static str),
    /// Ce champ est là, mais ne ressemble pas à ce qu'il doit être.
    Refuse(&'static str),
    /// Le magasin lui-même ne le dit pas installé en entier.
    PasInstalle,
    /// Un outil du magasin.
    Outil,
    /// Du contenu en plus d'un autre jeu.
    Contenu,
    /// Un autre jeu du même magasin est dans le même dossier : un seul se montre ([`un_par_dossier`]).
    MemeDossier,
}

impl fmt::Display for Raison {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TropGros => f.write_str("fichier trop gros"),
            Self::TropDeDossiers => f.write_str("trop de dossiers de jeux"),
            Self::Illisible => f.write_str("fichier illisible"),
            Self::Manque(champ) => write!(f, "{champ} absent"),
            Self::Refuse(champ) => write!(f, "{champ} refusé"),
            Self::PasInstalle => f.write_str("pas installé en entier"),
            Self::Outil => f.write_str("outil du magasin"),
            Self::Contenu => f.write_str("contenu d'un autre jeu"),
            Self::MemeDossier => f.write_str("plusieurs jeux dans un même dossier, un seul montré"),
        }
    }
}

/// Ce que le disque dit du dossier d'un jeu qui n'est pas absent, du plus sûr au moins sûr.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Presence {
    Presente,
    /// Son disque ou son magasin n'a pas pu le redire, mais le dossier y était la dernière fois.
    Retenue,
    /// Son disque ne répond pas, et on ne l'y a jamais vu : son magasin le déclare peut-être à tort.
    PasSue,
}

/// Un dossier, une fiche : le premier magasin l'emporte, dans l'ordre de [`Magasin`]. Un même jeu d'un même magasin
/// n'en a qu'une aussi : la présence la plus sûre, puis le premier donné. Un jeu au dossier absent n'a rien à faire
/// ici, il ferait taire un jeu bien là. `lire` donne le jeu d'une valeur, et sa présence.
fn un_par_dossier<T>(mut jeux: Vec<T>, lire: impl Fn(&T) -> (&Jeu, Presence)) -> Vec<T> {
    jeux.sort_by_key(|un| {
        let (jeu, presence) = lire(un);
        (jeu.source, presence)
    });
    let mut dossiers = HashSet::new();
    let mut ids = HashSet::new();
    jeux.retain(|un| {
        let (jeu, _) = lire(un);
        dossiers.insert(CleDeChemin::des_composants(&jeu.dossier))
            && ids.insert((jeu.source, jeu.id.clone()))
    });
    jeux
}

/// Le texte d'un fichier de magasin, quel que soit son encodage, s'il ne dépasse pas `max` octets.
fn texte(octets: &[u8], max: usize) -> Result<String, Raison> {
    if octets.len() > max {
        return Err(Raison::TropGros);
    }
    let (texte, _) = decoder(octets).ok_or(Raison::Illisible)?;
    // Un magasin tué pendant qu'il écrit laisse un fichier vide.
    if texte.trim().is_empty() {
        return Err(Raison::Illisible);
    }
    Ok(texte)
}

/// La valeur de ce champ, telle quelle : un dossier peut commencer par une espace. Blanche, elle manque.
fn champ<'a>(nom: &'static str, valeur: Option<&'a str>) -> Result<&'a str, Raison> {
    let valeur = valeur.filter(|valeur| !valeur.trim().is_empty());
    valeur.ok_or(Raison::Manque(nom))
}

/// Le nom à montrer, sur une seule ligne : celui du magasin, à défaut celui du dossier, à défaut son chemin.
fn nom_lisible(nom: Option<&str>, dossier: &Path) -> String {
    let sur_une_ligne = |texte: &str| {
        let texte = texte.replace(char::is_control, " ");
        let mots: Vec<&str> = texte.split_whitespace().collect();
        let nom: String = mots.join(" ").chars().take(NOM_MAX).collect();
        (!nom.is_empty()).then_some(nom)
    };
    nom.and_then(sur_une_ligne)
        .or_else(|| sur_une_ligne(&dossier.file_name()?.to_string_lossy()))
        .or_else(|| sur_une_ligne(&dossier.to_string_lossy()))
        .unwrap_or_default()
}

#[cfg(test)]
mod regles;
#[cfg(test)]
mod tests;
