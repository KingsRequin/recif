//! Les archives : la liste de leur contenu (R281), leur extraction ([`extraire`]) et leur création ([`creer`]). Pour la liste, un zip, un 7z ou un RAR se
//! lit par son sommaire, jusqu'au bout ; un tar n'en a pas : il se lit en suivant ses fichiers,
//! et s'arrête à [`ENTREES_MAX`] éléments ou à [`OCTETS_MAX`] octets décompressés.
//!
//! Rien ne s'alloue d'après une annonce du fichier (nombre d'entrées, dictionnaire, longueur d'un
//! nom), et le jeton se consulte à chaque lecture du disque ou du flux décompressé.

mod creer;
mod dates;
mod echec;
mod ecrire;
pub mod enfant;
mod extraire;
pub(crate) mod flux;
mod noms;
mod rar;
mod rar_flux;
mod sept;
mod tar;
mod zip;

use std::cmp::Ordering;
use std::collections::HashSet;
use std::hash::{BuildHasher, RandomState};
use std::io::{self, Read, Seek};
use std::path::Path;

use recif_core::apercu::Jeton;
use recif_core::tri::comparer_naturel;

pub use self::creer::{ACompresser, Cree, EchecDeCreation, FORMAT, Nommes, Nuage, creer};
pub use self::echec::EchecDExtraction;
pub use self::ecrire::{Avance, Ecrivain, Extrait};
pub use self::extraire::{Entete, Genre, Puits, Secret, extraire, lire, veut_un_enfant};
use self::tar::Compression;
use crate::Echec;
use crate::source::Source;

#[cfg(test)]
use self::flux::{Borne, Flux};
#[cfg(test)]
use self::noms::NOM_MAX;

/// Les éléments montrés, au plus.
pub const ENTREES_MAX: usize = 2000;
/// Ce qu'un tar compressé décompresse au plus pour sa liste (R405).
pub(crate) const OCTETS_MAX: u64 = 256 << 20;
/// La mémoire qu'un sommaire ou un dictionnaire peut demander, en Kio (R406).
const MEMOIRE_MAX_KIO: u32 = recif_core::extraction::MEMOIRE_MAX_KIO;

/// Les dossiers distincts qu'une liste reconnaît (R411) : au-delà, le total n'est plus sûr.
const DOSSIERS_MAX: usize = 500_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntreeArchive {
    /// Le chemin dans l'archive, sur une ligne, séparé par « / » (qui finit celui d'un dossier).
    pub chemin: String,
    pub est_dossier: bool,
    /// La taille une fois extrait ; `None` pour un dossier ou un lien.
    pub taille: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListeArchive {
    /// Les [`ENTREES_MAX`] premières au plus : les dossiers, puis le reste, dans l'ordre naturel.
    pub entrees: Vec<EntreeArchive>,
    /// Tous les éléments de l'archive, dossiers jamais déclarés compris (R411) ; `None` quand la lecture s'est arrêtée avant la fin.
    pub total: Option<u64>,
    /// La taille de tout le contenu une fois extrait, `None` comme `total`.
    pub taille_totale: Option<u64>,
    pub format: &'static str,
}

/// La liste de `chemin`. L'extension choisit le lecteur ; une signature qui n'est pas la sienne
/// donne `Illisible`. Une bande dessinée se lit selon sa signature : son extension ment souvent (R504).
pub fn lister(chemin: &Path, jeton: &Jeton) -> Result<ListeArchive, Echec> {
    lister_borne(chemin, jeton, OCTETS_MAX)
}

/// [`lister`], en décompressant `octets_max` octets au plus.
fn lister_borne(chemin: &Path, jeton: &Jeton, octets_max: u64) -> Result<ListeArchive, Echec> {
    let mut source = Source::ouvrir(chemin, jeton).map_err(|_| Echec::Illisible)?;
    if source.longueur() == 0 {
        return Err(Echec::Vide);
    }
    let format = Format::de(chemin, &mut source).map_err(|_| Echec::Illisible)?;
    let lue = match format {
        Format::Zip => zip::lister(source),
        Format::SeptZ => sept::lister(source),
        Format::Rar => {
            // UnRAR ouvre le fichier lui-même.
            drop(source);
            rar::lister(chemin, jeton)
        }
        Format::Tar(compression) => tar::lister(source, compression, octets_max, jeton),
        Format::Inconnu => Err(Echec::SansLecteur),
        Format::Menteur => Err(Echec::Illisible),
    };
    // Une lecture coupée par le jeton ressemble à un fichier abîmé.
    if jeton.perime() {
        return Err(Echec::Annule);
    }
    lue
}

/// Ce qui lit une archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    Zip,
    SeptZ,
    Rar,
    Tar(Compression),
    /// Une extension que rien ici ne lit.
    Inconnu,
    /// Une bande dessinée dont la signature n'est celle d'aucune archive.
    Menteur,
}

