//! La copie, sur ce PC, d'un fichier d'ailleurs qui s'ouvre avec son appli : ce qu'elle contient, si un programme la tient encore, la
//! marque de sa provenance, et ce que Windows lancerait pour elle.
//!
//! Tout y touche au disque ou au registre : jamais sur le fil de l'interface.

use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use recif_core::apercu::Jeton;
use recif_core::distant::copie::Empreinte;
use recif_core::distant::ouvrable::Association;
use recif_core::noms::type_de_windows;
use sha2::{Digest, Sha256};
use windows::Win32::Foundation::{ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION, HANDLE};
use windows::Win32::Storage::FileSystem::{
    DELETE, FILE_DISPOSITION_INFO, FILE_FLAG_DELETE_ON_CLOSE, FILE_GENERIC_READ, FILE_SHARE_DELETE,
    FILE_SHARE_READ, FileDispositionInfo, SetFileInformationByHandle,
};
use windows::Win32::System::RemoteDesktop::{
    WTS_CURRENT_SESSION, WTSFreeMemory, WTSINFOW, WTSQuerySessionInformationW, WTSSessionInfo,
};
use windows::Win32::UI::Shell::{
    ASSOCF_NONE, ASSOCSTR, ASSOCSTR_COMMAND, ASSOCSTR_PROGID, AssocIsDangerous, AssocQueryStringW,
};
use windows::core::{PCWSTR, PWSTR};

mod prive;

pub use prive::dossier_prive;
#[cfg(any(test, feature = "garde-essais"))]
pub(crate) use prive::imposer;

use crate::com::ComSta;
use crate::liste::vers_wide;

/// Où Windows note d'où vient un fichier, et la zone Internet : Office l'ouvre en mode protégé et n'y lance aucune macro.
const FLUX_D_INTERNET: &str = ":Zone.Identifier";
const ZONE_INTERNET: &[u8] = b"[ZoneTransfer]\r\nZoneId=3\r\n";

/// Le type des fichiers qui n'en ont pas : Windows ne leur associe rien.
const TEXTE: &str = ".txt";

/// Ce que porte, à côté du dossier d'une copie, l'instantané qui part chez l'hôte.
pub const FIGEE: &str = "envoi";

/// Ce qui se lit d'un trait.
const TRAIT: usize = 4 << 20;

/// Ce qu'une copie est devenue.
#[derive(Clone, PartialEq, Eq)]
pub enum Etat {
    Absente,
    /// Un programme l'écrit, ou se garde de pouvoir le faire.
    Tenue,
    Lue(Empreinte),
}

/// Lit `copie`, si plus aucun programme ne la tient ouverte pour y écrire.
///
/// La lire n'empêche personne d'y écrire, et ne la tient ouverte que le temps d'un [`TRAIT`] : un éditeur qui la veut pour lui seul ne
/// la trouve pas prise pendant toute une grosse lecture. Changée entre-temps, elle compte pour tenue.
pub fn examiner(copie: &Path) -> io::Result<Etat> {
    // Ce partage refuse la place à qui l'aurait déjà ouverte pour y écrire ; la poignée se referme aussitôt.
    match sans_ecrivain(copie) {
        Ok(fichier) => drop(fichier),
        Err(e) => return refus(e),
    }
    let mut somme = Sha256::new();
    let mut lus = 0;
    let mut avant = None;
    loop {
        let (vu, bloc) = match lire_un_trait(copie, lus) {
            Ok(lu) => lu,
            Err(e) => return refus(e),
        };
        if *avant.get_or_insert(vu) != vu {
            return Ok(Etat::Tenue);
        }
        if bloc.is_empty() {
            return Ok(Etat::Lue(empreinte(somme, vu)));
        }
        lus += bloc.len() as u64;
        somme.update(&bloc);
    }
}

/// Taille et date de `fichier`.
fn vu(fichier: &File) -> io::Result<(u64, u64)> {
    let vu = fichier.metadata()?;
    Ok((vu.len(), vu.last_write_time()))
}

