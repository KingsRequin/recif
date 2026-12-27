//! D'où vient une version neuve, et comment elle se prépare (R3001) : tout se télécharge et se vérifie dans le dossier de la
//! mise à jour, sans toucher au Récif installé. Coupé, cela repart de zéro.

mod dossier;
mod github;
mod reseau;

use std::fmt;
use std::fs::{self, File};
use std::io::{self, BufReader, Write};
use std::path::{Path, PathBuf};

use lzma_rust2::XzReader;

pub use dossier::Dossier;
pub use github::{DEPOT, GitHub, page_de_telechargement};

use crate::disque::{self, Ecriture, NEUF, a_cote};
use crate::epreuve;
use crate::lieux::Lieux;
use crate::manifeste::{
    self, EXE, Fichier, LECTEUR, Manifeste, Refus, TAILLE_DE_LA_SIGNATURE, Version,
};

/// Le manifeste d'une version, et sa signature, qui prend sa place en dernier : à elle seule, elle dit que tout est là.
pub const MANIFESTE: &str = "recif.json";
pub const SIGNATURE: &str = "recif.json.minisig";
/// Ce qui doit rester libre une fois tout posé.
const MARGE: u64 = 200 * 1024 * 1024;
/// Ce que la décompression peut prendre de mémoire : un dictionnaire de 16 Mio et de quoi s'en servir.
const MEMOIRE_KIO: u32 = 20 * 1024;

/// Ce qu'une source propose, encore cru par personne.
#[derive(Clone, Debug)]
pub struct Offre {
    /// La version sous laquelle elle est rangée.
    pub etiquette: Version,
    pub manifeste: Vec<u8>,
    /// Une signature, ou deux à la suite.
    pub signature: String,
}

pub trait Source {
    /// La dernière version, si elle n'est pas `actuelle` ni plus ancienne ; `None` : rien de neuf, ou plus rien.
    /// [`Panne::Absent`] : elle est annoncée, mais son manifeste n'y est plus.
    fn derniere(&self, actuelle: Version) -> Result<Option<Offre>, Panne>;
    /// Verse les octets comprimés de ce fichier de la version `version`. Celui qui reçoit s'arrête à la taille promise.
    fn prendre(&self, version: Version, quoi: &Fichier, vers: &mut dyn Write) -> Result<(), Panne>;
}

/// Pourquoi aucune version n'est prête.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Panne {
    RienDeNeuf,
    /// Elle a déjà été essayée ici, et n'a pas tenu.
    DejaRefusee(Version),
    /// Rien n'en est gardé.
    Refusee(Refus),
    /// Il manque ces octets sur le disque.
    DisquePlein(u64),
    /// Pas de réseau, ou la source ne répond pas comme il faut.
    Reseau(String),
    /// La source répond qu'il n'y a rien à cette adresse.
    Absent,
    Disque(String),
}

impl fmt::Display for Panne {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RienDeNeuf => f.write_str("rien de neuf"),
            Self::DejaRefusee(version) => write!(f, "la version {version} n'a pas tenu ici"),
            Self::Refusee(refus) => refus.fmt(f),
            Self::DisquePlein(_) => f.write_str("il n'y a pas assez de place sur le disque"),
            Self::Reseau(quoi) => write!(f, "le réseau ne répond pas : {quoi}"),
            Self::Absent => f.write_str("la version n'est plus là où elle était"),
            Self::Disque(quoi) => write!(f, "le disque a refusé : {quoi}"),
        }
    }
}

impl Panne {
    /// Ce qui se montre à l'utilisateur : ce qui se passe, et ce qu'il peut y faire. Le détail ([`fmt::Display`]) va au
    /// journal.
    pub fn en_clair(&self) -> &'static str {
        match self {
            Self::RienDeNeuf | Self::Refusee(Refus::PasPlusRecente(_)) => "il n'y a rien de neuf",
            Self::DejaRefusee(_) => "la nouvelle version n'a pas démarré sur ce PC",
            Self::Refusee(
                Refus::Signature | Refus::Illisible(_) | Refus::Etiquette(_) | Refus::Fichier(_),
            ) => "le téléchargement n'est pas sûr, rien n'a été installé",
            Self::DisquePlein(_) => PLUS_DE_PLACE,
            Self::Reseau(_) => "il n'y a pas de réseau",
            Self::Absent => "la nouvelle version n'est plus proposée",
            Self::Disque(_) => FICHIER_REFUSE,
        }
    }
}

