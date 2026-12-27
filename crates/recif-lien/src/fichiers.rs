//! Poser un fichier à la place d'un autre, que Windows tient peut-être : la porte qui tourne, la DLL que l'Explorateur a
//! chargée. À tout instant, le nom visé porte l'ancien ou le neuf, entier.

use std::env;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process;

use windows::core::{BOOL, HSTRING, PCWSTR};

/// Un essai n'écrit que dans le dossier temporaire : il panique ici.
#[track_caller]
pub(crate) fn permis(chemin: &Path) {
    let temporaire = || {
        let court = env::temp_dir();
        // Windows peut le dire en nom court, et un essai en nom long.
        let long = fs::canonicalize(&court).unwrap_or_default();
        let long = long.to_string_lossy();
        let long = long.strip_prefix(r"\\?\").unwrap_or(&long);
        chemin.starts_with(&court) || !long.is_empty() && chemin.starts_with(long)
    };
    assert!(
        !crate::EN_ESSAI || temporaire(),
        "garde-fou des fichiers : un essai allait écrire hors du dossier temporaire"
    );
}

/// Donne ce `contenu` à `cible`, si elle ne l'a pas. Il s'écrit à côté, se relit, puis prend la place d'un coup : coupé ou
/// en échec, il laisse la cible entière. Encore tenue, elle est mise de côté, et part à la pose suivante.
pub(crate) fn poser(contenu: &[u8], cible: &Path) -> io::Result<()> {
    permis(cible);
    if est(contenu, cible) {
        oublier_les_anciens(cible);
        return Ok(());
    }
    if let Some(dossier) = cible.parent() {
        fs::create_dir_all(dossier)?;
    }
    let neuf = a_cote(cible, ".neuf");
    let issue = ecrire(contenu, &neuf).and_then(|()| prendre_la_place(&neuf, cible));
    if issue.is_err() {
        let _ = fs::remove_file(&neuf);
    }
    issue
}

/// Vrai si `cible` a ce contenu.
pub(crate) fn est(contenu: &[u8], cible: &Path) -> bool {
    fs::read(cible).is_ok_and(|lu| lu == contenu)
}

/// Supprime ce fichier, s'il est là. Tenu, il va dans le dossier temporaire si `ecarter`, ce que Windows permet pour un
/// programme chargé. En erreur, il est encore là.
pub(crate) fn retirer(fichier: &Path, ecarter: bool) -> io::Result<()> {
    permis(fichier);
    let echec = match fs::remove_file(fichier) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => e,
        _ => return Ok(()),
    };
    let Some(nom) = fichier.file_name().filter(|_| ecarter) else {
        return Err(echec);
    };
    let ailleurs = (0u32..).map(|rang| {
        let mut a_part = OsString::from(format!("{}-{rang}-", process::id()));
        a_part.push(nom);
        env::temp_dir().join(a_part)
    });
    let mut libres = ailleurs.filter(|ailleurs| !ailleurs.exists());
    fs::rename(fichier, libres.next().expect("un rang est libre"))
}

/// Supprime ce dossier à nous et ce qu'il porte, s'il est là, sans suivre un lien.
pub(crate) fn retirer_le_dossier(dossier: &Path) -> io::Result<()> {
    permis(dossier);
    match fs::remove_dir_all(dossier) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn ecrire(contenu: &[u8], neuf: &Path) -> io::Result<()> {
    let mut fichier = File::create(neuf)?;
    fichier.write_all(contenu)?;
    fichier.sync_all()?;
    drop(fichier);
    if est(contenu, neuf) {
        Ok(())
    } else {
        Err(io::Error::other("la copie ne se relit pas"))
    }
}

fn prendre_la_place(neuf: &Path, cible: &Path) -> io::Result<()> {
    // Sans cible, un ancien est tout ce qui reste : il ne part qu'une fois la neuve en place.
    if cible.exists() {
        oublier_les_anciens(cible);
    }
    match fs::rename(neuf, cible) {
        Ok(()) => {
            oublier_les_anciens(cible);
            return Ok(());
        }
        Err(echec) if !cible.exists() => return Err(echec),
        Err(_) => {}
    }
    let mut noms = (1u32..).map(|rang| match rang {
        1 => a_cote(cible, ".old"),
        _ => a_cote(cible, &format!(".{rang}.old")),
    });
    let ancien = noms.find(|nom| !nom.exists()).expect("un rang est libre");
    remplacer(neuf, cible, &ancien).inspect_err(|_| {
        // Windows a pu s'arrêter entre ses deux renommages.
        if !cible.exists() {
            let _ = fs::rename(&ancien, cible);
        }
    })
}

/// Un seul appel de Windows : tué ici, Récif ne laisse pas la cible sans nom, que des clés visent.
fn remplacer(neuf: &Path, cible: &Path, ancien: &Path) -> io::Result<()> {
    windows::core::link!("kernel32.dll" "system" fn ReplaceFileW(remplace: PCWSTR, neuf: PCWSTR, ancien: PCWSTR, comment: u32, exclu: *const core::ffi::c_void, reserve: *const core::ffi::c_void) -> BOOL);
    /// `REPLACEFILE_IGNORE_MERGE_ERRORS` : des droits ou des dates qui ne se reprennent pas n'arrêtent rien.
    const SANS_LES_DROITS: u32 = 2;
    let [neuf, cible, ancien] = [neuf, cible, ancien].map(|c| HSTRING::from(c.as_os_str()));
    let (cible, neuf, ancien) = (
        PCWSTR(cible.as_ptr()),
        PCWSTR(neuf.as_ptr()),
        PCWSTR(ancien.as_ptr()),
    );
    // SAFETY: trois chaînes terminées par 0, vivantes pendant l'appel ; les deux derniers pointeurs peuvent manquer.
    let fait = unsafe {
        let rien = std::ptr::null();
        ReplaceFileW(cible, neuf, ancien, SANS_LES_DROITS, rien, rien)
    };
    if fait.as_bool() {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Ceux que plus personne ne tient.
fn oublier_les_anciens(cible: &Path) {
    let (Some(dossier), Some(nom)) = (cible.parent(), cible.file_name()) else {
        return;
    };
    let nom = nom.to_string_lossy();
    for fichier in noms(dossier) {
        if fichier.starts_with(&*nom) && fichier.ends_with(".old") {
            let _ = fs::remove_file(dossier.join(fichier));
        }
    }
}

/// Les noms des fichiers de ce dossier ; aucun s'il manque.
pub(crate) fn noms(dossier: &Path) -> Vec<String> {
    let entrees = fs::read_dir(dossier).into_iter().flatten().flatten();
    let noms = entrees.filter(|entree| entree.path().is_file());
    noms.filter_map(|entree| entree.file_name().into_string().ok())
        .collect()
}

fn a_cote(chemin: &Path, suffixe: &str) -> PathBuf {
    let mut nom = chemin.as_os_str().to_owned();
    nom.push(suffixe);
    nom.into()
}

#[cfg(test)]
pub(crate) mod tests;
