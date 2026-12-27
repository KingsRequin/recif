//! La réponse d'Everything (`EVERYTHING_IPC_LIST2`), lue octet par octet : elle vient d'un autre
//! programme, et rien n'y est cru avant d'être vérifié.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;

use recif_core::entree::{DateLocale, attr};

use super::Erreur;
use super::message::CHAMPS;
use crate::temps::date_locale;

/// Ce qu'une requête a trouvé.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Reponse {
    /// Tout ce qui correspond, même au-delà de la limite demandée.
    pub total: u32,
    pub trouves: Vec<Trouve>,
}

/// Un élément trouvé, tel que l'index le connaît : il a pu changer depuis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trouve {
    pub chemin: PathBuf,
    pub est_dossier: bool,
    /// `None` si l'index ne la connaît pas.
    pub taille: Option<u64>,
    /// Dernière modification, en millisecondes Unix UTC ; celle d'une date absente (1601) si l'index ne
    /// la connaît pas.
    pub modifie_ms: i64,
    /// La même, en heure locale.
    pub modifie: DateLocale,
    /// Bits `FILE_ATTRIBUTE_*`.
    pub attributs: u32,
}

/// Lit une réponse entière. Un nombre qui sort du tampon, un champ absent ou de trop : elle est abîmée.
pub(super) fn lire(tampon: &[u8]) -> Result<Reponse, Erreur> {
    let mut entete = Lecteur(tampon);
    let total = entete.u32()?;
    let nombre = entete.u32()?;
    let _premier = entete.u32()?;
    let champs = entete.u32()?;
    let _tri = entete.u32()?;
    if champs != CHAMPS || nombre > total {
        return Err(Erreur::Abime);
    }
    let taille_des_fiches = (nombre as usize).checked_mul(8).ok_or(Erreur::Abime)?;
    let mut fiches = Lecteur(entete.prendre(taille_des_fiches)?);
    // Chaque résultat a ses propres données : ensemble, elles tiennent dans ce qui suit les fiches. Sans
    // cela, des résultats qui se les partagent feraient réserver bien plus que le tampon.
    let mut place = entete.0.len();
    let mut trouves = Vec::with_capacity(nombre as usize);
    for _ in 0..nombre {
        let drapeaux = fiches.u32()?;
        let debut = fiches.u32()? as usize;
        let mut donnees = Lecteur(tampon.get(debut..).ok_or(Erreur::Abime)?);
        let avant = donnees.0.len();
        let trouve = lire_un(drapeaux, &mut donnees)?;
        let lus = avant - donnees.0.len();
        place = place.checked_sub(lus).ok_or(Erreur::Abime)?;
        trouves.extend(trouve);
    }
    Ok(Reponse { total, trouves })
}

/// `EVERYTHING_IPC_FOLDER`.
const DOSSIER: u32 = 1;

/// Un résultat, dans l'ordre de [`CHAMPS`] ; `None` pour une racine de disque, qu'Everything nomme « C: ».
fn lire_un(drapeaux: u32, donnees: &mut Lecteur) -> Result<Option<Trouve>, Erreur> {
    let longueur = donnees.u32()? as usize;
    let octets = longueur.checked_mul(2).ok_or(Erreur::Abime)?;
    let (octets, _) = donnees.prendre(octets)?.as_chunks();
    let unites: Vec<u16> = octets.iter().map(|&u| u16::from_le_bytes(u)).collect();
    let fin = donnees.nombre()?;
    if unites.contains(&0) || u16::from_le_bytes(fin) != 0 {
        return Err(Erreur::Abime);
    }
    let taille = i64::from_le_bytes(donnees.nombre()?);
    let date = u64::from_le_bytes(donnees.nombre()?);
    let attributs = donnees.u32()?;

    let chemin = PathBuf::from(OsString::from_wide(&unites));
    // « C: » joint à un dossier désignerait le dossier courant du disque : ni racine, ni chemin incomplet.
    if !chemin.is_absolute() || chemin.parent().is_none() {
        return Ok(None);
    }
    let est_dossier = drapeaux & DOSSIER != 0;
    // Ce que l'index ne connaît pas a tous ses bits à 1.
    let attributs = match attributs {
        u32::MAX if est_dossier => attr::DOSSIER,
        u32::MAX => 0,
        connus => connus,
    };
    let date = if date == u64::MAX { 0 } else { date };
    let (modifie_ms, modifie) = date_locale(date);
    Ok(Some(Trouve {
        chemin,
        est_dossier,
        taille: u64::try_from(taille).ok(),
        modifie_ms,
        modifie,
        attributs,
    }))
}

/// Ce qui reste à lire.
struct Lecteur<'a>(&'a [u8]);

impl<'a> Lecteur<'a> {
    fn prendre(&mut self, octets: usize) -> Result<&'a [u8], Erreur> {
        let (lus, reste) = self.0.split_at_checked(octets).ok_or(Erreur::Abime)?;
        self.0 = reste;
        Ok(lus)
    }

    fn nombre<const N: usize>(&mut self) -> Result<[u8; N], Erreur> {
        let (lus, reste) = self.0.split_first_chunk().ok_or(Erreur::Abime)?;
        self.0 = reste;
        Ok(*lus)
    }

    fn u32(&mut self) -> Result<u32, Erreur> {
        self.nombre().map(u32::from_le_bytes)
    }
}

#[cfg(test)]
mod tests;