pub(crate) const PLUS_DE_PLACE: &str = "le disque est trop plein. Libère de la place";
pub(crate) const FICHIER_REFUSE: &str =
    "Windows a refusé un fichier. Redémarre le PC si ça continue";

impl From<io::Error> for Panne {
    fn from(erreur: io::Error) -> Self {
        match erreur.kind() {
            io::ErrorKind::StorageFull => Self::DisquePlein(0),
            _ => Self::Disque(erreur.to_string()),
        }
    }
}

impl From<Refus> for Panne {
    fn from(refus: Refus) -> Self {
        Self::Refusee(refus)
    }
}

/// Un fichier prêt à se poser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct APoser {
    pub nom: String,
    pub source: PathBuf,
    /// Celle qu'il doit avoir ; `None` : il vient de ce PC.
    pub empreinte: Option<String>,
}

/// Une version entière, prête à prendre la place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prete {
    pub version: Version,
    pub fichiers: Vec<APoser>,
    /// Compilée sur ce PC : ni signée, ni jamais refusée.
    pub locale: bool,
}

impl Prete {
    /// Ces programmes compilés ici, pour `scripts/install.ps1`. Le nom de chacun est celui de son fichier ; l'un d'eux est
    /// `recif.exe`.
    pub fn d_ici(version: Version, fichiers: &[PathBuf]) -> io::Result<Self> {
        let un = |source: &PathBuf| {
            let nom = source.file_name().and_then(|nom| nom.to_str());
            let nom = nom
                .ok_or_else(|| io::Error::other("un fichier sans nom"))?
                .to_owned();
            let (source, empreinte) = (source.clone(), None);
            Ok(APoser {
                nom,
                source,
                empreinte,
            })
        };
        let prete = Self {
            version,
            fichiers: fichiers.iter().map(un).collect::<io::Result<_>>()?,
            locale: true,
        };
        if prete.fichier(EXE).is_none() {
            return Err(io::Error::other("il manque recif.exe"));
        }
        Ok(prete)
    }

    /// Celle qui a déjà été préparée ; sa signature se vérifie de nouveau.
    pub fn retrouver(lieux: &Lieux) -> Option<Self> {
        let noms = disque::noms(&lieux.maj);
        let versions = noms.iter().filter_map(|nom| nom.parse().ok());
        let mut prets: Vec<Self> = versions
            .filter_map(|version| Self::rangee(lieux, version))
            .collect();
        prets.sort_by_key(|prete| prete.version);
        prets.pop()
    }

    fn rangee(lieux: &Lieux, version: Version) -> Option<Self> {
        let dossier = lieux.telechargee(version);
        let signature = fs::read_to_string(dossier.join(SIGNATURE)).ok()?;
        let octets = fs::read(dossier.join(MANIFESTE)).ok()?;
        let manifeste = manifeste::lire(&octets, &signature, &lieux.cles, lieux.actuelle).ok()?;
        if manifeste.version != version || epreuve::est_refusee(lieux, version) {
            return None;
        }
        let entiere = manifeste.fichiers.iter().all(|fichier| {
            let taille = fs::metadata(dossier.join(&fichier.nom)).map(|lu| lu.len());
            taille.is_ok_and(|taille| taille == fichier.taille) || deja_la(lieux, fichier)
        });
        entiere.then(|| Self::du_manifeste(manifeste, &dossier))
    }

