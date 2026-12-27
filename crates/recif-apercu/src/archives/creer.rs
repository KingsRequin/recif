//! Créer une archive (R1701) : un zip que l'Explorateur de Windows ouvre. Les sources se lisent, rien d'autre ; ce qui ne se lit
//! pas est sauté, et se dit.

mod parcours;
mod sortie;

use std::ffi::OsStr;
use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use ::zip::result::ZipError;
use ::zip::write::FullFileOptions;
use ::zip::{CompressionMethod, DateTime, ZipWriter};
use recif_core::apercu::Jeton;
use recif_core::chemin::sans_prefixe_etendu;
use recif_core::entree::attr;
use recif_core::extraction::{ENTREES_MAX, PROFONDEUR_MAX};
use recif_core::format::{accorder, taille_lisible};
use windows::Win32::Storage::FileSystem::FILE_FLAG_OPEN_NO_RECALL;

use self::parcours::{Element, Trouve, parcourir, racines};
use self::sortie::{Abandon, Sortie};
use super::Avance;
use super::dates::vers_dos;

/// Le format des archives créées, et leur extension.
pub const FORMAT: &str = "zip";

/// Un fichier de cette taille s'écrit en Zip64. Un peu moins de 4 Gio : ce qui ne se compresse pas grossit un peu.
const ZIP64_DES: u64 = (4 << 30) - (16 << 20);
/// Les noms gardés pour l'avis, au plus.
const NOMS_GARDES: usize = 3;

/// Ce qui va dans l'archive, et à quelles conditions.
#[derive(Debug, Clone, Copy)]
pub struct ACompresser<'a> {
    pub sources: &'a [PathBuf],
    /// Dit, par son nom, ce qui n'entre jamais dans l'archive : les provisoires.
    pub sauf: fn(&OsStr) -> bool,
    /// Les octets que l'archive peut prendre.
    pub place: u64,
    /// Les fichiers restés dans le nuage peuvent se télécharger.
    pub nuage_accepte: bool,
}

/// Des éléments à nommer dans un avis : tous comptés, les premiers nommés.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Nommes {
    pub nombre: u64,
    pub premiers: Vec<String>,
}

impl Nommes {
    fn ajouter(&mut self, chemin: &Path) {
        self.nombre += 1;
        if self.premiers.len() < NOMS_GARDES {
            let nom = match chemin.file_name() {
                Some(nom) => nom.to_string_lossy().into_owned(),
                // Un disque entier.
                None => sans_prefixe_etendu(chemin).map_or_else(
                    || chemin.display().to_string(),
                    |simple| simple.display().to_string(),
                ),
            };
            self.premiers.push(nom);
        }
    }
}

/// Ce que contient l'archive créée, et ce qu'elle ne contient pas.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cree {
    pub fichiers: u64,
    pub dossiers: u64,
    pub octets: u64,
    /// Les liens et les jonctions, jamais suivis.
    pub liens_sautes: u64,
    /// Les noms que l'Unicode ne sait pas écrire, un peu changés.
    pub noms_corriges: u64,
    pub illisibles: Nommes,
    /// Ils se lisent, mais le zip refuse leur nom : un autre l'a déjà, ou il est trop long.
    pub refuses: Nommes,
    /// Ils ont changé pendant leur lecture : l'archive en a peut-être un mélange.
    pub changes: Nommes,
    /// Trop d'éléments, ou de dossiers emboîtés, pour que Récif l'extraie.
    pub trop_grande: bool,
}

/// Des fichiers dont le contenu n'est pas sur ce PC.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Nuage {
    pub fichiers: u64,
    pub octets: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EchecDeCreation {
    /// Compresser les téléchargerait : à accepter d'abord ([`ACompresser::nuage_accepte`]).
    DansLeNuage(Nuage),
    /// Aucun élément n'a pu se lire.
    Rien,
    Plein,
    Arrete,
    /// Windows a refusé d'écrire l'archive.
    Disque(io::ErrorKind),
}

impl EchecDeCreation {
    fn en_ecrivant(e: &io::Error) -> Self {
        match e.kind() {
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => Self::Plein,
            autre => Self::Disque(autre),
        }
    }
}

impl fmt::Display for EchecDeCreation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::DansLeNuage(Nuage { fichiers, octets }) => {
                let est = accorder(*fichiers, "fichier est", "fichiers sont");
                let taille = taille_lisible(*octets);
                return write!(
                    f,
                    "{fichiers} {est} dans le nuage : {taille} à télécharger."
                );
            }
            Self::Rien => "Rien n'a pu être lu.",
            Self::Plein => "Il n'y a pas assez de place sur le disque.",
            Self::Arrete => "La compression a été arrêtée.",
            Self::Disque(_) => "Windows a refusé d'écrire l'archive.",
        })
    }
}

