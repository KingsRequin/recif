//! Tout ce qui s'écrit ici (R3007) : à côté, vidé sur le disque, relu par son empreinte, puis à sa place d'un seul appel.
//! Coupé n'importe où, le fichier visé est celui d'avant ou le neuf, jamais un morceau.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_DELETE_ON_CLOSE, FILE_SHARE_READ, GetDiskFreeSpaceExW,
    GetFileVersionInfoSizeW, GetFileVersionInfoW, MOVEFILE_REPLACE_EXISTING,
    MOVEFILE_WRITE_THROUGH, MoveFileExW, VS_FIXEDFILEINFO, VerQueryValueW,
};
use windows::core::{PCWSTR, w};

use crate::EN_ESSAI;
use crate::manifeste::Version;

/// Ce qui n'a pas encore pris sa place.
pub const NEUF: &str = ".neuf";
const TRANCHE: usize = 1024 * 1024;

/// Une jonction dans le chemin ne doit pas transporter une écriture ou un effacement ailleurs.
fn sans_lien(chemin: &Path) -> io::Result<()> {
    for morceau in chemin.ancestors().filter(|p| !p.as_os_str().is_empty()) {
        match fs::symlink_metadata(morceau) {
            Ok(lu) if lu.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 => {
                return Err(io::Error::other("le chemin contient un lien"));
            }
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

/// Avant chaque appel qui écrit. Dans un essai, hors du dossier temporaire, il panique avant d'agir.
fn appel(chemin: &Path, partiel: impl FnOnce()) -> io::Result<()> {
    assert!(
        !EN_ESSAI || chemin.starts_with(std::env::temp_dir()),
        "un essai écrit hors du dossier temporaire"
    );
    if let Some(parent) = chemin.parent() {
        sans_lien(parent)?;
    }
    #[cfg(any(test, feature = "garde-essais"))]
    return crate::coupure::passer(partiel);
    #[cfg(not(any(test, feature = "garde-essais")))]
    {
        drop(partiel);
        Ok(())
    }
}

/// `<nom complet><suffixe>`, dans le même dossier.
pub fn a_cote(chemin: &Path, suffixe: &str) -> PathBuf {
    let mut nom = chemin.as_os_str().to_owned();
    nom.push(suffixe);
    nom.into()
}

/// Les unités UTF-16 que Windows attend, avec leur fin.
pub(crate) fn large(texte: &OsStr) -> Vec<u16> {
    texte.encode_wide().chain([0]).collect()
}

/// Un fichier qui se remplit : l'empreinte de ce qu'il a reçu se calcule en route.
pub struct Ecriture {
    fichier: File,
    chemin: PathBuf,
    somme: Sha256,
    ecrits: u64,
}

impl Ecriture {
    pub fn nouvelle(chemin: &Path) -> io::Result<Self> {
        // Il peut rester un provisoire d'une écriture coupée. Ne jamais le tronquer en place.
        effacer(chemin)?;
        appel(chemin, || {
            let _ = File::create_new(chemin);
        })?;
        Ok(Self {
            fichier: File::create_new(chemin)?,
            chemin: chemin.to_owned(),
            somme: Sha256::new(),
            ecrits: 0,
        })
    }

    pub fn ecrits(&self) -> u64 {
        self.ecrits
    }

    /// Vide le fichier sur le disque, le relit, et rend son empreinte : un disque qui rend autre chose que ce qu'il a reçu
    /// est une erreur.
    pub fn finir(self) -> io::Result<String> {
        appel(&self.chemin, || {})?;
        // Un essai simule une coupure du programme, pas du courant : des milliers de vidages n'y prouveraient rien.
        #[cfg(not(test))]
        self.fichier.sync_all()?;
        drop(self.fichier);
        let recue = en_chiffres(self.somme);
        if empreinte(&self.chemin)? != recue {
            return Err(abime());
        }
        Ok(recue)
    }
}

impl Write for Ecriture {
    fn write(&mut self, octets: &[u8]) -> io::Result<usize> {
        appel(&self.chemin, || {
            let _ = (&self.fichier).write_all(&octets[..octets.len() / 2]);
        })?;
        let ecrits = self.fichier.write(octets)?;
        self.somme.update(&octets[..ecrits]);
        self.ecrits += ecrits as u64;
        Ok(ecrits)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.fichier.flush()
    }
}

fn abime() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "le fichier n'est pas celui qu'on attend",
    )
}

/// Vrai pour un fichier qui n'a pas l'empreinte promise.
pub fn est_abime(erreur: &io::Error) -> bool {
    erreur.kind() == io::ErrorKind::InvalidData
}

fn en_chiffres(somme: Sha256) -> String {
    somme
        .finalize()
        .iter()
        .map(|octet| format!("{octet:02x}"))
        .collect()
}

/// Le SHA-256 de ce fichier, en chiffres minuscules.
pub fn empreinte(chemin: &Path) -> io::Result<String> {
    empreinte_du_fichier(&mut File::open(chemin)?)
}

/// Refuser les modifications et le remplacement du fichier jusqu'au lancement.
pub fn programme_verifie(chemin: &Path, attendue: &str) -> io::Result<File> {
    sans_lien(chemin)?;
    let mut fichier = File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ.0)
        .open(chemin)?;
    if empreinte_du_fichier(&mut fichier)? != attendue {
        return Err(abime());
    }
    Ok(fichier)
}