    fn du_manifeste(manifeste: Manifeste, dossier: &Path) -> Self {
        let fichiers = manifeste.fichiers.into_iter().map(|fichier| APoser {
            source: dossier.join(&fichier.nom),
            empreinte: Some(fichier.sha256),
            nom: fichier.nom,
        });
        Self {
            version: manifeste.version,
            fichiers: fichiers.collect(),
            locale: false,
        }
    }

    pub(crate) fn fichier(&self, nom: &str) -> Option<&APoser> {
        self.fichiers.iter().find(|fichier| fichier.nom == nom)
    }
}

/// Le lecteur vidéo de ce nom est à côté du Récif installé : il ne se télécharge pas une seconde fois.
fn deja_la(lieux: &Lieux, fichier: &Fichier) -> bool {
    fichier.nom.starts_with(LECTEUR) && disque::present(&lieux.programme.join(&fichier.nom))
}

/// Demande la dernière version, la vérifie et la télécharge. Rien ne change pour le Récif installé.
pub fn preparer(source: &dyn Source, lieux: &Lieux) -> Result<Prete, Panne> {
    let offre = match source.derniere(lieux.actuelle) {
        Ok(Some(offre)) => offre,
        // Celle qui attendait a été retirée.
        retiree @ (Ok(None) | Err(Panne::Absent)) => {
            epreuve::oublier_les_telechargements(lieux, |_| false);
            return Err(retiree.err().unwrap_or(Panne::RienDeNeuf));
        }
        Err(panne) => return Err(panne),
    };
    let manifeste = manifeste::lire(
        &offre.manifeste,
        &offre.signature,
        &lieux.cles,
        lieux.actuelle,
    )?;
    let version = manifeste.version;
    if version != offre.etiquette {
        return Err(Refus::Etiquette(version).into());
    }
    if epreuve::est_refusee(lieux, version) {
        return Err(Panne::DejaRefusee(version));
    }
    if let Some(prete) = Prete::rangee(lieux, version) {
        return Ok(prete);
    }
    disque::creer_dossier(&lieux.maj)?;
    let a_prendre: Vec<&Fichier> = manifeste
        .fichiers
        .iter()
        .filter(|fichier| !deja_la(lieux, fichier))
        .collect();
    // Les autres versions, jamais posées, ne serviront plus.
    epreuve::oublier_les_telechargements(lieux, |_| false);
    verifier_la_place(lieux, &a_prendre)?;
    let dossier = lieux.telechargee(version);
    disque::creer_dossier(&dossier)?;
    let tout = || -> Result<(), Panne> {
        for fichier in &a_prendre {
            prendre(source, version, fichier, &dossier.join(&fichier.nom))?;
        }
        disque::poser_octets(&dossier.join(MANIFESTE), &offre.manifeste)?;
        disque::poser_octets(&dossier.join(SIGNATURE), offre.signature.as_bytes())?;
        Ok(())
    };
    tout().inspect_err(|_| {
        let _ = disque::effacer_dossier(&dossier);
    })?;
    Ok(Prete::du_manifeste(manifeste, &dossier))
}

/// Juste avant de la poser : cette version est-elle encore celle que la source propose ? Retirée, dépassée ou sans son
/// manifeste, elle s'efface. Sans réponse, elle reste : elle est signée, et un PC sans réseau n'a pas à attendre.
pub fn encore_proposee(source: &dyn Source, lieux: &Lieux, version: Version) -> bool {
    let proposee = match source.derniere(lieux.actuelle) {
        Ok(offre) => offre.is_some_and(|offre| offre.etiquette == version),
        Err(Panne::Absent) => false,
        Err(_) => true,
    };
    if !proposee {
        epreuve::oublier_les_telechargements(lieux, |autre| autre != version);
    }
    proposee
}

