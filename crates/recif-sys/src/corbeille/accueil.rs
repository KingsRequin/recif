//! Ce que la corbeille d'un disque peut prendre sans rien effacer pour de bon. Pour qui jette beaucoup de fichiers
//! d'un coup : Windows, lui, efface ce qui ne tient pas (après l'avoir demandé), et vide le plus ancien pour faire de
//! la place, sans le dire.

use std::fs;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use recif_core::disque::GenreDisque;
use windows::Win32::Foundation::MAX_PATH;
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetVolumeNameForVolumeMountPointW, GetVolumePathNameW,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW,
};
use windows::core::{HSTRING, PCWSTR};

use crate::disques::genre_de_la_racine;
use crate::erreurs::erreur_io;

/// Les réglages de la corbeille de chaque disque (ses « Propriétés »), par l'identifiant du volume.
const PAR_VOLUME: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume";
const REGLES: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";
const MIO: u64 = 1024 * 1024;
/// Ce qu'on prête, en centièmes de son volume, à une corbeille que Windows n'a pas encore réglée : il en donne plus.
const PART_PRUDENTE: u64 = 5;

/// La corbeille d'un disque peut servir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Accueil {
    /// Le volume où elle est : `C:\`, ou le dossier où il est monté.
    pub volume: PathBuf,
    /// Ce qu'elle garde au plus, en octets : jamais plus que ce qu'en dit Windows.
    pub place: u64,
}

/// Pourquoi rien ne s'y jette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasDAccueil {
    /// Une clé USB, une carte, un partage : Windows y efface pour de bon.
    SansCorbeille,
    /// L'utilisateur, ou une règle du PC, l'a coupée : de même.
    Coupee,
    /// Le disque ne répond pas, ou Windows ne dit pas lequel c'est.
    Illisible,
}