fn lire_un_trait(copie: &Path, depuis: u64) -> io::Result<((u64, u64), Vec<u8>)> {
    let mut fichier = File::open(copie)?;
    let vu = vu(&fichier)?;
    fichier.seek(SeekFrom::Start(depuis))?;
    let mut bloc = Vec::new();
    fichier.take(TRAIT as u64).read_to_end(&mut bloc)?;
    Ok((vu, bloc))
}

fn empreinte(somme: Sha256, (taille, modifie): (u64, u64)) -> Empreinte {
    let contenu = somme.finalize();
    Empreinte {
        contenu: contenu.iter().map(|octet| format!("{octet:02x}")).collect(),
        taille,
        modifie,
    }
}

/// Ouvre `copie` pour la lire, si personne ne la tient pour y écrire ; tant que le fichier rendu vit, personne ne le pourra.
fn sans_ecrivain(copie: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_DELETE.0)
        .open(copie)
}

/// Pourquoi [`figer`] ne rend rien.
#[derive(Debug)]
pub enum PasFigee {
    /// Un programme écrit la copie, ou se garde de pouvoir le faire.
    EnEcriture,
    /// La copie est libre ; c'est l'instantané qu'un autre programme retient.
    Retenue,
    /// Demandé en route.
    Arretee,
    Rate(io::Error),
}

impl From<io::Error> for PasFigee {
    fn from(e: io::Error) -> Self {
        Self::Rate(e)
    }
}

/// Ce que `copie` contient maintenant, et sa taille et sa date : son éditeur peut ensuite l'enregistrer sans rien y changer.
///
/// L'instantané est à côté du dossier de `copie` ([`FIGEE`]), et s'efface quand le fichier rendu se ferme, ou si `jeton` se périme en
/// route.
pub fn figer(copie: &Path, jeton: &Jeton) -> Result<(File, fs::Metadata), PasFigee> {
    let mut source = sans_ecrivain(copie).map_err(|e| match est_tenu(&e) {
        true => PasFigee::EnEcriture,
        false => PasFigee::Rate(e),
    })?;
    let vue = source.metadata()?;
    let mut figee = tenir(&a_cote(copie)?).map_err(|e| match est_tenu(&e) {
        true => PasFigee::Retenue,
        false => PasFigee::Rate(e),
    })?;
    loop {
        if jeton.perime() {
            return Err(PasFigee::Arretee);
        }
        // Un trait à la fois, pour s'arrêter même au milieu d'un très gros fichier.
        if io::copy(&mut (&mut source).take(TRAIT as u64), &mut figee)? == 0 {
            break;
        }
    }
    figee.rewind()?;
    Ok((figee, vue))
}

/// `fichier`, vide, que personne d'autre n'ouvre tant que celui rendu vit, et qui s'efface quand il se ferme, même brutalement. Déjà
/// tenu, il est refusé ([`est_tenu`]).
pub fn tenir(fichier: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE.0)
        .open(fichier)
}

fn a_cote(copie: &Path) -> io::Result<PathBuf> {
    let dossier = copie
        .parent()
        .filter(|dossier| dossier.file_name().is_some());
    let dossier = dossier.ok_or(io::ErrorKind::InvalidInput)?;
    Ok(dossier.with_extension(FIGEE))
}

/// Vrai si `erreur` dit qu'un autre programme tient le fichier.
pub fn est_tenu(erreur: &io::Error) -> bool {
    let code = erreur.raw_os_error().map(|code| code as u32);
    code == Some(ERROR_SHARING_VIOLATION.0) || code == Some(ERROR_LOCK_VIOLATION.0)
}

