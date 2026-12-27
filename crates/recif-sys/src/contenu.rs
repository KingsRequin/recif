//! Lire le contenu d'un fichier sans réveiller un disque arrêté ni télécharger ce qui est resté dans le nuage : son
//! empreinte, et s'il est pareil à un autre (R1723, R1727).
//!
//! Au moindre doute, il n'y a pas de réponse : un fichier qui change, qui est remplacé ou qui ne se lit pas jusqu'au
//! bout n'a pas d'empreinte. Tout lit le disque : jamais sur le fil de l'interface.

mod ecoute;
mod fond;
mod tour;

use std::fs::{File, OpenOptions};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use recif_core::apercu::Jeton;
use recif_core::chemin::chemin_exact;
use recif_core::comparaison::profonde::{Lus, Source};
use recif_core::entree::{Entree, attr};
use recif_core::etiquettes::Identite;
use sha2::{Digest, Sha256};
use windows::Win32::Foundation::{
    ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED, HANDLE,
};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_COMPRESSED, FILE_ATTRIBUTE_ENCRYPTED, FILE_BASIC_INFO, FILE_FLAG_NO_BUFFERING,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_FLAG_SEQUENTIAL_SCAN, FILE_FLAGS_AND_ATTRIBUTES,
    FILE_INFO_BY_HANDLE_CLASS, FILE_STANDARD_INFO, FILE_STORAGE_INFO, FileBasicInfo,
    FileStandardInfo, FileStorageInfo, GetFileInformationByHandleEx,
};

use crate::disques::SansReveil;
use crate::erreurs::erreur_io;
use crate::liste::{est_un_lien, lire_trouve};
use crate::surveillance::{identite, numeros_surs, ouvrir, sur_ce_pc};
use tour::Tour;

#[cfg(any(test, feature = "garde-essais"))]
pub use ecoute::{Ecoute, Evenement, ecouter};
pub use fond::{EnFond, en_fond};

/// Ce qui se lit d'un coup. Entre deux morceaux, la lecture regarde si on l'attend encore, et laisse passer les
/// autres ; le morceau commencé, lui, se finit : d'ordinaire en quelques millisecondes, bien plus sur un disque
/// occupé (en fond, Windows sert les autres d'abord) ou un partage qui ne répond plus.
const MORCEAU: usize = 256 * 1024;

/// De même, quand Windows ne lit pas d'avance : un multiple de tout secteur.
const MORCEAU_DU_DISQUE: usize = 1 << 20;

/// Pourquoi un fichier ne se lit pas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Saut {
    /// Son contenu n'est pas (entier) sur ce PC : le lire le téléchargerait.
    Nuage,
    /// Son disque est arrêté, ou Windows ne sait pas dire qu'il tourne (un partage).
    DisqueArrete,
    /// Lui, ou un dossier de sa route, mène ailleurs.
    Lien,
    /// Absent, refusé, tenu par un autre programme, ou pas un fichier.
    Illisible,
}

/// Pourquoi une lecture n'a pas de réponse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasLu {
    /// Plus personne n'attend la réponse.
    Arrete,
    /// Le fichier a changé, ou un autre a pris sa place, pendant la lecture.
    Change,
    Saute(Saut),
}

impl From<Saut> for PasLu {
    fn from(saut: Saut) -> Self {
        Self::Saute(saut)
    }
}

/// Un fichier à un moment donné. Deux états égaux d'un même chemin : c'est le même fichier, et rien n'y a changé.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Etat {
    /// Son volume et son numéro ; `None` si son disque n'en donne pas.
    pub identite: Option<Identite>,
    /// Ce numéro n'est qu'à lui : NTFS et ReFS. Ailleurs, il peut passer à un autre fichier.
    pub numero_sur: bool,
    /// Combien de noms il a sur son disque (liens physiques).
    pub liens: u32,
    pub taille: u64,
    /// Ce que son contenu occupe sur le disque : moins que sa taille s'il est creux ou compressé.
    /// Celle d'un fichier creux à peine écrit peut encore grandir : il passe alors pour changé, sans danger.
    pub place: u64,
    /// Sa dernière modification, en `FILETIME`.
    pub modifie: u64,
    /// Son dernier changement, même quand un programme a remis la date de modification.
    pub change: u64,
}