fn empreinte_du_fichier(fichier: &mut File) -> io::Result<String> {
    let mut somme = Sha256::new();
    let mut tranche = vec![0; TRANCHE];
    loop {
        match fichier.read(&mut tranche)? {
            0 => return Ok(en_chiffres(somme)),
            lus => somme.update(&tranche[..lus]),
        }
    }
}

/// Copie `source` sous le nom `cible`, encore à personne, vidée et relue ; en erreur si elle n'a pas l'empreinte `attendue`.
/// Rend son empreinte. En erreur, rien n'en reste.
pub fn copier_a_cote(source: &Path, cible: &Path, attendue: Option<&str>) -> io::Result<String> {
    let copier = || {
        let mut lue = File::open(source)?;
        let mut ecriture = Ecriture::nouvelle(cible)?;
        let mut tranche = vec![0; TRANCHE];
        loop {
            match lue.read(&mut tranche)? {
                0 => break,
                lus => ecriture.write_all(&tranche[..lus])?,
            }
        }
        let copiee = ecriture.finir()?;
        if attendue.is_some_and(|attendue| attendue != copiee) {
            return Err(abime());
        }
        Ok(copiee)
    };
    copier().inspect_err(|_| {
        let _ = effacer(cible);
    })
}

/// Copie `source` à la place de `cible`, d'un coup.
pub fn copier(source: &Path, cible: &Path, attendue: Option<&str>) -> io::Result<String> {
    let neuf = a_cote(cible, NEUF);
    let copiee = copier_a_cote(source, &neuf, attendue)?;
    prendre_la_place(&neuf, cible)?;
    Ok(copiee)
}