/// Compresse `quoi` dans `provisoire`, un fichier qui n'existe pas encore. En cas d'échec, ce qui en est écrit y reste :
/// l'appelant l'efface.
pub fn creer(
    quoi: &ACompresser<'_>,
    provisoire: &Path,
    jeton: &Jeton,
    avancee: &mut dyn FnMut(Avance),
) -> Result<Cree, EchecDeCreation> {
    creer_avec(quoi, provisoire, jeton, avancee, &SEUILS)
}

pub(super) struct Seuils {
    /// La taille d'un fichier écrit en Zip64.
    pub zip64_des: u64,
    /// Les éléments que Récif sait extraire.
    pub elements: u64,
}

const SEUILS: Seuils = Seuils {
    zip64_des: ZIP64_DES,
    elements: ENTREES_MAX,
};

/// [`creer`], sous d'autres seuils.
pub(super) fn creer_avec(
    quoi: &ACompresser<'_>,
    provisoire: &Path,
    jeton: &Jeton,
    avancee: &mut dyn FnMut(Avance),
    seuils: &Seuils,
) -> Result<Cree, EchecDeCreation> {
    let racines = racines(quoi.sources, jeton)?;
    let (nuage, total) = peser(&racines, quoi.sauf, jeton)?;
    if nuage.fichiers > 0 && !quoi.nuage_accepte {
        return Err(EchecDeCreation::DansLeNuage(nuage));
    }

    let en_ecrivant = |e| EchecDeCreation::en_ecrivant(&e);
    let fichier = File::create_new(provisoire).map_err(en_ecrivant)?;
    let sortie = Sortie::new(fichier, quoi.place);
    let abandon = sortie.abandon();
    let mut redacteur = Redacteur {
        _abandon: abandon,
        zip: ZipWriter::new(sortie),
        nuage_accepte: quoi.nuage_accepte,
        seuils,
        jeton,
        avancee,
        avance: Avance {
            annonces: Some(total),
            ..Avance::default()
        },
        cree: Cree::default(),
        tampon: vec![0; 128 << 10],
    };
    parcourir(&racines, quoi.sauf, jeton, &mut |trouve| {
        redacteur.ajouter(trouve)
    })
    .and_then(|()| redacteur.finir())
}

/// Ce qui est dans le nuage, et les octets à lire en tout. Aucun fichier ne s'ouvre.
fn peser(
    racines: &[(PathBuf, String)],
    sauf: fn(&OsStr) -> bool,
    jeton: &Jeton,
) -> Result<(Nuage, u64), EchecDeCreation> {
    let (mut nuage, mut total) = (Nuage::default(), 0_u64);
    parcourir(racines, sauf, jeton, &mut |trouve| {
        if let Trouve::Fichier(Element { vu, .. }) = trouve {
            total = total.saturating_add(vu.len());
            if attr::dans_le_nuage(vu.file_attributes()) {
                nuage.fichiers += 1;
                nuage.octets = nuage.octets.saturating_add(vu.len());
            }
        }
        Ok(())
    })?;
    Ok((nuage, total))
}

struct Redacteur<'a> {
    /// Le premier : il se lâche avant le zip.
    _abandon: Abandon,
    zip: ZipWriter<Sortie>,
    nuage_accepte: bool,
    seuils: &'a Seuils,
    jeton: &'a Jeton,
    avancee: &'a mut dyn FnMut(Avance),
    avance: Avance,
    cree: Cree,
    tampon: Vec<u8>,
}