/// L'empreinte d'un contenu, et le fichier qui l'avait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Empreinte {
    /// Le SHA-256 de ce qui a été lu.
    pub somme: [u8; 32],
    pub etat: Etat,
}

/// Ce fichier, que la liste donne sous le nom `entree`, peut se lire sans rien réveiller, rien télécharger et, depuis
/// `racine`, le dossier que l'utilisateur regarde, sans suivre de lien. Pour ce que Récif lit de lui-même. À demander
/// juste avant de lire : un fichier a pu partir au nuage depuis la liste.
pub fn lisible(entree: &Entree, racine: &Path, chemin: &Path) -> Result<(), Saut> {
    let mut disques = SansReveil::default();
    lisible_si(&mut |chemin| disques.repond(chemin), entree, racine, chemin)
}

fn lisible_si(
    repond: &mut dyn FnMut(&Path) -> bool,
    entree: &Entree,
    racine: &Path,
    chemin: &Path,
) -> Result<(), Saut> {
    dit_lisible(entree)?;
    if !repond(chemin) {
        return Err(Saut::DisqueArrete);
    }
    sans_lien(racine, chemin)?;
    regarder(chemin).map(drop)
}

/// De `racine`, dossier où l'utilisateur a lancé lui-même l'outil, jusqu'au fichier `chemin`, aucun dossier ne mène
/// ailleurs. Le disque de `racine` peut se réveiller, même celui d'un partage ; aucun autre n'est touché. À demander
/// avant chaque lecture : un dossier a pu devenir une jonction depuis la liste.
pub fn sans_lien(racine: &Path, chemin: &Path) -> Result<(), Saut> {
    let dedans = (chemin.parent()).is_some_and(|dossier| dossier.starts_with(racine));
    if !dedans {
        return Err(Saut::Illisible);
    }
    let dossiers = (chemin.ancestors().skip(1)).take_while(|dossier| *dossier != racine);
    // De haut en bas : ce qui est derrière un lien ne se regarde pas.
    for dossier in dossiers.collect::<Vec<_>>().into_iter().rev() {
        let trouve = lire_trouve(&chemin_exact(dossier)).map_err(|_| Saut::Illisible)?;
        if est_un_lien(&trouve) {
            return Err(Saut::Lien);
        }
    }
    Ok(())
}

/// Ce que la liste disait déjà, sans toucher au disque.
fn dit_lisible(entree: &Entree) -> Result<(), Saut> {
    if attr::dans_le_nuage(entree.attributs) {
        return Err(Saut::Nuage);
    }
    (!entree.est_dossier).then_some(()).ok_or(Saut::Illisible)
}

/// Ses attributs, tels que son dossier les dit maintenant, sans l'ouvrir.
fn regarder(chemin: &Path) -> Result<u32, Saut> {
    let trouve = lire_trouve(&chemin_exact(chemin)).map_err(|_| Saut::Illisible)?;
    if est_un_lien(&trouve) {
        return Err(Saut::Lien);
    }
    juger(trouve.dwFileAttributes)?;
    Ok(trouve.dwFileAttributes)
}

fn juger(attributs: u32) -> Result<(), Saut> {
    if attr::dans_le_nuage(attributs) {
        return Err(Saut::Nuage);
    }
    let dossier = attributs & attr::DOSSIER != 0;
    (!dossier).then_some(()).ok_or(Saut::Illisible)
}

/// L'état du fichier `chemin`, sans rien lire de son contenu.
pub fn etat(chemin: &Path) -> Result<Etat, Saut> {
    regarder(chemin)?;
    ecoute::ouverture(chemin);
    let fichier = ouvrir(&chemin_exact(chemin)).ok_or(Saut::Illisible)?;
    Ok(etat_de(&fichier)?.0)
}

