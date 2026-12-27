//! Les volumes du PC qui peuvent porter une corbeille, et la seule écriture d'un disque que Récif donne à
//! Windows pour compter ou vider.

use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{HANDLE, MAX_PATH};
use windows::Win32::Storage::FileSystem::{
    FindFirstVolumeW, FindNextVolumeW, FindVolumeClose, GetVolumePathNamesForVolumeNameW,
    QueryDosDeviceW,
};
use windows::core::PCWSTR;

use recif_core::chemin::{lettre_du_chemin, memes_composants};
use recif_core::disque::GenreDisque;

use crate::disques::{genre_du_lecteur, lettres_logiques};

/// La racine d'un disque, `C:\` et rien d'autre. `SHEmptyRecycleBinW` vide tous les disques sur un chemin
/// vide, et accepte un sous-dossier pour désigner son disque : la corbeille d'un volume monté dans un
/// dossier de `C:` pourrait donc en désigner une autre. Seule une lettre ne se trompe pas.
pub(super) struct RacineDeDisque([u16; 4]);

impl RacineDeDisque {
    pub(super) fn de(volume: &Path) -> io::Result<Self> {
        let unites: Vec<u16> = volume.as_os_str().encode_wide().collect();
        match unites[..] {
            [lettre, deux_points, barre]
                if u8::try_from(lettre).is_ok_and(|l| l.is_ascii_alphabetic())
                    && deux_points == u16::from(b':')
                    && barre == u16::from(b'\\') =>
            {
                Ok(Self([lettre, deux_points, barre, 0]))
            }
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "la corbeille ne se compte et ne se vide que par la lettre de son disque",
            )),
        }
    }

    /// Terminée par 0, valide tant que `self` vit.
    pub(super) fn pour_windows(&self) -> PCWSTR {
        PCWSTR(self.0.as_ptr())
    }
}

/// Les racines des volumes présents : les lettres, sauf celles d'un partage, d'un lecteur optique ou d'un
/// autre disque ([`est_un_alias`]), puis les volumes sans lettre montés dans un dossier. Aucun disque n'est lu.
pub(super) fn presents() -> Vec<PathBuf> {
    let par_volume = places_des_volumes();
    let places = par_volume.concat();
    let locale = |genre| !matches!(genre, GenreDisque::Reseau | GenreDisque::Optique);
    let alias = |cible: String| est_un_alias(&cible, &places);
    let lettres = lettres_logiques().into_iter();
    let mut volumes: Vec<PathBuf> = lettres
        .filter(|&lettre| genre_du_lecteur(lettre).is_some_and(locale))
        .filter(|&lettre| !cible_de_la_lettre(lettre).is_some_and(alias))
        .map(|lettre| PathBuf::from(format!("{lettre}:\\")))
        .collect();
    // Ceux qui n'ont pas de lettre, par le premier dossier où ils sont montés.
    let sans_lettre = |places: &Vec<PathBuf>| !places.iter().any(|p| RacineDeDisque::de(p).is_ok());
    let montes = par_volume.into_iter().filter(sans_lettre);
    volumes.extend(montes.filter_map(|places| places.into_iter().next()));
    volumes
}

/// Vrai si ce qui se supprime à `chemin` s'efface pour de bon : une clé USB, une carte ou un partage n'ont pas
/// de corbeille. `genre` : celui d'un lecteur, lu sans toucher au disque.
pub(crate) fn sans_corbeille(chemin: &Path, genre: impl Fn(char) -> Option<GenreDisque>) -> bool {
    lettre_du_chemin(chemin).and_then(genre) != Some(GenreDisque::Fixe)
}

/// Vrai si une lettre qui désigne `cible` est un `subst` sur la racine d'un autre disque (`\??\C:\`), ou sur une
/// des `places` où un volume est monté : elle montrerait la même corbeille que lui. Un volume a pour cible son
/// périphérique (`\Device\…`).
pub(super) fn est_un_alias(cible: &str, places: &[PathBuf]) -> bool {
    let Some(ou) = cible.strip_prefix(r"\??\") else {
        return false;
    };
    if places.iter().any(|p| memes_composants(p, Path::new(ou))) {
        return true;
    }
    matches!(ou.trim_end_matches('\\').as_bytes(), [lettre, b':'] if lettre.is_ascii_alphabetic())
}

/// Ce que désigne la lettre d'un lecteur, d'après la table de Windows : aucun disque n'est lu.
pub(super) fn cible_de_la_lettre(lettre: char) -> Option<String> {
    let nom = crate::liste::vers_wide(format!("{lettre}:").as_ref());
    let mut tampon = [0u16; 1024];
    // SAFETY: le nom est terminé par 0 ; le tampon est passé avec sa taille.
    let lus = unsafe { QueryDosDeviceW(PCWSTR(nom.as_ptr()), Some(&mut tampon)) } as usize;
    let cible = tampon.get(..lus)?.split(|&u| u == 0).next()?;
    (!cible.is_empty()).then(|| String::from_utf16_lossy(cible))
}

/// La recherche des volumes, fermée à sa destruction.
struct Recherche(HANDLE);

impl Drop for Recherche {
    fn drop(&mut self) {
        // SAFETY: poignée de `FindFirstVolumeW`, fermée une seule fois.
        let _ = unsafe { FindVolumeClose(self.0) };
    }
}

/// Où se voit chaque volume du PC ; ceux qui ne sont montés nulle part n'y sont pas.
fn places_des_volumes() -> Vec<Vec<PathBuf>> {
    // Un nom de volume (`\\?\Volume{…}\`) fait 49 unités et son zéro.
    let mut nom = [0u16; MAX_PATH as usize];
    // SAFETY: le tampon est passé avec sa taille.
    let Ok(recherche) = (unsafe { FindFirstVolumeW(&mut nom) }) else {
        return Vec::new();
    };
    let recherche = Recherche(recherche);
    let mut trouves = Vec::new();
    loop {
        let places = places_du_volume(&nom);
        if !places.is_empty() {
            trouves.push(places);
        }
        // SAFETY: poignée tenue par `recherche` ; le tampon est passé avec sa taille.
        if unsafe { FindNextVolumeW(recherche.0, &mut nom) }.is_err() {
            return trouves;
        }
    }
}

/// Où se voit le volume `nom` (terminé par 0) : `D:\`, `C:\Montages\Sauvegarde\`… ; rien s'il n'est monté
/// nulle part.
fn places_du_volume(nom: &[u16]) -> Vec<PathBuf> {
    let nom = PCWSTR(nom.as_ptr());
    let mut tampon = vec![0u16; 512];
    let mut longueur = 0;
    // SAFETY: `nom` est terminé par 0 ; le tampon est passé avec sa taille.
    let mut lire = |tampon: &mut Vec<u16>| unsafe {
        GetVolumePathNamesForVolumeNameW(nom, Some(tampon), &mut longueur).map(|()| longueur)
    };
    if lire(&mut tampon).is_err() {
        // Trop court : le plus long chemin de Windows y tient.
        tampon.resize(33_000, 0);
        if lire(&mut tampon).is_err() {
            return Vec::new();
        }
    }
    (tampon.split(|&u| u == 0))
        .take_while(|place| !place.is_empty())
        .map(|place| OsString::from_wide(place).into())
        .collect()
}
