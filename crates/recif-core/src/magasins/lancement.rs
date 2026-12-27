//! Comment un jeu se lance. Un identifiant vient d'un fichier que n'importe quel programme peut écrire, et finit
//! dans une adresse ou sur une ligne de commande : chacun a son type, qui ne se fabrique qu'en passant sa
//! vérification. Un [`Lancement`] ne peut donc rien dire d'autre que « lance ce jeu ».

use std::fmt::{self, Display};
use std::num::{NonZeroU32, NonZeroU64};
use std::path::{Path, PathBuf};
use std::str::FromStr;

use sha2::{Digest, Sha256};

use super::Magasin;
use super::chemins::{chemin_entier, dossier_de_jeu, exe_du_dossier};
use crate::chemin::meme_chemin;

mod ecrit;

pub(super) use ecrit::LancementEcrit;

/// Le plus long identifiant admis : les vrais tiennent en une cinquantaine de caractères.
const LONGUEUR_MAX: usize = 128;

/// Comment lancer un jeu, selon son magasin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lancement {
    Steam(NumeroSteam),
    Epic(ArticleEpic),
    Xbox(LogicielXbox),
    Gog(ProgrammeGog),
    /// Par GOG Galaxy, quand le programme seul ne suffit pas.
    Galaxy(Galaxy),
    Ea(ContenuEa),
    Ubisoft(Numero),
}

/// Ce qu'il faut demander à Windows. Se tire d'un [`Lancement`] : ne jamais lancer une cible venue d'ailleurs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cible {
    /// Une adresse que le magasin a enregistrée dans Windows.
    Adresse(String),
    /// L'identifiant d'une application de Windows (AUMID).
    Application(String),
    Programme {
        programme: PathBuf,
        /// Un par élément, sans guillemets : à citer sur la ligne de commande.
        arguments: Vec<String>,
        /// Son dossier de travail.
        dossier: PathBuf,
    },
}

impl Lancement {
    /// Le magasin dont il lance un jeu.
    pub fn magasin(&self) -> Magasin {
        match self {
            Self::Steam(_) => Magasin::Steam,
            Self::Epic(_) => Magasin::Epic,
            Self::Xbox(_) => Magasin::Xbox,
            Self::Gog(_) | Self::Galaxy(_) => Magasin::Gog,
            Self::Ea(_) => Magasin::Ea,
            Self::Ubisoft(_) => Magasin::Ubisoft,
        }
    }

    /// L'identifiant du jeu chez son magasin ; `None` si le programme de GOG se lance sans le dire.
    pub(super) fn id(&self) -> Option<String> {
        Some(match self {
            Self::Steam(jeu) => jeu.to_string(),
            Self::Epic(article) => article.to_string(),
            Self::Xbox(logiciel) => logiciel.famille().to_owned(),
            Self::Gog(_) => return None,
            Self::Galaxy(galaxy) => galaxy.jeu.to_string(),
            Self::Ea(contenu) => contenu.to_string(),
            Self::Ubisoft(jeu) => jeu.to_string(),
        })
    }

    pub fn cible(&self) -> Cible {
        match self {
            Self::Steam(jeu) => Cible::Adresse(format!("steam://rungameid/{jeu}")),
            Self::Epic(article) => {
                let ArticleEpic {
                    espace,
                    article,
                    application,
                } = article;
                Cible::Adresse(format!(
                    "com.epicgames.launcher://apps/{espace}%3A{article}%3A{application}\
                     ?action=launch&silent=true"
                ))
            }
            Self::Xbox(logiciel) => {
                Cible::Application(format!("{}!{}", logiciel.famille, logiciel.application))
            }
            Self::Gog(ProgrammeGog(programme)) => programme_seul(programme, Vec::new()),
            Self::Galaxy(galaxy) => {
                let arguments = vec![
                    "/launchViaAutostart".into(),
                    format!("/gameId={}", galaxy.jeu),
                    "/command=runGame".into(),
                    format!("/path={}", galaxy.dossier.display()),
                ];
                programme_seul(&galaxy.client, arguments)
            }
            Self::Ea(contenu) => {
                Cible::Adresse(format!("origin2://game/launch?offerIds={contenu}"))
            }
            Self::Ubisoft(jeu) => Cible::Adresse(format!("uplay://launch/{jeu}/0")),
        }
    }
}

/// Un programme lancé dans son propre dossier.
fn programme_seul(programme: &Path, arguments: Vec<String>) -> Cible {
    Cible::Programme {
        programme: programme.to_path_buf(),
        arguments,
        dossier: programme.parent().unwrap_or(programme).to_path_buf(),
    }
}

/// Vrai si `texte` commence par une lettre ou un chiffre, sans accent, et n'a ensuite rien d'autre que cela et les
/// caractères `permis`. Rien d'autre n'a de sens dans un identifiant, et tout le reste peut en avoir un ailleurs.
fn est_un_identifiant(texte: &str, permis: &str) -> bool {
    texte.len() <= LONGUEUR_MAX
        && texte.starts_with(|c: char| c.is_ascii_alphanumeric())
        && (texte.chars()).all(|c| c.is_ascii_alphanumeric() || permis.contains(c))
}

/// Un nombre écrit en chiffres seuls : `parse` accepterait un « + » devant.
fn chiffres<N: FromStr>(texte: &str) -> Option<N> {
    let rien_d_autre = texte.bytes().all(|o| o.is_ascii_digit());
    rien_d_autre.then(|| texte.parse().ok()).flatten()
}

/// Un identifiant fait de chiffres seuls (GOG, Ubisoft).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Numero(NonZeroU64);