impl Format {
    /// Celui de `chemin`, d'après son extension ; d'après sa signature pour une bande dessinée, dont l'extension ment souvent
    /// (R504).
    fn de(chemin: &Path, source: &mut Source) -> io::Result<Self> {
        let nom = chemin.file_name().unwrap_or_default().to_string_lossy();
        let nom = nom.to_lowercase();
        let finit = |fins: &[&str]| fins.iter().any(|fin| nom.ends_with(fin));
        if finit(&[".cbz", ".cbr", ".cb7"]) {
            return Ok(match signature(source)?.as_slice() {
                [b'P', b'K', ..] => Self::Zip,
                b"7z\xBC\xAF" => Self::SeptZ,
                b"Rar!" => Self::Rar,
                _ => Self::Menteur,
            });
        }
        let formats: [(&[&str], Self); 7] = [
            (&[".zip", ".apk", ".jar", ".epub"], Self::Zip),
            (&[".7z"], Self::SeptZ),
            (&[".rar"], Self::Rar),
            (&[".tar"], Self::Tar(Compression::Aucune)),
            (&[".tar.gz", ".tgz"], Self::Tar(Compression::Gz)),
            (&[".tar.xz", ".txz"], Self::Tar(Compression::Xz)),
            (&[".tar.zst"], Self::Tar(Compression::Zst)),
        ];
        let trouve = formats.into_iter().find(|(fins, _)| finit(fins));
        Ok(trouve.map_or(Self::Inconnu, |(_, format)| format))
    }
}

/// Les quatre premiers octets de `source`, qui revient à son début.
fn signature(source: &mut Source) -> io::Result<Vec<u8>> {
    let mut octets = Vec::new();
    source.by_ref().take(4).read_to_end(&mut octets)?;
    source.rewind()?;
    Ok(octets)
}

/// Les entrées d'une archive au fil de sa lecture : toutes comptées, les premières gardées.
#[derive(Default)]
struct Recolte {
    /// Deux fois [`ENTREES_MAX`] au plus : au-delà, la seconde moitié se jette.
    entrees: Vec<EntreeArchive>,
    /// Les [`ENTREES_MAX`] premières de `entrees` sont triées, et rien de plus loin que la
    /// dernière n'y entre.
    pleine: bool,
    /// L'empreinte de chaque dossier déjà compté : huit octets, quelle que soit la longueur de son
    /// chemin.
    dossiers: HashSet<u64>,
    alea: RandomState,
    /// Un dossier n'a pas pu se retenir : le total n'est plus sûr.
    dossiers_perdus: bool,
    total: u64,
    octets: u64,
}

impl Recolte {
    /// Compte une entrée, et les dossiers de son chemin que rien n'a encore déclarés (R411) ; un
    /// dossier déjà compté ne l'est plus. Un chemin vide (la racine « ./ » d'un tar) n'en est pas
    /// une.
    fn ajouter(&mut self, nom: &str, est_dossier: bool, taille: Option<u64>) {
        let Some(mut chemin) = noms::nettoyer(nom) else {
            return;
        };
        let est_dossier = est_dossier || chemin.ends_with('/');
        if est_dossier && !chemin.ends_with('/') {
            chemin.push('/');
        }
        let canonique = noms::canonique(&chemin);
        if est_dossier && self.retenir(&canonique) == Some(false) {
            return;
        }
        // Un chemin abrégé ne dit plus ses dossiers.
        if !noms::trop_long(&chemin) {
            for parent in noms::parents(&canonique) {
                // Les dossiers d'un dossier connu le sont déjà.
                if self.retenir(parent) != Some(true) {
                    break;
                }
                self.garder(EntreeArchive {
                    chemin: format!("{parent}/"),
                    est_dossier: true,
                    taille: None,
                });
            }
        }
        self.garder(EntreeArchive {
            chemin: noms::abreger(chemin),
            est_dossier,
            taille: taille.filter(|_| !est_dossier),
        });
    }

    /// Vrai si le dossier `canonique` est nouveau ; `None` quand il n'y a plus de place pour le
    /// savoir.
    fn retenir(&mut self, canonique: &str) -> Option<bool> {
        let empreinte = self.alea.hash_one(canonique);
        if self.dossiers.contains(&empreinte) {
            return Some(false);
        }
        if self.dossiers.len() == DOSSIERS_MAX {
            self.dossiers_perdus = true;
            return None;
        }
        Some(self.dossiers.insert(empreinte))
    }

    fn garder(&mut self, entree: EntreeArchive) {
        self.total += 1;
        self.octets = self.octets.saturating_add(entree.taille.unwrap_or(0));
        if self.pleine && ordre(&entree, &self.entrees[ENTREES_MAX - 1]).is_ge() {
            return;
        }
        self.entrees.push(entree);
        if self.entrees.len() == 2 * ENTREES_MAX {
            self.trier();
        }
    }

    fn trier(&mut self) {
        self.entrees.sort_by(ordre);
        self.entrees.truncate(ENTREES_MAX);
        self.pleine = self.entrees.len() == ENTREES_MAX;
    }

    /// La liste ; `entiere` quand l'archive a été lue jusqu'au bout.
    fn finir(mut self, format: &'static str, entiere: bool) -> ListeArchive {
        self.trier();
        let entiere = entiere && !self.dossiers_perdus;
        ListeArchive {
            entrees: self.entrees,
            total: entiere.then_some(self.total),
            taille_totale: entiere.then_some(self.octets),
            format,
        }
    }

    /// La liste d'une lecture que `echec` arrête : ce qui est lu se montre, sans total ; sinon,
    /// l'échec lui-même.
    fn interrompre(self, format: &'static str, echec: Echec) -> Result<ListeArchive, Echec> {
        if self.total == 0 {
            return Err(echec);
        }
        Ok(self.finir(format, false))
    }
}

/// Les dossiers d'abord, puis l'ordre naturel des chemins.
fn ordre(a: &EntreeArchive, b: &EntreeArchive) -> Ordering {
    b.est_dossier
        .cmp(&a.est_dossier)
        .then_with(|| comparer_naturel(&a.chemin, &b.chemin))
}

#[cfg(test)]
mod tests;