/// Ce que devient ce qui se jette de `dossier`. Touche le disque : jamais sur le fil de l'interface.
pub fn accueil(dossier: &Path) -> Result<Accueil, PasDAccueil> {
    let volume = racine_du_volume(dossier).map_err(|_| PasDAccueil::Illisible)?;
    let nom = || nom_du_volume(&volume).map_err(|_| PasDAccueil::Illisible);
    let total = || taille_du_volume(&volume);
    let lire = |ruche, cle: &str, valeur: &str| {
        let ruche = match ruche {
            Ruche::Utilisateur => HKEY_CURRENT_USER,
            Ruche::Machine => HKEY_LOCAL_MACHINE,
        };
        nombre(ruche, cle, valeur)
    };
    let place = juger(genre_de_la_racine(&volume), nom, total, &lire)?;
    Ok(Accueil {
        volume: volume.to_os_string().into(),
        place,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ruche {
    Utilisateur,
    Machine,
}

/// Ce que garde au plus la corbeille. `nom` : l'identifiant du volume, `{…}` ; `total` : sa taille ; `lire` : un
/// nombre du registre.
fn juger(
    genre: GenreDisque,
    nom: impl FnOnce() -> Result<String, PasDAccueil>,
    total: impl FnOnce() -> Option<u64>,
    lire: &dyn Fn(Ruche, &str, &str) -> Option<u32>,
) -> Result<u64, PasDAccueil> {
    if genre != GenreDisque::Fixe {
        return Err(PasDAccueil::SansCorbeille);
    }
    let vaut_un = |ruche, cle: &str, valeur| lire(ruche, cle, valeur).is_some_and(|n| n != 0);
    let interdite = |ruche| vaut_un(ruche, REGLES, "NoRecycleFiles");
    let cle = format!(r"{PAR_VOLUME}\{}", nom()?);
    if interdite(Ruche::Utilisateur)
        || interdite(Ruche::Machine)
        || vaut_un(Ruche::Utilisateur, &cle, "NukeOnDelete")
    {
        return Err(PasDAccueil::Coupee);
    }
    let mebioctets = lire(Ruche::Utilisateur, &cle, "MaxCapacity");
    let reglee = mebioctets.map(|n| u64::from(n) * MIO);
    let ruches = [Ruche::Utilisateur, Ruche::Machine].into_iter();
    let part = ruches.filter_map(|ruche| lire(ruche, REGLES, "RecycleBinSize"));
    let part = part.min();
    if let (Some(place), None) = (reglee, part) {
        return Ok(place);
    }
    let centieme = total().ok_or(PasDAccueil::Illisible)? / 100;
    let part = part.map_or(u64::MAX, |part| centieme.saturating_mul(part.into()));
    Ok(reglee.unwrap_or(centieme * PART_PRUDENTE).min(part))
}

/// La racine du volume où est vraiment `dossier` : `C:\`, le dossier où il est monté, ou un partage.
fn racine_du_volume(dossier: &Path) -> io::Result<HSTRING> {
    let reel = fs::canonicalize(dossier)?;
    let mut tampon = vec![0; reel.as_os_str().encode_wide().count() + MAX_PATH as usize];
    // SAFETY: le chemin est terminé par 0 et vit pendant l'appel ; le tampon est passé avec sa taille.
    unsafe { GetVolumePathNameW(&HSTRING::from(reel.as_os_str()), &mut tampon) }
        .map_err(erreur_io)?;
    let racine = jusqu_au_zero(&tampon);
    // `\\?\C:\` : les autres fonctions veulent `C:\`.
    let prefixe: Vec<u16> = r"\\?\".encode_utf16().collect();
    let courte = racine.strip_prefix(&prefixe[..]).unwrap_or(racine);
    let lettre = courte.get(1) == Some(&u16::from(b':'));
    Ok(HSTRING::from_wide(if lettre { courte } else { racine }))
}

/// Sa taille entière, en octets.
fn taille_du_volume(racine: &HSTRING) -> Option<u64> {
    let mut total = 0;
    // SAFETY: la racine est terminée par 0 ; `total` vit pendant l'appel, les deux autres compteurs sont omis.
    unsafe { GetDiskFreeSpaceExW(racine, None, None, Some(&mut total)) }.ok()?;
    Some(total)
}

/// L'identifiant de ce volume, `{…}`, comme le registre l'écrit.
fn nom_du_volume(racine: &HSTRING) -> io::Result<String> {
    let mut nom = [0; MAX_PATH as usize];
    // SAFETY: la racine est terminée par 0 ; le tampon est passé avec sa taille.
    unsafe { GetVolumeNameForVolumeMountPointW(racine, &mut nom) }.map_err(erreur_io)?;
    let nom = String::from_utf16_lossy(jusqu_au_zero(&nom));
    let identifiant = nom.find('{').zip(nom.find('}'));
    let identifiant = identifiant.and_then(|(debut, fin)| nom.get(debut..=fin));
    (identifiant.map(str::to_owned)).ok_or_else(|| io::ErrorKind::InvalidData.into())
}

fn jusqu_au_zero(tampon: &[u16]) -> &[u16] {
    tampon.split(|&u| u == 0).next().unwrap_or_default()
}

/// Ce nombre du registre ; `None` s'il n'y est pas.
fn nombre(ruche: HKEY, cle: &str, valeur: &str) -> Option<u32> {
    let (cle, valeur) = (HSTRING::from(cle), HSTRING::from(valeur));
    let mut lu = 0_u32;
    let mut taille = size_of::<u32>() as u32;
    // SAFETY: les textes sont terminés par 0 ; `lu` et sa taille vont ensemble et vivent pendant l'appel.
    let rendu = unsafe {
        RegGetValueW(
            ruche,
            PCWSTR(cle.as_ptr()),
            PCWSTR(valeur.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut lu).cast()),
            Some(&mut taille),
        )
    };
    rendu.is_ok().then_some(lu)
}

#[cfg(test)]
mod tests {
    use super::*;

    const VOLUME: &str = "{a}";

    /// Une corbeille sur un volume de 1 000 Mio, ou d'une taille que Windows ne dit pas.
    fn juge_sur(
        genre: GenreDisque,
        total: Option<u64>,
        regles: &[(Ruche, &str, u32)],
    ) -> Result<u64, PasDAccueil> {
        let nom = || Ok(VOLUME.into());
        juger(genre, nom, || total, &|ruche, cle, valeur| {
            let attendue = match valeur {
                "NoRecycleFiles" | "RecycleBinSize" => REGLES.to_owned(),
                _ => format!(r"{PAR_VOLUME}\{VOLUME}"),
            };
            assert_eq!(cle, attendue);
            let mut regles = regles.iter();
            regles.find_map(|&(r, nom, n)| ((r, nom) == (ruche, valeur)).then_some(n))
        })
    }

    fn juge(genre: GenreDisque, regles: &[(Ruche, &str, u32)]) -> Result<u64, PasDAccueil> {
        juge_sur(genre, Some(1000 * MIO), regles)
    }

    #[test]
    fn la_place_est_la_plus_petite_de_celles_que_dit_windows() {
        let (moi, pc) = (Ruche::Utilisateur, Ruche::Machine);
        for (regles, mio) in [
            // Rien n'est réglé : une borne prudente.
            (&[][..], 50),
            (&[(moi, "MaxCapacity", 70)], 70),
            (&[(moi, "MaxCapacity", 0)], 0),
            // La règle du PC est une part du volume.
            (&[(moi, "RecycleBinSize", 2)], 20),
            (&[(pc, "RecycleBinSize", 2)], 20),
            (&[(moi, "RecycleBinSize", 0)], 0),
            (&[(moi, "RecycleBinSize", 90)], 50),
            (&[(moi, "MaxCapacity", 70), (moi, "RecycleBinSize", 6)], 60),
            (&[(moi, "MaxCapacity", 70), (pc, "RecycleBinSize", 8)], 70),
        ] {
            assert_eq!(juge(GenreDisque::Fixe, regles), Ok(mio * MIO), "{regles:?}");
        }
        let sans_taille = |regles: &[_]| juge_sur(GenreDisque::Fixe, None, regles);
        assert_eq!(sans_taille(&[]), Err(PasDAccueil::Illisible));
        assert_eq!(sans_taille(&[(moi, "MaxCapacity", 70)]), Ok(70 * MIO));
        let part = [(moi, "MaxCapacity", 70), (moi, "RecycleBinSize", 6)];
        assert_eq!(sans_taille(&part), Err(PasDAccueil::Illisible));
    }

    #[test]
    fn seul_un_disque_fixe_dont_la_corbeille_sert_accueille() {
        for genre in [
            GenreDisque::Amovible,
            GenreDisque::Reseau,
            GenreDisque::Optique,
            GenreDisque::Autre,
        ] {
            assert_eq!(juge(genre, &[]), Err(PasDAccueil::SansCorbeille));
        }
        let fixe = |regles: &[_]| juge(GenreDisque::Fixe, regles);
        let (moi, pc) = (Ruche::Utilisateur, Ruche::Machine);
        assert_eq!(
            fixe(&[(moi, "MaxCapacity", 3), (moi, "NukeOnDelete", 0)]),
            Ok(3 * MIO)
        );
        for coupee in [
            (moi, "NukeOnDelete", 1),
            (moi, "NoRecycleFiles", 1),
            (pc, "NoRecycleFiles", 1),
        ] {
            assert_eq!(fixe(&[coupee]), Err(PasDAccueil::Coupee), "{coupee:?}");
        }
    }

    /// Les vrais appels, en lecture : la racine du disque de l'essai, et son identifiant.
    #[test]
    fn le_volume_d_un_dossier_se_nomme() {
        let tmp = tempfile::tempdir().unwrap();
        let racine = racine_du_volume(tmp.path()).unwrap();
        let ecrite = racine.to_string();
        assert!(
            ecrite.ends_with('\\') && !ecrite.starts_with(r"\\?\"),
            "{ecrite}"
        );
        assert_ne!(genre_de_la_racine(&racine), GenreDisque::Autre);
        assert!(taille_du_volume(&racine).unwrap() > MIO);
        let nom = nom_du_volume(&racine).unwrap();
        assert!(nom.starts_with('{') && nom.ends_with('}'), "{nom}");
        assert_eq!(
            accueil(&tmp.path().join("absent")),
            Err(PasDAccueil::Illisible)
        );
    }
}
