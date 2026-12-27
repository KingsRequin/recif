//! Extraire une archive (R1700 à R1712) : un lecteur par format pousse ses entrées et leurs octets dans un [`Puits`], et le
//! seul qui écrive est l'[`Ecrivain`]. Aucun paquet d'archive n'ouvre un fichier en écriture (R1703).

use std::fmt;
use std::io::{self, Read};
use std::path::Path;
use std::time::SystemTime;

use recif_core::apercu::Jeton;
use recif_core::extraction::Bornes;
use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

use super::ecrire::{Avance, Ecrivain, Extrait};
use super::{EchecDExtraction, Format, rar_flux, sept, tar, zip};
use crate::source::Source;

/// Un mot de passe : jamais dans un journal ni dans `Debug`, et effacé de la mémoire avec son dernier porteur.
#[derive(Clone, Default)]
pub struct Secret(Option<String>);

impl Secret {
    /// Un mot de passe vide n'en est pas un.
    pub fn new(mot_de_passe: String) -> Self {
        Self(Some(mot_de_passe).filter(|mot| !mot.is_empty()))
    }

    pub(super) fn lire(&self) -> Option<&str> {
        self.0.as_deref()
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.0.is_some() {
            "Secret(…)"
        } else {
            "Secret(aucun)"
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Genre {
    Dossier,
    Fichier,
    /// Un fichier qui a le contenu d'un autre, déjà donné : une copie de RAR, un lien dur. `de` est le nom de cet autre dans
    /// l'archive, tel quel.
    Copie {
        de: String,
    },
    /// Un lien symbolique, une jonction ou un fichier spécial : jamais créé (R1708).
    Lien,
}

/// Ce que l'archive dit d'une entrée, tel quel : rien n'y est encore jugé.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entete {
    pub nom: String,
    pub genre: Genre,
    pub modifie: Option<SystemTime>,
}

/// Ce qui reçoit une archive à mesure qu'elle se lit. Une erreur rendue arrête la lecture, et la lecture rend cette erreur.
pub trait Puits {
    /// Le total que l'archive annonce, avant la première entrée, quand son format le dit.
    fn annoncer(&mut self, octets: u64);
    fn entree(&mut self, entete: &Entete) -> Result<(), EchecDExtraction>;
    /// Des octets de la dernière entrée.
    fn octets(&mut self, octets: &[u8]) -> Result<(), EchecDExtraction>;
    /// `octets` octets se sont décompressés pour rien (un en-tête, un lien, un flux caché) : ils comptent dans le taux.
    fn jeter(&mut self, octets: u64) -> Result<(), EchecDExtraction>;
    /// L'archive s'arrête sans sa marque de fin.
    fn fin_incertaine(&mut self);
}

/// Pousse le contenu de `source` dans `puits`. Un RAR se lit ici aussi, mais dans un processus à part (R1705) : voir
/// [`veut_un_enfant`].
pub fn lire(
    source: &Path,
    secret: &Secret,
    memoire_kio: u32,
    jeton: &Jeton,
    puits: &mut dyn Puits,
) -> Result<(), EchecDExtraction> {
    let lue = lire_selon_le_format(source, secret, memoire_kio, jeton, puits);
    // Une lecture coupée par le jeton ressemble à un fichier abîmé.
    if lue.is_err() && jeton.perime() {
        return Err(EchecDExtraction::Arrete);
    }
    lue
}

fn lire_selon_le_format(
    chemin: &Path,
    secret: &Secret,
    memoire_kio: u32,
    jeton: &Jeton,
    puits: &mut dyn Puits,
) -> Result<(), EchecDExtraction> {
    let ouvrir = || Source::ouvrir(chemin, jeton).map_err(|e| EchecDExtraction::en_lisant(&e));
    let mut source = ouvrir()?;
    let format = Format::de(chemin, &mut source).map_err(|e| EchecDExtraction::en_lisant(&e))?;
    if source.longueur() == 0 {
        return Err(EchecDExtraction::Abime);
    }
    match format {
        Format::Zip => zip::extraire(source, ouvrir()?, secret, puits),
        Format::SeptZ => sept::extraire(source, secret, memoire_kio, puits),
        Format::Tar(compression) => tar::extraire(
            compression.ouvrir(source, u64::MAX, memoire_kio, jeton),
            puits,
        ),
        Format::Rar => {
            // UnRAR ouvre le fichier lui-même.
            drop(source);
            rar_flux::lire(chemin, secret, memoire_kio, jeton, puits)
        }
        Format::Inconnu => Err(EchecDExtraction::Methode("format inconnu".to_owned())),
        Format::Menteur => Err(EchecDExtraction::Abime),
    }
}

/// Vrai si `source` doit se [`lire`] dans un processus enfant, dont les entrées vont à un [`Ecrivain`] du parent (R1705).
pub fn veut_un_enfant(source: &Path, jeton: &Jeton) -> Result<bool, EchecDExtraction> {
    let lu = |e: io::Error| EchecDExtraction::en_lisant(&e);
    let mut ouverte = Source::ouvrir(source, jeton).map_err(lu)?;
    Ok(Format::de(source, &mut ouverte).map_err(lu)? == Format::Rar)
}

/// Extrait `source` dans `provisoire`, un dossier qui existe et qui est vide. En cas d'échec, ce qui y est déjà écrit y reste :
/// l'appelant l'efface. Un RAR se refuse, hors des essais : il ne se lit pas dans ce processus ([`veut_un_enfant`]).
pub fn extraire(
    source: &Path,
    provisoire: &Path,
    bornes: &Bornes,
    secret: &Secret,
    jeton: &Jeton,
    avancee: &mut dyn FnMut(Avance),
) -> Result<Extrait, EchecDExtraction> {
    if cfg!(not(test)) && veut_un_enfant(source, jeton)? {
        let nom = "un RAR se lit dans un processus à part";
        return Err(EchecDExtraction::Methode(nom.to_owned()));
    }
    let mut ecrivain = Ecrivain::new(source, provisoire, bornes, jeton, avancee)?;
    lire(source, secret, bornes.memoire_kio, jeton, &mut ecrivain)?;
    ecrivain.finir()
}

/// Ce qui arrête une lecture.
pub(super) enum Arret {
    Lecture(io::Error),
    Puits(EchecDExtraction),
}

impl From<io::Error> for Arret {
    fn from(e: io::Error) -> Self {
        Self::Lecture(e)
    }
}

impl From<Arret> for EchecDExtraction {
    fn from(arret: Arret) -> Self {
        match arret {
            Arret::Lecture(e) => Self::en_lisant(&e),
            Arret::Puits(echec) => echec,
        }
    }
}

/// Pousse tout `lecteur` dans `puits`.
pub(super) fn copier(lecteur: &mut dyn Read, puits: &mut dyn Puits) -> Result<(), Arret> {
    vider(lecteur, |octets| puits.octets(octets))
}

/// Lit tout `lecteur` pour rien : ses octets comptent, et le jeton se consulte.
pub(super) fn jeter(lecteur: &mut dyn Read, puits: &mut dyn Puits) -> Result<(), Arret> {
    vider(lecteur, |octets| puits.jeter(octets.len() as u64))
}

fn vider(
    lecteur: &mut dyn Read,
    mut recevoir: impl FnMut(&[u8]) -> Result<(), EchecDExtraction>,
) -> Result<(), Arret> {
    let mut tampon = vec![0; 128 << 10];
    loop {
        match lecteur.read(&mut tampon) {
            Ok(0) => return Ok(()),
            Ok(lus) => recevoir(&tampon[..lus]).map_err(Arret::Puits)?,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(Arret::Lecture(e)),
        }
    }
}