/// `neuf` prend le nom `cible`, dont l'ancien fichier disparaît : un seul appel de Windows, écrit sur le disque avant de
/// rendre la main. Un programme qui tourne ne se remplace pas ainsi : erreur, et rien n'a changé.
pub fn prendre_la_place(neuf: &Path, cible: &Path) -> io::Result<()> {
    appel(cible, || {})?;
    let (de, vers) = (large(neuf.as_os_str()), large(cible.as_os_str()));
    // SAFETY: deux textes finis par un zéro, vivants pendant l'appel.
    unsafe {
        MoveFileExW(
            PCWSTR(de.as_ptr()),
            PCWSTR(vers.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    }
    .map_err(|_| io::Error::last_os_error())
}

pub fn creer_dossier(dossier: &Path) -> io::Result<()> {
    sans_lien(dossier)?;
    if dossier.is_dir() {
        return Ok(());
    }
    appel(dossier, || {})?;
    fs::create_dir_all(dossier)
}

/// Réserve le dossier en un seul appel. S'il existe déjà, rien de son contenu n'est à nous.
pub(crate) fn creer_dossier_neuf(dossier: &Path) -> io::Result<()> {
    appel(dossier, || {})?;
    fs::create_dir(dossier)
}

/// Absent, il est déjà effacé.
pub fn effacer(chemin: &Path) -> io::Result<()> {
    if !present(chemin) {
        return Ok(());
    }
    appel(chemin, || {})?;
    fs::remove_file(chemin)
}

/// De même pour un dossier et ses fichiers ; il n'a pas de sous-dossier. D'un lien vers un autre, seul le lien s'en va.
pub fn effacer_dossier(dossier: &Path) -> io::Result<()> {
    if fs::symlink_metadata(dossier)
        .is_ok_and(|lu| lu.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0)
    {
        appel(dossier, || {})?;
        return fs::remove_dir(dossier);
    }
    for fichier in noms(dossier) {
        effacer(&dossier.join(fichier))?;
    }
    if !dossier.is_dir() {
        return Ok(());
    }
    appel(dossier, || {})?;
    fs::remove_dir(dossier)
}

/// Ce que contient ce dossier ; rien s'il est absent.
pub fn noms(dossier: &Path) -> Vec<String> {
    let entrees = fs::read_dir(dossier).into_iter().flatten().flatten();
    entrees
        .filter_map(|entree| entree.file_name().into_string().ok())
        .collect()
}

/// Vrai si un fichier peut naître là : Windows répond « accès refusé » aussi pour un programme qui tourne ou un fichier tenu.
pub fn peut_ecrire(dossier: &Path) -> bool {
    // Windows retire le témoin par sa poignée, même si le programme est interrompu.
    for rang in 0..16 {
        let temoin = dossier.join(format!("recif-ecrit-{}-{rang}.tmp", std::process::id()));
        let essai = appel(&temoin, || {}).and_then(|()| {
            File::options()
                .write(true)
                .create_new(true)
                .share_mode(0)
                .custom_flags(FILE_FLAG_DELETE_ON_CLOSE.0)
                .open(&temoin)
        });
        match essai {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            _ => return essai.is_ok(),
        }
    }
    false
}

/// La version que ce programme porte dans ses ressources ; `None` s'il n'en porte pas.
pub fn version_de(exe: &Path) -> Option<Version> {
    let nom = large(exe.as_os_str());
    // SAFETY: texte fini par un zéro, vivant pendant l'appel.
    let taille = unsafe { GetFileVersionInfoSizeW(PCWSTR(nom.as_ptr()), None) };
    let mut lue = vec![0u8; taille as usize];
    if lue.is_empty() {
        return None;
    }
    let mut fixe = std::ptr::null_mut();
    let mut octets = 0;
    // SAFETY: tampon de la taille annoncée ; ce que rend le second appel y pointe, et n'est lu que s'il y tient.
    let fixe = unsafe {
        GetFileVersionInfoW(PCWSTR(nom.as_ptr()), None, taille, lue.as_mut_ptr().cast()).ok()?;
        VerQueryValueW(lue.as_ptr().cast(), w!("\\"), &mut fixe, &mut octets)
            .ok()
            .ok()?;
        if (octets as usize) < size_of::<VS_FIXEDFILEINFO>() {
            return None;
        }
        fixe.cast::<VS_FIXEDFILEINFO>().read_unaligned()
    };
    let [majeure, mineure] = [fixe.dwFileVersionMS >> 16, fixe.dwFileVersionMS & 0xFFFF];
    let correctif = fixe.dwFileVersionLS >> 16;
    format!("{majeure}.{mineure}.{correctif}").parse().ok()
}

pub fn present(chemin: &Path) -> bool {
    fs::symlink_metadata(chemin).is_ok()
}

/// `None` si le fichier est absent ou ne se comprend pas : ces fichiers prennent leur place d'un coup, un autre contenu
/// n'est pas de nous. En erreur, il est là, mais tenu.
pub fn lire_json<T: DeserializeOwned>(chemin: &Path) -> io::Result<Option<T>> {
    let octets = recif_core::stockage::lire_octets(chemin)?;
    Ok(octets.and_then(|octets| serde_json::from_slice(&octets).ok()))
}

pub fn ecrire_json<T: Serialize>(chemin: &Path, valeur: &T) -> io::Result<()> {
    poser_octets(chemin, &serde_json::to_vec(valeur)?)
}

pub fn poser_octets(chemin: &Path, octets: &[u8]) -> io::Result<()> {
    let neuf = a_cote(chemin, NEUF);
    let mut ecriture = Ecriture::nouvelle(&neuf)?;
    ecriture.write_all(octets)?;
    ecriture.finir()?;
    prendre_la_place(&neuf, chemin)
}

/// Les octets que ce compte peut encore écrire là.
pub fn place_libre(dossier: &Path) -> io::Result<u64> {
    #[cfg(any(test, feature = "garde-essais"))]
    if let Some(libre) = crate::coupure::place() {
        return Ok(libre);
    }
    let nom = large(dossier.as_os_str());
    let mut libre = 0;
    // SAFETY: texte fini par un zéro et sortie locale, vivants pendant l'appel.
    unsafe { GetDiskFreeSpaceExW(PCWSTR(nom.as_ptr()), Some(&mut libre), None, None) }
        .map_err(|_| io::Error::last_os_error())?;
    Ok(libre)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coupure::{Accident, Fin, essayer};

    #[test]
    fn une_jonction_ne_recoit_pas_les_fichiers_de_mise_a_jour() {
        let dossier = tempfile::tempdir().unwrap();
        let autre = tempfile::tempdir().unwrap();
        let lien = dossier.path().join("attente");
        recif_sys::jonction::creer(&lien, autre.path()).unwrap();
        assert!(creer_dossier(&lien).is_err());
        assert!(creer_dossier(&lien.join("version")).is_err());
        assert!(Ecriture::nouvelle(&lien.join("fichier")).is_err());
        assert!(noms(autre.path()).is_empty());
    }

    #[test]
    fn le_test_d_ecriture_preserve_les_temoins_existants() {
        let dossier = tempfile::tempdir().unwrap();
        let autre = dossier
            .path()
            .join(format!("recif-ecrit-{}-0.tmp", std::process::id()));
        fs::write(&autre, "à conserver").unwrap();
        assert!(peut_ecrire(dossier.path()));
        assert_eq!(fs::read_to_string(autre).unwrap(), "à conserver");
        assert_eq!(noms(dossier.path()).len(), 1);
    }

    #[test]
    fn un_provisoire_lie_ne_tronque_pas_son_original() {
        let dossier = tempfile::tempdir().unwrap();
        let autre = dossier.path().join("original");
        let cible = dossier.path().join("journal.neuf");
        fs::write(&autre, "à conserver").unwrap();
        fs::hard_link(&autre, &cible).unwrap();
        let mut sortie = Ecriture::nouvelle(&cible).unwrap();
        sortie.write_all(b"neuf").unwrap();
        sortie.finir().unwrap();
        assert_eq!(fs::read_to_string(autre).unwrap(), "à conserver");
    }

    #[test]
    fn coupee_n_importe_ou_une_copie_laisse_l_ancien_ou_le_neuf() {
        let dossier = tempfile::tempdir().unwrap();
        let (source, cible) = (dossier.path().join("s"), dossier.path().join("c"));
        fs::write(&source, "le neuf").unwrap();
        // Retirer un provisoire laissé par une coupure ajoute un appel aux quatre de la copie.
        let provisoire = a_cote(&cible, NEUF);
        for reste in [false, true] {
            let nombre = 4 + usize::from(reste);
            for quand in 0..=nombre {
                fs::write(&cible, "l'ancien").unwrap();
                effacer(&provisoire).unwrap();
                if reste {
                    fs::write(&provisoire, "inachevé").unwrap();
                }
                let fin = essayer(quand, Accident::Arret, || {
                    copier(&source, &cible, None).unwrap()
                });
                let finie = quand == nombre;
                assert_eq!(matches!(fin, Fin::Entiere(_, n) if n == nombre), finie);
                assert_eq!(
                    fs::read_to_string(&cible).unwrap(),
                    if finie { "le neuf" } else { "l'ancien" }
                );
            }
        }
    }

    #[test]
    fn une_autre_empreinte_ne_prend_pas_la_place() {
        let dossier = tempfile::tempdir().unwrap();
        let (source, cible) = (dossier.path().join("s"), dossier.path().join("c"));
        fs::write(&source, "abc").unwrap();
        fs::write(&cible, "l'ancien").unwrap();
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(est_abime(
            &copier(&source, &cible, Some(&abc.replace('b', "c"))).unwrap_err()
        ));
        assert_eq!(noms(dossier.path()), ["c", "s"]);
        assert_eq!(fs::read_to_string(&cible).unwrap(), "l'ancien");
        assert_eq!(copier(&source, &cible, Some(abc)).unwrap(), abc);
        assert_eq!(fs::read_to_string(&cible).unwrap(), "abc");
    }

    /// Suivre un lien effacerait les fichiers d'un autre dossier.
    #[test]
    fn d_un_lien_seul_le_lien_s_en_va() {
        let racine = tempfile::tempdir().unwrap();
        let (autre, lien) = (racine.path().join("autre"), racine.path().join("0.0.9"));
        fs::create_dir(&autre).unwrap();
        fs::write(autre.join("sien"), "à lui").unwrap();
        let mklink = std::process::Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .args([&lien, &autre])
            .output()
            .unwrap();
        assert!(mklink.status.success());
        effacer_dossier(&lien).unwrap();
        assert!(!present(&lien));
        assert_eq!(fs::read_to_string(autre.join("sien")).unwrap(), "à lui");
    }

    #[test]
    fn la_version_d_un_programme_se_lit() {
        let windows = std::env::var_os("SystemRoot").unwrap();
        let notepad = Path::new(&windows).join("System32").join("notepad.exe");
        // Windows ment parfois sur la sienne à un programme sans manifeste.
        assert!(version_de(&notepad).unwrap() >= "6.0.0".parse().unwrap());
        assert_eq!(version_de(&std::env::current_exe().unwrap()), None);
        assert_eq!(version_de(Path::new("rien.exe")), None);
    }

    #[test]
    #[should_panic(expected = "hors du dossier temporaire")]
    fn un_essai_n_ecrit_pas_ailleurs() {
        let _ = effacer(&std::env::current_exe().unwrap());
    }
}