/// Efface `copie` si elle a toujours ce `contenu` ; faux : elle reste. De la lecture à l'effacement, personne ne peut l'écrire ni la
/// remplacer.
pub fn effacer_si_c_est(copie: &Path, contenu: &str) -> io::Result<bool> {
    let ouverte = OpenOptions::new()
        .access_mode(FILE_GENERIC_READ.0 | DELETE.0)
        .share_mode(FILE_SHARE_READ.0)
        .open(copie);
    let mut fichier = match ouverte {
        Ok(fichier) => fichier,
        Err(e) if est_tenu(&e) => return Ok(false),
        Err(e) => return Err(e),
    };
    let mut somme = Sha256::new();
    let mut bloc = vec![0; 256 << 10];
    loop {
        match fichier.read(&mut bloc)? {
            0 => break,
            lus => somme.update(&bloc[..lus]),
        }
    }
    if empreinte(somme, (0, 0)).contenu != contenu {
        return Ok(false);
    }
    let voulu = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: poignée vivante, ouverte avec le droit d'effacer ; la structure et sa taille vont ensemble.
    unsafe {
        SetFileInformationByHandle(
            HANDLE(fichier.as_raw_handle()),
            FileDispositionInfo,
            (&raw const voulu).cast(),
            size_of_val(&voulu) as u32,
        )
    }?;
    Ok(true)
}

fn refus(erreur: io::Error) -> io::Result<Etat> {
    if erreur.kind() == io::ErrorKind::NotFound {
        Ok(Etat::Absente)
    } else if est_tenu(&erreur) {
        Ok(Etat::Tenue)
    } else {
        Err(erreur)
    }
}

/// Marque `copie` comme venue d'Internet, sans changer sa date.
pub fn marquer(copie: &Path) -> io::Result<()> {
    let date = fs::metadata(copie)?.modified()?;
    let mut flux = copie.as_os_str().to_owned();
    flux.push(FLUX_D_INTERNET);
    fs::write(flux, ZONE_INTERNET)?;
    let fichier = OpenOptions::new().write(true).open(copie)?;
    fichier.set_modified(date)
}

/// Ce que Windows lancerait, sur ce PC, pour ouvrir le fichier `nom` : chaque installation change ces associations (Git y met `.sh`,
/// Node `.js`…). Sans type, il s'ouvre comme un texte ([`classe_du_texte`]).
pub fn association(nom: &OsStr) -> Association {
    let _com = ComSta::initialiser();
    let nom = nom.to_string_lossy();
    let (point, classe) = match type_de_windows(&nom) {
        Some(genre) => {
            let point = format!(".{genre}");
            (point.clone(), point)
        }
        None => (TEXTE.to_owned(), classe_du_texte()),
    };
    let point = vers_wide(OsStr::new(&point));
    Association {
        // SAFETY: `point` est terminé par 0 et vit pendant l'appel.
        dangereux: unsafe { AssocIsDangerous(PCWSTR(point.as_ptr())) }.as_bool(),
        // `None` : aucune, ou une appli du Store, qui n'exécute rien.
        commande: demander(ASSOCSTR_COMMAND, &classe),
    }
}

/// La classe de Windows qui ouvre les textes, celle que l'utilisateur a choisie. À donner à Windows pour lui faire ouvrir un fichier
/// sans type : ce qu'il lance est alors ce qu'[`association`] a dit.
pub(crate) fn classe_du_texte() -> String {
    demander(ASSOCSTR_PROGID, TEXTE).unwrap_or_else(|| TEXTE.to_owned())
}

/// Ce que Windows dit de `classe`, un type (« .txt ») ou un nom de classe.
fn demander(quoi: ASSOCSTR, classe: &str) -> Option<String> {
    let classe = vers_wide(OsStr::new(classe));
    let mut tampon = vec![0u16; 4096];
    let mut long = tampon.len() as u32;
    // SAFETY: `classe` est terminée par 0 ; le tampon et sa longueur vont ensemble et vivent pendant l'appel. Lecture seule.
    let rendu = unsafe {
        AssocQueryStringW(
            ASSOCF_NONE,
            quoi,
            PCWSTR(classe.as_ptr()),
            PCWSTR::null(),
            Some(PWSTR(tampon.as_mut_ptr())),
            &mut long,
        )
    };
    rendu.ok().ok()?;
    let fin = tampon.iter().position(|&c| c == 0).unwrap_or(tampon.len());
    Some(String::from_utf16_lossy(&tampon[..fin]))
}

