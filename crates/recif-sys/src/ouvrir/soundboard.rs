//! Une appli de soundboard, facultative : installée, Récif lui donne un son (`<appli> son "<fichier>"`). Lancée pour cela, ou déjà
//! ouverte, elle fait le reste, la découpe et ses refus compris.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use super::processus::{Environnement, creer, est_un_fichier};
use super::{Introuvable, exiger_present};
use crate::dossiers::appdata_local;

/// Où l'installe son installeur, dans `AppData\Local` : le seul endroit où elle se cherche.
const EXE: &str = r"Programs\Pado\pado.exe";
/// Ce qu'elle attend avant le fichier.
const AJOUTER: &str = "son";

/// Vrai si elle est installée. Lit le disque : sur un ouvrier.
pub fn soundboard_installee() -> bool {
    exe_dans(appdata_local()).is_some()
}

fn exe_dans(local: Option<PathBuf>) -> Option<PathBuf> {
    let exe = local?.join(EXE);
    est_un_fichier(&exe).then_some(exe)
}

/// Donne `son` à l'appli de soundboard, sans attendre ce qu'elle en fait.
pub fn ajouter_a_la_soundboard(son: &Path) -> io::Result<()> {
    ajouter(appdata_local(), son)
}

fn ajouter(local: Option<PathBuf>, son: &Path) -> io::Result<()> {
    exiger_present(son)?;
    // Elle a pu partir depuis que la ligne se montre.
    let absent = || io::Error::new(io::ErrorKind::NotFound, Introuvable::Soundboard);
    let exe = exe_dans(local).ok_or_else(absent)?;
    let dossier = exe.parent().unwrap_or(&exe);
    creer(&exe, &arguments(son)?, dossier, &Environnement::actuel())
}

fn arguments(son: &Path) -> io::Result<[OsString; 2]> {
    // Elle lit ses arguments en Unicode, et s'arrêterait net sur un autre.
    if son.to_str().is_none() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidFilename,
            "la soundboard ne sait pas lire ce nom",
        ));
    }
    Ok([AJOUTER.into(), son.into()])
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::panic::{AssertUnwindSafe, catch_unwind};

    use super::super::distant::tests::decouper;
    use super::super::processus::ligne_de_commande;
    use super::super::{
        GARDE_FOU_DES_LANCEMENTS, chemin_absent, nom_change, programme_introuvable,
    };
    use super::*;
    use crate::incidents::message_de_panique;

    /// Un `AppData\Local` où elle est installée, et un son à côté.
    fn installe() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let racine = tempfile::tempdir().unwrap();
        let local = racine.path().join("Local");
        let exe = local.join(EXE);
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::write(&exe, "").unwrap();
        let son = racine.path().join("a.mp3");
        fs::write(&son, "").unwrap();
        (racine, local, son)
    }

    /// Ce qu'elle reçoit est le chemin, unité par unité.
    #[test]
    fn le_nom_arrive_entier() {
        let long = "é".repeat(251);
        for nom in [
            "un deux  trois.mp3",
            "Été à Nîmes œuvre 日本 🦈.mp3",
            "a & calc & b.mp3",
            "%USERNAME% %%.mp3",
            "-rf --son.mp3",
            "^a|b!c;d,e=f'g'.mp3",
            "$(calc) `a` (1) [2] {3}.mp3",
            " devant.mp3",
            "son",
            long.as_str(),
        ] {
            for dossier in [r"D:\", r"D:\Mes sons\-x", r"C:\a\"] {
                let son = Path::new(dossier).join(nom);
                let exe = Path::new(r"C:\Un dossier\appli.exe");
                let ligne = ligne_de_commande(exe.as_os_str(), &arguments(&son).unwrap()).unwrap();
                let recus = decouper(&ligne[..ligne.len() - 1]);
                assert_eq!(recus, [exe.as_os_str(), "son".as_ref(), son.as_os_str()]);
            }
        }
    }

    #[test]
    fn un_nom_qu_elle_ne_lirait_pas_ne_part_pas() {
        use std::os::windows::ffi::OsStringExt;
        let casse = PathBuf::from(OsString::from_wide(&[0x44, 0x3A, 0x5C, 0xD800]));
        assert!(arguments(&casse).is_err());
        // Un nom que Windows raccourcirait en un autre.
        let (_racine, local, son) = installe();
        let espace = PathBuf::from(format!("{} ", son.display()));
        let etendu = format!(r"\\?\{}", espace.display());
        fs::write(etendu, "").unwrap();
        let erreur = ajouter(Some(local), &espace).unwrap_err();
        assert_eq!(nom_change(&erreur), Some(espace.as_path()));
    }

    #[test]
    fn l_appli_partie_se_dit() {
        let (_racine, local, son) = installe();
        assert!(exe_dans(Some(local.clone())).is_some());
        fs::remove_file(local.join(EXE)).unwrap();
        for local in [Some(local.clone()), None] {
            let erreur = ajouter(local, &son).unwrap_err();
            assert_eq!(
                programme_introuvable(&erreur),
                Some(Introuvable::Soundboard)
            );
            assert_eq!(
                erreur.to_string(),
                "L'appli de soundboard n'est plus installée."
            );
        }
        fs::remove_file(&son).unwrap();
        let erreur = ajouter(None, &son).unwrap_err();
        assert_eq!(
            chemin_absent(&erreur),
            Some(son.as_path()),
            "le son d'abord"
        );
        // Un dossier à sa place n'est pas elle.
        fs::create_dir(local.join(EXE)).unwrap();
        assert_eq!(exe_dans(Some(local)), None);
    }

    #[test]
    fn un_essai_ne_la_lance_pas() {
        let (_racine, local, son) = installe();
        let lance = AssertUnwindSafe(|| ajouter(Some(local), &son));
        let panique = catch_unwind(lance).expect_err("le garde-fou panique");
        let message = message_de_panique(&*panique);
        assert!(message.starts_with(GARDE_FOU_DES_LANCEMENTS), "{message}");
    }
}
