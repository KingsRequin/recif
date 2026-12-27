//! Everything lancé sans fenêtre, comme il se lance avec la session. Son installeur dit au registre où il
//! est ; une version portable n'y est pas, et Récif ne la cherche pas.

use std::io;
use std::path::{Path, PathBuf};

use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_ROUTINE_FLAGS, RRF_RT_REG_SZ,
    RRF_SUBKEY_WOW6432KEY, RRF_SUBKEY_WOW6464KEY, RegGetValueW,
};
use windows::core::HSTRING;

use super::Introuvable;
use super::processus::{Environnement, creer, est_un_fichier};

/// « Run Everything in the background without showing any search windows »
/// (voidtools.com, `support/everything/command_line_options`).
const EN_FOND: &str = "-startup";
const EXE: &str = "Everything.exe";
/// Le dossier d'installation y est la valeur [`DOSSIER`].
const CLES: [&str; 2] = [
    r"SOFTWARE\voidtools\Everything",
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Everything",
];
const DOSSIER: &str = "InstallLocation";

/// L'exe d'Everything installé sur ce PC ; `None` s'il n'y est pas. Lit le registre, puis le disque : sur un
/// ouvrier.
pub fn everything_installe() -> Option<PathBuf> {
    // Everything 32 bits s'inscrit dans l'autre moitié du registre d'un Windows 64 bits.
    let vues = [RRF_SUBKEY_WOW6464KEY, RRF_SUBKEY_WOW6432KEY];
    let lieux = CLES.iter().flat_map(|cle| {
        let racines = [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER];
        racines.map(|racine| vues.map(|vue| (racine, *cle, vue)))
    });
    let dossiers = lieux.flatten();
    exe_parmi(dossiers.filter_map(|(racine, cle, vue)| texte(racine, cle, DOSSIER, vue)))
}

/// Le premier de ces dossiers, entiers, qui contient Everything.
fn exe_parmi(dossiers: impl Iterator<Item = String>) -> Option<PathBuf> {
    let mut dossiers = dossiers.map(|dossier| PathBuf::from(dossier.trim_matches('"')));
    dossiers.find_map(|dossier| {
        let exe = dossier.join(EXE);
        (dossier.is_absolute() && est_un_fichier(&exe)).then_some(exe)
    })
}

/// La valeur `nom`, un texte, de cette clé du registre.
fn texte(racine: HKEY, cle: &str, nom: &str, vue: REG_ROUTINE_FLAGS) -> Option<String> {
    let mut tampon = [0u16; 1024];
    let mut octets = size_of_val(&tampon) as u32;
    // SAFETY: chaînes terminées par 0 ; le tampon et sa taille en octets vont ensemble et vivent pendant
    // l'appel. Lecture seule.
    let lue = unsafe {
        RegGetValueW(
            racine,
            &HSTRING::from(cle),
            &HSTRING::from(nom),
            RRF_RT_REG_SZ | vue,
            None,
            Some(tampon.as_mut_ptr().cast()),
            Some(&mut octets),
        )
    };
    lue.ok().ok()?;
    let fin = tampon.iter().position(|&c| c == 0)?;
    String::from_utf16(&tampon[..fin]).ok()
}

/// Lance Everything, sans fenêtre.
pub fn lancer_everything() -> io::Result<()> {
    let introuvable = || io::Error::new(io::ErrorKind::NotFound, Introuvable::Everything);
    lancer(&everything_installe().ok_or_else(introuvable)?)
}

fn lancer(exe: &Path) -> io::Result<()> {
    let dossier = exe.parent().unwrap_or(exe);
    creer(exe, &[EN_FOND.into()], dossier, &Environnement::actuel())
}

#[cfg(test)]
mod tests {
    use super::super::GARDE_FOU_DES_LANCEMENTS;
    use super::*;
    use crate::incidents::message_de_panique;

    #[test]
    fn l_exe_est_dans_le_premier_dossier_qui_le_contient() {
        let racine = tempfile::tempdir().unwrap();
        let (vide, plein) = (racine.path().join("vide"), racine.path().join("plein"));
        std::fs::create_dir_all(vide.join(EXE)).unwrap(); // un dossier : ne compte pas
        std::fs::create_dir(&plein).unwrap();
        std::fs::write(plein.join(EXE), "").unwrap();
        let texte = |chemin: &Path| chemin.to_str().unwrap().to_owned();
        let absent = texte(&racine.path().join("absent"));
        let cite = format!("\"{}\"", texte(&plein));
        let dossiers = [String::new(), absent, texte(&vide), cite];
        assert_eq!(exe_parmi(dossiers.into_iter()), Some(plein.join(EXE)));
        assert_eq!(exe_parmi([texte(&vide)].into_iter()), None);
        // Un chemin relatif dépendrait du dossier courant.
        assert_eq!(exe_parmi([String::new()].into_iter()), None);
    }

    #[test]
    fn une_valeur_du_registre_se_lit() {
        let cle = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
        for vue in [RRF_SUBKEY_WOW6464KEY, RRF_SUBKEY_WOW6432KEY] {
            let systeme = texte(HKEY_LOCAL_MACHINE, cle, "SystemRoot", vue).unwrap();
            assert!(Path::new(&systeme).is_dir(), "{systeme}");
            assert_eq!(texte(HKEY_LOCAL_MACHINE, cle, "Récif", vue), None);
        }
    }

    #[test]
    fn un_essai_ne_le_lance_pas() {
        let racine = tempfile::tempdir().unwrap();
        let exe = racine.path().join(EXE);
        let panique = std::panic::catch_unwind(|| lancer(&exe)).expect_err("le garde-fou panique");
        let message = message_de_panique(&*panique);
        assert!(message.starts_with(GARDE_FOU_DES_LANCEMENTS), "{message}");
    }
}