/// Quand l'utilisateur a ouvert sa session de Windows, en secondes Unix : plus aucun de ses programmes n'est d'avant.
pub fn ouverture_de_session() -> Option<i64> {
    let mut rendu = PWSTR::null();
    let mut octets = 0;
    // SAFETY: les deux pointeurs de sortie vivent pendant l'appel ; Windows alloue ce qu'il rend.
    unsafe {
        WTSQuerySessionInformationW(
            None,
            WTS_CURRENT_SESSION,
            WTSSessionInfo,
            &mut rendu,
            &mut octets,
        )
    }
    .ok()?;
    if rendu.is_null() {
        return None;
    }
    let entier = octets as usize >= size_of::<WTSINFOW>();
    // SAFETY: Windows a rendu au moins un `WTSINFOW` entier à cette adresse, et rien ne le libère avant `WTSFreeMemory`.
    let instant = entier.then(|| unsafe { rendu.0.cast::<WTSINFOW>().read_unaligned().LogonTime });
    // SAFETY: ce que `WTSQuerySessionInformationW` a alloué, rendu une fois.
    unsafe { WTSFreeMemory(rendu.0.cast()) };
    // De 1601 à 1970, en unités de 100 ns.
    instant
        .filter(|&i| i > 0)
        .map(|i| (i - 116_444_736_000_000_000) / 10_000_000)
}