/// L'état du fichier ouvert, et ses attributs.
fn etat_de(fichier: &File) -> Result<(Etat, u32), Saut> {
    let lus = || {
        io::Result::Ok((
            info::<FILE_BASIC_INFO>(fichier)?,
            info::<FILE_STANDARD_INFO>(fichier)?,
        ))
    };
    let (dates, tailles) = lus().map_err(|_| Saut::Illisible)?;
    juger(dates.FileAttributes)?;
    if tailles.DeletePending {
        return Err(Saut::Illisible);
    }
    let identite = identite(HANDLE(fichier.as_raw_handle()));
    let etat = Etat {
        identite: identite.map(|(volume, numero)| (volume, u128::from_le_bytes(numero))),
        numero_sur: numeros_surs(fichier),
        liens: tailles.NumberOfLinks,
        taille: tailles.EndOfFile.cast_unsigned(),
        place: tailles.AllocationSize.cast_unsigned(),
        modifie: dates.LastWriteTime.cast_unsigned(),
        change: dates.ChangeTime.cast_unsigned(),
    };
    Ok((etat, dates.FileAttributes))
}

/// Une structure que Windows remplit d'un fichier ouvert.
trait Info: Default {
    const CLASSE: FILE_INFO_BY_HANDLE_CLASS;
}

impl Info for FILE_BASIC_INFO {
    const CLASSE: FILE_INFO_BY_HANDLE_CLASS = FileBasicInfo;
}

impl Info for FILE_STANDARD_INFO {
    const CLASSE: FILE_INFO_BY_HANDLE_CLASS = FileStandardInfo;
}

impl Info for FILE_STORAGE_INFO {
    const CLASSE: FILE_INFO_BY_HANDLE_CLASS = FileStorageInfo;
}

fn info<T: Info>(fichier: &File) -> io::Result<T> {
    let mut info = T::default();
    // SAFETY: poignée vivante ; `CLASSE` est celle de cette structure, passée avec sa taille.
    unsafe {
        GetFileInformationByHandleEx(
            HANDLE(fichier.as_raw_handle()),
            T::CLASSE,
            (&raw mut info).cast(),
            size_of::<T>() as u32,
        )
    }
    .map_err(erreur_io)?;
    Ok(info)
}

/// Le tour des disques de ces lectures. Pendant l'attente, un fichier a pu changer, ou partir au nuage.
fn attendre(lectures: &[&Lecture], jeton: &Jeton) -> Result<Tour, PasLu> {
    let volumes: Vec<_> = lectures.iter().map(|lecture| lecture.volume()).collect();
    let tour = Tour::prendre(&volumes, jeton).ok_or(PasLu::Arrete)?;
    lectures.iter().try_for_each(|lecture| lecture.verifier())?;
    Ok(tour)
}

/// Entre deux morceaux de ces lectures : laisse passer celles qui attendent.
fn ceder(tour: &mut Tour, lectures: &[&Lecture], jeton: &Jeton) -> Result<(), PasLu> {
    if tour.ceder(jeton).ok_or(PasLu::Arrete)? {
        lectures.iter().try_for_each(|lecture| lecture.verifier())?;
    }
    Ok(())
}

/// Le secteur physique du disque de ce fichier : une lecture directe se fait par secteurs entiers, dans une mémoire
/// rangée de même. `None` si Windows ne le dit pas.
fn secteur_de(fichier: &File) -> Option<usize> {
    let disque = info::<FILE_STORAGE_INFO>(fichier).ok()?;
    let secteur = (disque.LogicalBytesPerSector)
        .max(disque.PhysicalBytesPerSectorForAtomicity)
        .max(disque.PhysicalBytesPerSectorForPerformance) as usize;
    (secteur.is_power_of_two() && secteur <= MORCEAU_DU_DISQUE).then_some(secteur)
}