impl Redacteur<'_> {
    fn ajouter(&mut self, trouve: Trouve) -> Result<(), EchecDeCreation> {
        match trouve {
            Trouve::Lien => self.cree.liens_sautes += 1,
            Trouve::Illisible(chemin) => self.cree.illisibles.ajouter(&chemin),
            Trouve::Dossier(dossier) => {
                let ajoute = self.zip.add_directory(&*dossier.nom, options(&dossier));
                if self.commence(ajoute, &dossier)? {
                    self.cree.dossiers += 1;
                }
            }
            Trouve::Fichier(fichier) => self.fichier(&fichier)?,
        }
        Ok(())
    }

    /// Vrai si l'entrée de `element` est commencée. Un nom que le zip refuse fait sauter l'élément.
    fn commence(
        &mut self,
        resultat: Result<(), ZipError>,
        element: &Element,
    ) -> Result<bool, EchecDeCreation> {
        match resultat {
            Ok(()) => {
                self.cree.noms_corriges += u64::from(element.nom_corrige);
                self.cree.trop_grande |= element.nom.split('/').count() > PROFONDEUR_MAX;
                Ok(true)
            }
            Err(ZipError::Io(e)) => Err(EchecDeCreation::en_ecrivant(&e)),
            Err(_) => {
                self.cree.refuses.ajouter(&element.chemin);
                Ok(false)
            }
        }
    }

    fn fichier(&mut self, element: &Element) -> Result<(), EchecDeCreation> {
        // Arrivé dans le nuage depuis la pesée, il ne se télécharge pas pour autant.
        let dans_le_nuage = attr::dans_le_nuage(element.vu.file_attributes());
        let ouvert = if dans_le_nuage && !self.nuage_accepte {
            Err(io::ErrorKind::Unsupported.into())
        } else {
            self.ouvrir(&element.chemin)
        };
        let Ok((mut source, taille, modifie)) = ouvert else {
            self.cree.illisibles.ajouter(&element.chemin);
            return Ok(());
        };
        let options = options(element).large_file(taille >= self.seuils.zip64_des);
        let commence = self.zip.start_file(&*element.nom, options);
        if !self.commence(commence, element)? {
            return Ok(());
        }

        let mut reste = taille;
        while reste > 0 {
            if self.jeton.perime() {
                return Err(EchecDeCreation::Arrete);
            }
            let voulus =
                usize::try_from(reste).map_or(self.tampon.len(), |r| r.min(self.tampon.len()));
            let lus = match source.read(&mut self.tampon[..voulus]) {
                Ok(0) => break,
                Ok(lus) => lus,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => {
                    self.retirer_le_dernier()?;
                    self.avance.octets -= taille - reste;
                    self.cree.noms_corriges -= u64::from(element.nom_corrige);
                    self.cree.illisibles.ajouter(&element.chemin);
                    return Ok(());
                }
            };
            (self.zip.write_all(&self.tampon[..lus]))
                .map_err(|e| EchecDeCreation::en_ecrivant(&e))?;
            reste -= lus as u64;
            self.avance.octets += lus as u64;
            (self.avancee)(self.avance);
        }
        let apres = source.metadata().ok();
        if reste > 0 || apres.map(|vu| (vu.len(), vu.last_write_time())) != Some((taille, modifie))
        {
            self.cree.changes.ajouter(&element.chemin);
        }
        self.avance.fichiers += 1;
        (self.avancee)(self.avance);
        Ok(())
    }

    /// Le fichier, sa taille et sa date au moment de l'ouvrir. Les autres programmes peuvent s'en servir pendant ce temps.
    fn ouvrir(&self, chemin: &Path) -> io::Result<(File, u64, u64)> {
        let mut acces = OpenOptions::new();
        acces.read(true);
        if !self.nuage_accepte {
            acces.custom_flags(FILE_FLAG_OPEN_NO_RECALL.0);
        }
        let source = acces.open(chemin)?;
        let vu = source.metadata()?;
        Ok((source, vu.len(), vu.last_write_time()))
    }

    /// Efface de l'archive l'entrée en cours.
    fn retirer_le_dernier(&mut self) -> Result<(), EchecDeCreation> {
        let retire = self.zip.abort_file().map_err(io::Error::from);
        let coupe = retire.and_then(|()| self.zip.get_ref().map_or(Ok(()), Sortie::couper));
        coupe.map_err(|e| EchecDeCreation::en_ecrivant(&e))
    }

    fn finir(self) -> Result<Cree, EchecDeCreation> {
        if self.jeton.perime() {
            return Err(EchecDeCreation::Arrete);
        }
        let cree = Cree {
            fichiers: self.avance.fichiers,
            octets: self.avance.octets,
            trop_grande: self.cree.trop_grande
                || self.avance.fichiers + self.cree.dossiers > self.seuils.elements,
            ..self.cree
        };
        let rien = cree.fichiers + cree.dossiers == 0;
        let manques = cree.illisibles.nombre + cree.refuses.nombre;
        if rien && manques + cree.liens_sautes > 0 {
            return Err(EchecDeCreation::Rien);
        }
        let sortie = self.zip.finish().map_err(io::Error::from);
        sortie
            .and_then(Sortie::fermer)
            .map_err(|e| EchecDeCreation::en_ecrivant(&e))?;
        Ok(cree)
    }
}

/// Le nom en UTF-8, marqué comme tel par le paquet dès qu'il sort de l'ASCII ; la date dans l'heure du PC, que lit l'Explorateur
/// de Windows, et l'universelle, exacte.
fn options(element: &Element) -> FullFileOptions<'static, 'static> {
    let vu = &element.vu;
    let date = vu.last_write_time();
    let dos = vers_dos(date).and_then(|(jour, heure)| DateTime::try_from_msdos(jour, heure).ok());
    let options = FullFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .last_modified_time(dos.unwrap_or_default());
    if date == 0 {
        return options;
    }
    let datees = (options.clone()).with_ntfs_times(date, vu.last_access_time(), vu.creation_time());
    datees.unwrap_or(options)
}