impl Numero {
    pub fn lire(texte: &str) -> Option<Self> {
        chiffres(texte).map(Self)
    }
}

impl Display for Numero {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Un jeu de Steam. Il tient sur 32 bits : au-delà, `steam://rungameid/` lance un raccourci « non Steam »,
/// c'est-à-dire n'importe quel programme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NumeroSteam(NonZeroU32);

impl NumeroSteam {
    pub fn lire(texte: &str) -> Option<Self> {
        chiffres(texte).map(Self)
    }
}

impl Display for NumeroSteam {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Un article du catalogue d'Epic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArticleEpic {
    espace: String,
    article: String,
    application: String,
}

impl ArticleEpic {
    /// `CatalogNamespace`, `CatalogItemId` et `AppName`.
    pub fn lire(espace: &str, article: &str, application: &str) -> Option<Self> {
        let surs = [espace, article, application]
            .iter()
            .all(|partie| est_un_identifiant(partie, "-_."));
        surs.then(|| Self {
            espace: espace.to_owned(),
            article: article.to_owned(),
            application: application.to_owned(),
        })
    }
}

impl Display for ArticleEpic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}:{}", self.espace, self.article, self.application)
    }
}

/// Les chiffres en base 32 d'une famille de paquet, et combien elle en a.
const CHIFFRES_32: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
const LONGUEUR_D_EMPREINTE: usize = 13;

/// Un logiciel de Xbox ou du Microsoft Store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogicielXbox {
    famille: String,
    application: String,
}

impl LogicielXbox {
    /// Le nom et l'éditeur du paquet, puis l'identifiant de son application. L'éditeur est un texte libre : il ne
    /// sert que par son empreinte.
    pub fn lire(nom: &str, editeur: &str, application: &str) -> Option<Self> {
        let surs = est_un_identifiant(nom, "-.")
            && est_un_identifiant(application, ".")
            && !editeur.is_empty();
        surs.then(|| Self {
            famille: format!("{nom}_{}", empreinte_de_l_editeur(editeur)),
            application: application.to_owned(),
        })
    }

    /// Le même, d'après la famille que [`Self::famille`] a rendue.
    fn de_la_famille(famille: &str, application: &str) -> Option<Self> {
        let (nom, empreinte) = famille.rsplit_once('_')?;
        let surs = est_un_identifiant(nom, "-.")
            && est_un_identifiant(application, ".")
            && empreinte.len() == LONGUEUR_D_EMPREINTE
            && empreinte.bytes().all(|o| CHIFFRES_32.contains(&o));
        surs.then(|| Self {
            famille: famille.to_owned(),
            application: application.to_owned(),
        })
    }

    /// Sa famille de paquet, unique dans Windows.
    pub fn famille(&self) -> &str {
        &self.famille
    }
}

/// L'éditeur tel que Windows l'abrège dans une famille de paquet : les 64 premiers bits du SHA-256 de son nom en
/// UTF-16, et un zéro, en 13 chiffres de base 32.
fn empreinte_de_l_editeur(editeur: &str) -> String {
    let utf16: Vec<u8> = editeur.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let debut = Sha256::digest(&utf16).into_iter().take(8);
    let bits = debut.fold(0, |bits: u128, octet| bits << 8 | u128::from(octet)) << 1;
    (0..LONGUEUR_D_EMPREINTE)
        .rev()
        .map(|rang| char::from(CHIFFRES_32[(bits >> (rang * 5) & 31) as usize]))
        .collect()
}

/// Un contenu d'EA.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContenuEa(String);

impl ContenuEa {
    /// Un numéro, ou une forme plus ancienne (`OFB-EAST:1234`).
    pub fn lire(texte: &str) -> Option<Self> {
        est_un_identifiant(texte, "-_.:").then(|| Self(texte.to_owned()))
    }
}

impl Display for ContenuEa {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Le programme d'un jeu, dans son dossier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgrammeGog(PathBuf);

impl ProgrammeGog {
    /// Un `.exe` de `dossier` ou d'un de ses sous-dossiers.
    pub fn lire(chemin: &str, dossier: &Path) -> Option<Self> {
        exe_du_dossier(chemin_entier(chemin)?, dossier).map(Self)
    }
}

/// Un jeu que GOG Galaxy lance lui-même.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Galaxy {
    client: PathBuf,
    jeu: Numero,
    dossier: PathBuf,
}

impl Galaxy {
    /// Le chemin de `GalaxyClient.exe`, et le dossier du jeu.
    pub fn lire(client: &str, jeu: Numero, dossier: &str) -> Option<Self> {
        let client = chemin_entier(client)?;
        if !meme_chemin(client.file_name()?, "GalaxyClient.exe") {
            return None;
        }
        Some(Self {
            client,
            jeu,
            dossier: dossier_de_jeu(dossier)?,
        })
    }
}

/// Le programme que l'utilisateur a choisi pour un jeu qu'aucun magasin ne lance. Un `.exe` seulement : Windows
/// confierait un `.bat` à son interpréteur de commandes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgrammeChoisi(PathBuf);

impl ProgrammeChoisi {
    /// `None` si ce n'est pas le chemin entier d'un `.exe`.
    pub fn lire(chemin: &Path) -> Option<Self> {
        let exe = (chemin.extension()).is_some_and(|e| e.eq_ignore_ascii_case("exe"));
        (exe && chemin.is_absolute()).then(|| Self(chemin.to_path_buf()))
    }

    pub fn chemin(&self) -> &Path {
        &self.0
    }

    /// Dans son propre dossier, sans argument.
    pub fn cible(&self) -> Cible {
        programme_seul(&self.0, Vec::new())
    }
}

#[cfg(test)]
mod tests;