/// Une lecture directe de ce fichier vient bien du disque. Windows garde en mémoire la table des fichiers, où NTFS range
/// aussi le contenu des tout petits : la place qu'ils disent prendre n'est pas faite de secteurs. Il y passe aussi pour
/// un fichier compressé ou chiffré ; et un partage a la mémoire de l'autre PC.
fn vient_du_disque(fichier: &File, etat: &Etat, attributs: u32) -> bool {
    let transforme = (FILE_ATTRIBUTE_COMPRESSED | FILE_ATTRIBUTE_ENCRYPTED).0;
    let entier = etat.place >= etat.taille && etat.place.is_multiple_of(512);
    entier && attributs & transforme == 0 && sur_ce_pc(HANDLE(fichier.as_raw_handle()))
}

/// Windows ne sait pas lire ainsi ce fichier ; toute autre erreur est celle du disque.
fn est_un_refus(erreur: &io::Error) -> bool {
    [
        ERROR_INVALID_PARAMETER,
        ERROR_NOT_SUPPORTED,
        ERROR_INVALID_FUNCTION,
    ]
    .iter()
    .any(|code| erreur.raw_os_error() == Some(code.0.cast_signed()))
}

/// De la mémoire où lire des secteurs entiers.
struct Tampon {
    octets: Vec<u8>,
    debut: usize,
    taille: usize,
}

impl Tampon {
    /// De quoi lire `reste` octets de ces fichiers par morceaux.
    fn pour(reste: u64, lectures: &[&Lecture]) -> Self {
        let secteur = lectures.iter().filter_map(|l| l.secteur).max();
        let au_plus = secteur.map_or(MORCEAU, |_| MORCEAU_DU_DISQUE);
        let secteur = secteur.unwrap_or(1);
        let taille = usize::try_from(reste).unwrap_or(au_plus).min(au_plus);
        let octets = vec![0; taille.next_multiple_of(secteur) + secteur];
        // Au pire, Windows refuse la lecture directe, et l'autre la remplace.
        let debut = octets.as_ptr().align_offset(secteur).min(secteur);
        Self {
            octets,
            debut,
            taille,
        }
    }

    /// Ce que le prochain morceau doit rendre.
    fn voulu(&self, reste: u64) -> usize {
        usize::try_from(reste)
            .unwrap_or(usize::MAX)
            .min(self.taille)
    }

    fn octets(&self) -> &[u8] {
        &self.octets[self.debut..]
    }

    fn a_remplir(&mut self) -> &mut [u8] {
        &mut self.octets[self.debut..]
    }
}

/// Un fichier ouvert pour être lu, et ce qu'il était alors.
struct Lecture<'a> {
    chemin: &'a Path,
    fichier: File,
    etat: Etat,
    /// Lu sans passer par la mémoire de Windows, par multiples de ce secteur.
    secteur: Option<usize>,
    vient_du_disque: bool,
    /// Ce qui en a été lu.
    lus: u64,
}