/// Maintenant, en secondes Unix.
pub fn maintenant() -> i64 {
    let depuis = SystemTime::now().duration_since(UNIX_EPOCH);
    depuis.map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::AtomicU64;

    use recif_core::distant::ouvrable::{Ouvrable, refus};

    use super::*;

    fn lue(copie: &Path) -> Empreinte {
        match examiner(copie).unwrap() {
            Etat::Lue(empreinte) => empreinte,
            Etat::Absente => panic!("absente"),
            Etat::Tenue => panic!("tenue"),
        }
    }

    #[test]
    fn tenue_en_ecriture_elle_attend() {
        let ici = tempfile::tempdir().unwrap();
        let copie = ici.path().join("notes.md");
        assert!(examiner(&copie).unwrap() == Etat::Absente);
        fs::write(&copie, "abc").unwrap();
        let ecrivain = OpenOptions::new().append(true).open(&copie).unwrap();
        assert!(examiner(&copie).unwrap() == Etat::Tenue);
        drop(ecrivain);
        // Un lecteur, lui, ne la tient pas.
        let _lecteur = File::open(&copie).unwrap();
        let vue = lue(&copie);
        assert_eq!(vue.taille, 3);
        assert!(vue.contenu.starts_with("ba7816bf"));
    }

    #[test]
    fn la_marque_ne_change_ni_le_contenu_ni_la_date() {
        let ici = tempfile::tempdir().unwrap();
        let copie = ici.path().join("notes.md");
        fs::write(&copie, "abc").unwrap();
        let hier = SystemTime::now() - std::time::Duration::from_secs(86_400);
        File::options()
            .write(true)
            .open(&copie)
            .unwrap()
            .set_modified(hier)
            .unwrap();
        let avant = lue(&copie);
        marquer(&copie).unwrap();
        assert!(lue(&copie) == avant);
        let marque = fs::read_to_string(ici.path().join("notes.md:Zone.Identifier")).unwrap();
        assert!(marque.contains("ZoneId=3"));
    }

    /// Les seules associations sûres de toute installation de Windows.
    #[test]
    fn windows_dit_ce_qu_il_lance() {
        for nom in ["a.exe", "a.bat", ".BAT", "a.exe.", "a.exe  "] {
            let lancee = association(OsStr::new(nom));
            assert!(lancee.dangereux, "{nom}");
            assert!(refus(Ouvrable::Document, &lancee).is_some(), "{nom}");
        }
        assert!(!association(OsStr::new("a.genre-inconnu-de-tous")).dangereux);
    }

    /// Ce que ce PC lance pour un texte, rien d'autre : Windows, interrogé sur un nom sans type, le dirait dangereux.
    #[test]
    fn un_nom_sans_type_va_a_l_editeur_de_texte() {
        let texte = association(OsStr::new("a.txt"));
        for nom in ["Makefile", "Dockerfile", "hosts", "notes "] {
            let lancee = association(OsStr::new(nom));
            assert_eq!(lancee, texte, "{nom}");
            assert_eq!(
                refus(Ouvrable::Document, &lancee),
                None,
                "{nom} : {lancee:?}"
            );
        }
    }

    /// Il vaut pour la génération 1.
    fn jeton(courante: u64) -> Jeton {
        Jeton::new(Arc::new(AtomicU64::new(courante)), 1)
    }

    /// Arrêtée, elle ne laisse rien ; et un antivirus qui retient l'instantané ne passe pas pour l'éditeur.
    #[test]
    fn ce_qui_empeche_de_figer_se_distingue() {
        let ici = tempfile::tempdir().unwrap();
        let dossier = ici.path().join("17");
        fs::create_dir(&dossier).unwrap();
        let copie = dossier.join("notes.md");
        fs::write(&copie, "abc").unwrap();
        assert!(matches!(figer(&copie, &jeton(2)), Err(PasFigee::Arretee)));
        assert_eq!(fs::read_dir(ici.path()).unwrap().count(), 1);
        let _antivirus = tenir(&ici.path().join("17.envoi")).unwrap();
        assert!(matches!(figer(&copie, &jeton(1)), Err(PasFigee::Retenue)));
    }

    /// L'instantané ne tient pas la copie, ne se voit pas dans son dossier, et ne laisse rien.
    #[test]
    fn figee_elle_s_enregistre_encore() {
        let ici = tempfile::tempdir().unwrap();
        let dossier = ici.path().join("17");
        fs::create_dir(&dossier).unwrap();
        let copie = dossier.join("notes.md");
        fs::write(&copie, "abc").unwrap();
        let ecrivain = OpenOptions::new().append(true).open(&copie).unwrap();
        assert!(matches!(
            figer(&copie, &jeton(1)),
            Err(PasFigee::EnEcriture)
        ));
        drop(ecrivain);
        let (mut figee, vue) = figer(&copie, &jeton(1)).unwrap();
        fs::write(&copie, "autre chose").unwrap();
        let mut dit = String::new();
        figee.read_to_string(&mut dit).unwrap();
        assert_eq!((dit.as_str(), vue.len()), ("abc", 3));
        assert_eq!(fs::read_dir(&dossier).unwrap().count(), 1);
        drop(figee);
        assert_eq!(fs::read_dir(ici.path()).unwrap().count(), 1);
    }

    /// Un éditeur l'a changée depuis, ou y écrit : elle reste.
    #[test]
    fn seule_une_copie_inchangee_s_efface() {
        let ici = tempfile::tempdir().unwrap();
        let copie = ici.path().join("notes.md");
        fs::write(&copie, "abc").unwrap();
        let connue = lue(&copie).contenu;
        let ecrivain = OpenOptions::new().append(true).open(&copie).unwrap();
        assert!(!effacer_si_c_est(&copie, &connue).unwrap());
        drop(ecrivain);
        fs::write(&copie, "abd").unwrap();
        assert!(!effacer_si_c_est(&copie, &connue).unwrap());
        assert_eq!(fs::read_to_string(&copie).unwrap(), "abd");
        fs::write(&copie, "abc").unwrap();
        assert!(effacer_si_c_est(&copie, &connue).unwrap());
        assert!(!copie.exists());
    }

    /// Lue en plusieurs traits, son empreinte est celle du tout.
    #[test]
    fn une_grosse_copie_se_lit_entiere() {
        let ici = tempfile::tempdir().unwrap();
        let copie = ici.path().join("gros.bin");
        let contenu: Vec<u8> = (0..TRAIT + 5).map(|i| (i % 251) as u8).collect();
        fs::write(&copie, &contenu).unwrap();
        let attendue = empreinte(Sha256::new_with_prefix(&contenu), (0, 0)).contenu;
        assert_eq!(lue(&copie).contenu, attendue);
    }

    #[test]
    fn la_session_s_est_ouverte_avant_maintenant() {
        let ouverte = ouverture_de_session().expect("la session de cet essai");
        assert!(ouverte > 1_600_000_000 && ouverte <= maintenant());
    }
}