/// Tout existe deux fois au moment de l'échange : téléchargé, et à sa place ; et la version d'avant reste. Un seul fichier à
/// la fois est là aussi sous sa forme comprimée.
fn verifier_la_place(lieux: &Lieux, a_prendre: &[&Fichier]) -> Result<(), Panne> {
    let telecharges: u64 = a_prendre.iter().map(|fichier| fichier.taille).sum();
    let installe = fs::metadata(lieux.exe()).map_or(0, |lu| lu.len());
    let comprimes = a_prendre.iter().map(|fichier| fichier.comprime.taille);
    let voulus = telecharges * 2 + comprimes.max().unwrap_or(0) + installe + MARGE;
    let libres = disque::place_libre(&lieux.maj)?;
    if libres < voulus {
        return Err(Panne::DisquePlein(voulus - libres));
    }
    Ok(())
}

/// Le fichier comprimé s'écrit et se vérifie d'abord : rien ne se décompresse qui ne soit signé. Puis ce qu'il contient.
pub(crate) fn prendre(
    source: &dyn Source,
    version: Version,
    fichier: &Fichier,
    cible: &Path,
) -> Result<(), Panne> {
    let refus = || Refus::Fichier(fichier.nom.clone());
    let envoye = a_cote(cible, ".xz");
    let comprime = (fichier.comprime.taille, &*fichier.comprime.sha256);
    let juste = recevoir(&envoye, comprime, |vers| {
        source.prendre(version, fichier, vers)
    })?;
    if !juste {
        return Err(refus().into());
    }
    let neuf = a_cote(cible, NEUF);
    let juste = recevoir(&neuf, (fichier.taille, &*fichier.sha256), |vers| {
        let lu = BufReader::new(File::open(&envoye)?);
        let mut contenu = XzReader::new_mem_limit(lu, false, MEMOIRE_KIO);
        // Une erreur d'écriture, `recevoir` la retrouve.
        io::copy(&mut contenu, vers).map_err(|_| refus())?;
        Ok(())
    })?;
    if !juste {
        return Err(refus().into());
    }
    disque::prendre_la_place(&neuf, cible)?;
    // Tenu, il partira avec le dossier.
    let _ = disque::effacer(&envoye);
    Ok(())
}

/// Écrit dans `cible` ce que `verser` donne, sans dépasser la taille promise. Vrai s'il a cette taille et cette empreinte.
fn recevoir(
    cible: &Path,
    (taille, sha256): (u64, &str),
    verser: impl FnOnce(&mut dyn Write) -> Result<(), Panne>,
) -> Result<bool, Panne> {
    let mut borne = Borne {
        ecriture: Ecriture::nouvelle(cible)?,
        taille,
        erreur: None,
    };
    let verse = verser(&mut borne);
    // Celle du disque, que l'autre bout a pu prendre pour une panne à lui.
    if let Some(erreur) = borne.erreur {
        return Err(erreur);
    }
    verse?;
    Ok(borne.ecriture.ecrits() == taille && borne.ecriture.finir()? == sha256)
}

/// N'écrit jamais plus que la taille promise.
struct Borne {
    ecriture: Ecriture,
    taille: u64,
    erreur: Option<Panne>,
}

impl Write for Borne {
    fn write(&mut self, octets: &[u8]) -> io::Result<usize> {
        if self.ecriture.ecrits() + octets.len() as u64 > self.taille {
            self.erreur = Some(Refus::Illisible("un fichier plus long que promis").into());
            return Err(io::Error::other("plus long que promis"));
        }
        self.ecriture.write(octets).inspect_err(|erreur| {
            self.erreur = Some(match erreur.kind() {
                io::ErrorKind::StorageFull => Panne::DisquePlein(0),
                _ => Panne::Disque(erreur.to_string()),
            });
        })
    }

    fn flush(&mut self) -> io::Result<()> {
        self.ecriture.flush()
    }
}

/// Une signature trop longue ou qui n'est pas du texte n'en est pas une.
pub(crate) fn en_signature(octets: Vec<u8>) -> Result<String, Panne> {
    let texte = String::from_utf8(octets).map_err(|_| Refus::Signature)?;
    if texte.len() as u64 > TAILLE_DE_LA_SIGNATURE {
        return Err(Refus::Signature.into());
    }
    Ok(texte)
}

#[cfg(test)]
mod tests;