impl<'a> Lecture<'a> {
    /// Avec tous les partages : personne n'est gêné, ni pour y écrire, ni pour l'effacer.
    /// `du_disque` : sans passer par la mémoire de Windows, si son volume le permet.
    fn ouvrir(chemin: &'a Path, du_disque: bool) -> Result<Self, PasLu> {
        let analyse = regarder(chemin)? & attr::POINT_ANALYSE != 0;
        // Un fichier que son disque range autrement (OneDrive, déduplication) ne se lit qu'à travers son point
        // d'analyse : son état, pris sans le suivre, dit que rien n'a mené ailleurs.
        let attendu = analyse.then(|| etat(chemin)).transpose()?;
        let suivre = if analyse {
            FILE_FLAGS_AND_ATTRIBUTES(0)
        } else {
            FILE_FLAG_OPEN_REPARSE_POINT
        };
        let ouvrir_ainsi = |comment: FILE_FLAGS_AND_ATTRIBUTES| {
            ecoute::ouverture(chemin);
            OpenOptions::new()
                .read(true)
                .custom_flags((comment | suivre).0)
                .open(chemin_exact(chemin))
        };
        let directe = du_disque.then(|| ouvrir_ainsi(FILE_FLAG_NO_BUFFERING).ok());
        let directe = directe.flatten().and_then(|f| Some((secteur_de(&f)?, f)));
        let (fichier, secteur) = match directe {
            Some((secteur, fichier)) => (fichier, Some(secteur)),
            None => {
                let ordinaire = ouvrir_ainsi(FILE_FLAG_SEQUENTIAL_SCAN);
                (ordinaire.map_err(|_| Saut::Illisible)?, None)
            }
        };
        let (etat, attributs) = etat_de(&fichier)?;
        let autre = match attendu {
            Some(attendu) => attendu != etat,
            // Un lien vient de prendre sa place.
            None => attributs & attr::POINT_ANALYSE != 0,
        };
        if autre {
            return Err(PasLu::Change);
        }
        Ok(Self {
            chemin,
            vient_du_disque: secteur.is_some() && vient_du_disque(&fichier, &etat, attributs),
            fichier,
            etat,
            secteur,
            lus: 0,
        })
    }

    /// Tout ce qui en a été lu vient du disque même. Vide, il n'y a rien à y lire.
    fn du_disque(&self) -> bool {
        self.secteur.is_some() && (self.vient_du_disque || self.etat.taille == 0)
    }

    /// Le même fichier, lu à travers la mémoire de Windows, là où il en était.
    fn redevenir_ordinaire(&mut self) -> Result<(), PasLu> {
        let lus = self.lus;
        let autre = Self::ouvrir(self.chemin, false)?;
        if autre.etat != self.etat {
            return Err(PasLu::Change);
        }
        *self = autre;
        let place = self.fichier.seek(SeekFrom::Start(lus));
        place.map_err(|_| Saut::Illisible)?;
        self.lus = lus;
        Ok(())
    }

    /// Son volume, celui dont il faut attendre le tour.
    fn volume(&self) -> u64 {
        self.etat.identite.map_or(0, |(volume, _)| volume)
    }

    /// Lit `voulu` octets au début de `morceau`, jusqu'à la fin s'il n'en reste pas plus que `morceau` n'en tient ; plus
    /// court que ce qu'il était, le fichier a changé.
    fn lire(&mut self, morceau: &mut Tampon, voulu: usize, jeton: &Jeton) -> Result<(), PasLu> {
        if jeton.perime() {
            return Err(PasLu::Arrete);
        }
        if let Some(secteur) = self.secteur {
            // La fin d'un fichier rend moins que le secteur entier demandé.
            let demande = voulu.next_multiple_of(secteur);
            match self.fichier.read(&mut morceau.a_remplir()[..demande]) {
                Ok(lus) if lus == voulu => {}
                Ok(_) => return Err(PasLu::Change),
                Err(e) if est_un_refus(&e) => self.redevenir_ordinaire()?,
                Err(_) => return Err(Saut::Illisible.into()),
            }
        }
        if self.secteur.is_none() {
            match self.fichier.read_exact(&mut morceau.a_remplir()[..voulu]) {
                Ok(()) => {}
                Err(e) if e.kind() == ErrorKind::UnexpectedEof => return Err(PasLu::Change),
                Err(_) => return Err(Saut::Illisible.into()),
            }
        }
        self.lus += voulu as u64;
        ecoute::morceau(self.chemin);
        Ok(())
    }

    /// Rien n'y a changé depuis son ouverture. Un autre mis à sa place se voit aussi : l'ancien a été renommé ou
    /// effacé, et son état le dit.
    fn verifier(&self) -> Result<(), PasLu> {
        let pareil = etat_de(&self.fichier).is_ok_and(|(maintenant, _)| maintenant == self.etat);
        pareil.then_some(()).ok_or(PasLu::Change)
    }
}

/// L'empreinte des `jusqu_a` premiers octets de `chemin`, ou de tout s'il est plus court. Attend qu'aucune autre
/// lecture n'occupe son disque ; un très gros fichier laisse passer les autres en chemin.
pub fn empreinte(chemin: &Path, jusqu_a: u64, jeton: &Jeton) -> Result<Empreinte, PasLu> {
    empreinte_suivie(chemin, jusqu_a, jeton, &mut |_| {})
}

/// Comme [`empreinte`] ; `avance` reçoit le nombre d'octets de chaque morceau lu.
pub fn empreinte_suivie(
    chemin: &Path,
    jusqu_a: u64,
    jeton: &Jeton,
    avance: &mut dyn FnMut(u64),
) -> Result<Empreinte, PasLu> {
    let mut lecture = Lecture::ouvrir(chemin, false)?;
    let mut tour = attendre(&[&lecture], jeton)?;
    let mut reste = lecture.etat.taille.min(jusqu_a);
    let mut morceau = Tampon::pour(reste, &[&lecture]);
    let mut somme = Sha256::new();
    while reste > 0 {
        ceder(&mut tour, &[&lecture], jeton)?;
        let voulu = morceau.voulu(reste);
        lecture.lire(&mut morceau, voulu, jeton)?;
        somme.update(&morceau.octets()[..voulu]);
        reste -= voulu as u64;
        avance(voulu as u64);
    }
    lecture.verifier()?;
    Ok(Empreinte {
        somme: somme.finalize().into(),
        etat: lecture.etat,
    })
}

/// Si les deux fichiers ont le même contenu, octet par octet, et l'état de chacun pendant la lecture. S'arrête au
/// premier écart, et ne lit rien si leur taille le dit déjà, si c'est le même fichier, ou si `deja` dit d'où ces deux
/// états ont été lus pareils. `du_disque` : ce que Windows garde en mémoire depuis une copie ne prouve pas qu'elle est
/// sur le disque ; la réponse dit si les deux en viennent vraiment. `avance` reçoit le nombre d'octets de chaque
/// morceau lu, d'un seul côté.
pub fn pareils(
    a: &Path,
    b: &Path,
    du_disque: bool,
    jeton: &Jeton,
    deja: &dyn Fn(&[Etat; 2]) -> Option<Source>,
    avance: &mut dyn FnMut(u64),
) -> Result<(Lus, [Etat; 2]), PasLu> {
    let (mut a, mut b) = (
        Lecture::ouvrir(a, du_disque)?,
        Lecture::ouvrir(b, du_disque)?,
    );
    let etats = [a.etat, b.etat];
    if a.etat.taille != b.etat.taille {
        return Ok((Lus::Differents, etats));
    }
    if a.etat.numero_sur
        && b.etat.numero_sur
        && a.etat.identite.is_some()
        && a.etat.identite == b.etat.identite
    {
        return Ok((Lus::Meme, etats));
    }
    if let Some(source) = deja(&etats) {
        return Ok((Lus::Pareils(source), etats));
    }
    let mut tour = attendre(&[&a, &b], jeton)?;
    let mut reste = a.etat.taille;
    let tampon = || Tampon::pour(reste, &[&a, &b]);
    let (mut morceau_a, mut morceau_b) = (tampon(), tampon());
    let mut pareils = true;
    while pareils && reste > 0 {
        ceder(&mut tour, &[&a, &b], jeton)?;
        let voulu = morceau_a.voulu(reste);
        a.lire(&mut morceau_a, voulu, jeton)?;
        b.lire(&mut morceau_b, voulu, jeton)?;
        pareils = morceau_a.octets()[..voulu] == morceau_b.octets()[..voulu];
        reste -= voulu as u64;
        avance(voulu as u64);
    }
    a.verifier()?;
    b.verifier()?;
    let dit = match (pareils, a.du_disque() && b.du_disque()) {
        (true, true) => Lus::Pareils(Source::Disque),
        (true, false) => Lus::Pareils(Source::Windows),
        (false, _) => Lus::Differents,
    };
    Ok((dit, etats))
}

#[cfg(test)]
mod tests;
