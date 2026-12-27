//! La liste d'un dossier, par lots, avec `FindFirstFileExW`, seul ou à plat (`a_plat`). Sur un partage, chaque appel de
//! Windows est borné ([`patience`](crate::patience)).

mod a_plat;
mod complete;

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io;
use std::ops::ControlFlow;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::MetadataExt;
use std::path::{Component, Path, PathBuf, Prefix};

use recif_core::chemin::chemin_exact;
use recif_core::entree::{Entree, attr};
use recif_core::noms::nom_que_windows_change;
use recif_core::requete::Endroit;
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_DIRECTORY, ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_FILES,
    ERROR_PATH_NOT_FOUND, ERROR_TIMEOUT, HANDLE,
};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FIND_FIRST_EX_FLAGS, FIND_FIRST_EX_LARGE_FETCH, FindClose,
    FindExInfoBasic, FindExSearchNameMatch, FindFirstFileExW, FindNextFileW, GetFileAttributesW,
    GetFullPathNameW, INVALID_FILE_ATTRIBUTES, WIN32_FIND_DATAW,
};
use windows::core::PCWSTR;

use crate::erreurs::{dit_introuvable, erreur_io, est_un_code_muet};
use crate::operations::trace::disparu;
use crate::patience::{Muet, PATIENCE, borner, partage_de, suivre};
use crate::temps::date_locale;

pub use a_plat::{BilanAPlat, BilanDeFouille, Entrer, fouiller, lire_entree_a_plat, lister_a_plat};
pub(crate) use a_plat::{LienTrouve, est_un_lien, nom_change_dans};
pub use complete::lister_tout;

/// Longueur, en unités UTF-16 comme Windows la compte, au-delà de laquelle un chemin prend le
/// préfixe `\\?\` (la limite est 260, motif et marge comprises).
const LONGUEUR_PREFIXE: usize = 240;

/// Les éléments d'un dossier d'un partage qui passent ensemble du fil qui le lit à celui qui les demande.
const LOT_D_UN_PARTAGE: usize = 64;

/// Pourquoi un dossier n'a pas pu être listé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErreurListe {
    AccesRefuse,
    Introuvable,
    PasUnDossier,
    /// Un partage muet, ou dont la machine est injoignable. Ce qui se montrait de lui reste.
    NeRepondPas,
    /// Autre code d'erreur Windows.
    Autre(u32),
    /// La lecture a paniqué : un bogue de Récif, pas une réponse de Windows (R313).
    Interne,
}

impl fmt::Display for ErreurListe {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AccesRefuse => write!(f, "Accès refusé à ce dossier"),
            Self::Introuvable => write!(f, "Ce dossier n'existe plus"),
            Self::PasUnDossier => write!(f, "Ce n'est pas un dossier"),
            Self::NeRepondPas => Muet.fmt(f),
            Self::Autre(code) => write!(f, "Impossible de lire ce dossier (erreur {code})"),
            Self::Interne => write!(f, "Erreur interne de Récif : ce dossier n'a pas pu être lu"),
        }
    }
}

impl std::error::Error for ErreurListe {}

impl From<Muet> for ErreurListe {
    fn from(_: Muet) -> Self {
        Self::NeRepondPas
    }
}

impl ErreurListe {
    /// Un échec de Windows que rien d'autre n'explique.
    fn du_code(code: u32) -> Self {
        match est_un_code_muet(code) {
            true => Self::NeRepondPas,
            false => Self::Autre(code),
        }
    }
}

/// Garde de la poignée de recherche : `FindClose` même sur erreur ou panique.
struct Recherche(HANDLE);

impl Drop for Recherche {
    fn drop(&mut self) {
        // SAFETY: la poignée vient de `FindFirstFileExW` et n'est fermée qu'ici.
        unsafe {
            let _ = FindClose(self.0);
        }
    }
}

/// Chemin à passer à Windows : tel quel, ou par [`chemin_exact`] au-delà de 240 unités UTF-16, et
/// s'il porte un nom que Windows changerait : il lirait « a » pour « a. », un autre élément. Tout
/// chemin qui se lit ou s'ouvre passe par ici, `std::fs` compris, qui change les noms aussi, ou par
/// [`chemin_exact`].
pub fn chemin_etendu(chemin: &Path) -> OsString {
    let court = chemin.as_os_str().encode_wide().count() <= LONGUEUR_PREFIXE;
    if court && nom_que_windows_change(chemin).is_none() {
        return chemin.as_os_str().to_os_string();
    }
    chemin_exact(chemin).into_os_string()
}

/// Retire le préfixe `\\?\` d'un chemin de disque rendu par Windows (`\\?\C:\…` devient
/// `C:\…`, `\\?\UNC\…` redevient `\\…`) : le shell ne le comprend pas, et le chemin s'affiche
/// et se compare sans lui. Les autres chemins en `\\?\` (un volume sans lettre,
/// `\\?\Volume{…}\`, ou un autre espace de noms) le gardent : sans lui, ils deviendraient des
/// chemins relatifs. Le travail se fait sur les unités UTF-16.
pub(crate) fn sans_prefixe_etendu(chemin: &[u16]) -> Vec<u16> {
    let unites = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
    if let Some(reste) = chemin.strip_prefix(unites(r"\\?\UNC\").as_slice()) {
        return [unites(r"\\").as_slice(), reste].concat();
    }
    let lettre = |u: u16| u8::try_from(u).is_ok_and(|c| c.is_ascii_alphabetic());
    match chemin.strip_prefix(unites(r"\\?\").as_slice()) {
        Some(reste @ [l, deux_points, barre, ..])
            if lettre(*l) && *deux_points == u16::from(b':') && *barre == u16::from(b'\\') =>
        {
            reste.to_vec()
        }
        _ => chemin.to_vec(),
    }
}

/// Le nom d'un résultat de recherche, sans le 0 qui le termine.
fn nom_trouve(d: &WIN32_FIND_DATAW) -> &[u16] {
    let fin = d
        .cFileName
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(d.cFileName.len());
    &d.cFileName[..fin]
}

/// Le code Win32 d'un échec rendu par le crate `windows`, qui l'a lu (`GetLastError`) au
/// moment de l'échec : le relire après coup risquerait celui d'un autre appel.
fn code_win32(erreur: &windows::core::Error) -> u32 {
    let hresult = erreur.code().0 as u32;
    // FACILITY_WIN32 : HRESULT_FROM_WIN32 porte le code dans ses 16 bits bas.
    if hresult & 0xFFFF_0000 == 0x8007_0000 {
        hresult & 0xFFFF
    } else {
        hresult
    }
}

/// Chaîne UTF-16 terminée par 0, pour les appels Win32.
pub(crate) fn vers_wide(texte: &OsStr) -> Vec<u16> {
    texte.encode_wide().chain(std::iter::once(0)).collect()
}

/// Attributs du chemin lui-même, `None` s'il n'existe pas.
pub(crate) fn attributs_du_chemin(chemin: &OsStr) -> Option<u32> {
    let wide = vers_wide(chemin);
    // SAFETY: `wide` est une chaîne UTF-16 terminée par 0, valide pendant l'appel.
    let attributs = unsafe { GetFileAttributesW(PCWSTR(wide.as_ptr())) };
    (attributs != INVALID_FILE_ATTRIBUTES).then_some(attributs)
}

/// Traduit l'échec de `FindFirstFileExW` en erreur de Récif ; `Ok(())` pour un dossier
/// existant que Windows dit « vide » (racine de disque vide).
fn erreur_ouverture(code: u32, chemin: &OsStr) -> Result<(), ErreurListe> {
    if code == ERROR_ACCESS_DENIED.0 {
        return Err(ErreurListe::AccesRefuse);
    }
    let absent = code == ERROR_FILE_NOT_FOUND.0 || code == ERROR_PATH_NOT_FOUND.0;
    if !absent && code != ERROR_DIRECTORY.0 {
        return Err(ErreurListe::du_code(code));
    }
    match attributs_du_chemin(chemin) {
        // Seule la racine d'un disque vide rend FILE_NOT_FOUND sur un dossier qui existe.
        Some(a) if a & FILE_ATTRIBUTE_DIRECTORY.0 != 0 => match code {
            c if c == ERROR_FILE_NOT_FOUND.0 => Ok(()),
            c if c == ERROR_PATH_NOT_FOUND.0 => Err(ErreurListe::Introuvable),
            _ => Err(ErreurListe::Autre(code)),
        },
        Some(_) => Err(ErreurListe::PasUnDossier),
        None if absent => Err(ErreurListe::Introuvable),
        None => Err(ErreurListe::Autre(code)),
    }
}

/// Parcourt le dossier et appelle `visiteur` pour chaque entrée à garder, jusqu'à ce qu'il
/// demande l'arrêt. Rend le nombre d'éléments protégés de Windows rencontrés, qui ne se gardent jamais.
fn parcourir(
    dossier: &Path,
    voir_caches: bool,
    visiteur: &mut dyn FnMut(&WIN32_FIND_DATAW) -> ControlFlow<()>,
) -> Result<usize, ErreurListe> {
    let mut proteges = 0;
    parcourir_tout(dossier, &mut |trouve| {
        proteges += usize::from(attr::est_protege(trouve.dwFileAttributes));
        match attr::est_montre(trouve.dwFileAttributes, voir_caches) {
            true => visiteur(trouve),
            false => ControlFlow::Continue(()),
        }
    })?;
    Ok(proteges)
}

/// Parcourt le dossier et appelle `visiteur` pour chaque entrée, éléments protégés compris, jusqu'à ce qu'il
/// demande l'arrêt. Muet, un partage rend `NeRepondPas` ; ce qui en était lu a été remis.
fn parcourir_tout(
    dossier: &Path,
    visiteur: &mut dyn FnMut(&WIN32_FIND_DATAW) -> ControlFlow<()>,
) -> Result<(), ErreurListe> {
    let Some(partage) = partage_de(dossier) else {
        return parcourir_ici(dossier, visiteur);
    };
    let dossier = dossier.to_path_buf();
    suivre(
        &partage,
        PATIENCE,
        move |souffle| {
            let mut lot = Vec::with_capacity(LOT_D_UN_PARTAGE);
            let lu = parcourir_ici(&dossier, &mut |trouve| {
                lot.push(*trouve);
                if lot.len() < LOT_D_UN_PARTAGE {
                    return ControlFlow::Continue(());
                }
                souffle.remettre(std::mem::take(&mut lot))
            });
            if !lot.is_empty() {
                let _ = souffle.remettre(lot);
            }
            lu
        },
        &mut |lot: Vec<WIN32_FIND_DATAW>| lot.iter().try_for_each(&mut *visiteur),
    )?
}

/// [`parcourir_tout`], sur le fil de l'appelant.
fn parcourir_ici(
    dossier: &Path,
    visiteur: &mut dyn FnMut(&WIN32_FIND_DATAW) -> ControlFlow<()>,
) -> Result<(), ErreurListe> {
    let chemin = chemin_etendu(dossier);
    let mut motif = chemin.clone();
    if chemin.encode_wide().last() != Some(u16::from(b'\\')) {
        motif.push(r"\");
    }
    motif.push("*");
    let motif = vers_wide(&motif);

    let mut donnees = WIN32_FIND_DATAW::default();
    // SAFETY: `motif` est terminé par 0 ; `donnees` est un WIN32_FIND_DATAW, taille attendue
    // par FindExInfoBasic ; les deux vivent pendant l'appel.
    let ouverture = unsafe {
        FindFirstFileExW(
            PCWSTR(motif.as_ptr()),
            FindExInfoBasic,
            (&mut donnees as *mut WIN32_FIND_DATAW).cast(),
            FindExSearchNameMatch,
            None,
            FIND_FIRST_EX_LARGE_FETCH,
        )
    };
    let recherche = match ouverture {
        Err(e) => return erreur_ouverture(code_win32(&e), &chemin),
        Ok(poignee) => Recherche(poignee),
    };

    loop {
        let nom = nom_trouve(&donnees);
        let est_point = nom == [b'.' as u16] || nom == [b'.' as u16, b'.' as u16];
        if !est_point && visiteur(&donnees).is_break() {
            return Ok(());
        }
        // SAFETY: poignée ouverte et gardée par `recherche` ; `donnees` valide pour l'appel.
        if let Err(e) = unsafe { FindNextFileW(recherche.0, &mut donnees) } {
            let code = code_win32(&e);
            return if code == ERROR_NO_MORE_FILES.0 {
                Ok(())
            } else {
                Err(ErreurListe::du_code(code))
            };
        }
    }
}

fn vers_entree(d: &WIN32_FIND_DATAW) -> Entree {
    // Les unités UTF-16 du nom sont gardées telles quelles, même isolées.
    let nom = OsString::from_wide(nom_trouve(d));
    let est_dossier = d.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
    let taille = if est_dossier {
        0
    } else {
        (u64::from(d.nFileSizeHigh) << 32) | u64::from(d.nFileSizeLow)
    };
    let filetime = (u64::from(d.ftLastWriteTime.dwHighDateTime) << 32)
        | u64::from(d.ftLastWriteTime.dwLowDateTime);
    let (modifie_ms, modifie) = date_locale(filetime);
    Entree {
        nom,
        est_dossier,
        taille,
        modifie_ms,
        modifie,
        attributs: d.dwFileAttributes,
        endroit: Endroit::Dossier,
        jete: None,
        recent: None,
        ailleurs: None,
    }
}

/// Liste `dossier` et remet les entrées au `rappel` par lots de `lot` (0 vaut 1) ; le dernier
/// lot peut être partiel et un dossier vide ne déclenche aucun appel. `.` et `..` ne sont
/// jamais rendus, ni les éléments protégés de Windows (R828) ; les fichiers cachés seulement avec
/// `voir_caches`. Sur une erreur en cours de route, les entrées déjà lues sont livrées avant
/// de rendre l'erreur. Un `rappel` qui rend `Break` arrête la lecture : plus rien ne lui est
/// remis, pas même le reste partiel, et la liste rend `Ok`.
pub fn lister(
    dossier: &Path,
    voir_caches: bool,
    lot: usize,
    rappel: &mut dyn FnMut(Vec<Entree>) -> ControlFlow<()>,
) -> Result<(), ErreurListe> {
    let lot = lot.max(1);
    let mut en_cours = Vec::with_capacity(lot);
    let mut arrete = false;
    let resultat = parcourir(dossier, voir_caches, &mut |d| {
        en_cours.push(vers_entree(d));
        if en_cours.len() < lot {
            return ControlFlow::Continue(());
        }
        let suite = rappel(std::mem::replace(&mut en_cours, Vec::with_capacity(lot)));
        arrete = suite.is_break();
        suite
    });
    if !arrete && !en_cours.is_empty() {
        let _ = rappel(en_cours);
    }
    resultat.map(drop)
}

/// Chaque nom que tient le dossier, et ses attributs : même ceux qu'aucune liste ne montre.
pub fn noms_tenus(dossier: &Path) -> Result<Vec<(OsString, u32)>, ErreurListe> {
    let mut noms = Vec::new();
    parcourir_tout(dossier, &mut |d| {
        noms.push((OsString::from_wide(nom_trouve(d)), d.dwFileAttributes));
        ControlFlow::Continue(())
    })?;
    Ok(noms)
}

/// Ce que [`lister`] tait de ce dossier : les éléments protégés de Windows, et les cachés sans `voir_caches`.
pub fn lister_les_tus(dossier: &Path, voir_caches: bool) -> Result<Vec<Entree>, ErreurListe> {
    let mut tus = Vec::new();
    parcourir_tout(dossier, &mut |d| {
        if !attr::est_montre(d.dwFileAttributes, voir_caches) {
            tus.push(vers_entree(d));
        }
        ControlFlow::Continue(())
    })?;
    Ok(tus)
}

/// Le chemin tel qu'il est écrit sur le disque : la casse de chaque nom, le nom long à la place
/// d'un nom court 8.3, la lettre du disque en majuscule. Le préfixe d'un partage réseau
/// (`\\serveur\partage`) reste tel quel. Erreur si un nom n'existe pas, contient un joker
/// (`*`, `?` : il désignerait un autre nom), ou si le chemin contient `.` ou `..`.
pub fn vraie_casse(chemin: &Path) -> io::Result<PathBuf> {
    let mut vrai = PathBuf::new();
    for composant in chemin.components() {
        match composant {
            Component::Prefix(prefixe) => match prefixe.kind() {
                Prefix::Disk(lettre) => {
                    vrai.push(format!("{}:", char::from(lettre).to_ascii_uppercase()));
                }
                _ => vrai.push(prefixe.as_os_str()),
            },
            Component::RootDir => vrai.push(r"\"),
            Component::Normal(nom) => {
                let lu = nom_sur_le_disque(&vrai.join(nom))?;
                vrai.push(lu);
            }
            Component::CurDir | Component::ParentDir => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "chemin non normalisé",
                ));
            }
        }
    }
    Ok(vrai)
}

/// Un chemin absolu (`C:\…`, `\\serveur\partage\…`) avec `.` et `..` résolus comme Windows les
/// résout (`GetFullPathNameW`, simple travail sur le texte, sans lire le disque ni attendre) :
/// `..` ne remonte pas plus haut que la racine du disque ou du partage, et les points et espaces
/// au bout d'un nom, que Windows ignore, tombent. Les autres chemins restent tels quels : un
/// chemin relatif (au dossier courant du processus, qui n'a pas de sens ici), ou écrit avec
/// `\\?\` (Windows le prend à la lettre).
pub fn resoudre_points(chemin: &Path) -> PathBuf {
    let absolu = match chemin.components().next() {
        Some(Component::Prefix(prefixe)) => {
            matches!(prefixe.kind(), Prefix::Disk(_) | Prefix::UNC(..)) && chemin.has_root()
        }
        _ => false,
    };
    if !absolu {
        return chemin.to_path_buf();
    }
    let large = vers_wide(chemin.as_os_str());
    let mut tampon = vec![0u16; large.len().max(260)];
    loop {
        // SAFETY: `large` est terminé par 0 et vit pendant l'appel ; le tampon est passé avec
        // sa longueur.
        let rendu =
            unsafe { GetFullPathNameW(PCWSTR(large.as_ptr()), Some(&mut tampon), None) } as usize;
        match rendu {
            0 => return chemin.to_path_buf(),
            // Écrit en entier : la longueur sans le 0 final.
            n if n < tampon.len() => return PathBuf::from(OsString::from_wide(&tampon[..n])),
            // Trop court : la longueur demandée, 0 final compris.
            n => tampon.resize(n, 0),
        }
    }
}

/// Le nom du dernier élément de `chemin`, tel que le disque l'écrit.
pub(crate) fn nom_sur_le_disque(chemin: &Path) -> io::Result<OsString> {
    let nom = chemin.file_name().unwrap_or_default();
    if nom
        .encode_wide()
        .any(|u| u == u16::from(b'*') || u == u16::from(b'?'))
    {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "joker"));
    }
    let trouve = lire_trouve(chemin).map_err(erreur_io)?;
    Ok(OsString::from_wide(nom_trouve(&trouve)))
}

/// L'entrée d'un seul élément, telle que [`lister`] la rendrait : `None` s'il n'existe pas, ou
/// que la liste le cacherait (caché sans `voir_caches`, protégé de Windows). Sert à
/// relire les noms qu'une surveillance signale. Une erreur ne dit rien de l'élément : un partage muet, un dossier refusé.
pub fn lire_entree(chemin: &Path, voir_caches: bool) -> io::Result<Option<Entree>> {
    let montre = |trouve: &WIN32_FIND_DATAW| attr::est_montre(trouve.dwFileAttributes, voir_caches);
    let trouve = trouver(chemin)?.filter(montre);
    Ok(trouve.as_ref().map(vers_entree))
}

/// Ce que Windows trouve à ce chemin ; `None` s'il n'y a rien.
fn trouver(chemin: &Path) -> io::Result<Option<WIN32_FIND_DATAW>> {
    match lire_trouve(chemin).map_err(erreur_io) {
        Ok(trouve) => Ok(Some(trouve)),
        Err(e) if dit_introuvable(&e) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Ce qu'un élément est devenu, relu à son chemin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Relu {
    /// Le voici, nommé comme le disque l'écrit, montré par une liste ou non.
    La(Entree),
    Absent,
    /// Rien ne dit qu'il n'existe plus : un réseau qui ne répond pas, un disque entier ou débranché.
    Illisible,
    /// Windows refuse de dire s'il existe.
    Refuse,
}

impl Relu {
    /// Ce que dit l'échec d'une lecture ; `disparu` regarde si une absence est vraie.
    fn de_l_echec(e: &io::Error, disparu: impl FnOnce() -> bool) -> Self {
        if e.kind() == io::ErrorKind::PermissionDenied {
            Self::Refuse
        } else if dit_introuvable(e) && disparu() {
            Self::Absent
        } else {
            Self::Illisible
        }
    }
}

/// Relit l'élément `chemin`.
pub fn relire(chemin: &Path) -> Relu {
    if chemin.file_name().is_none() {
        return relire_une_racine(chemin);
    }
    match lire_trouve(chemin) {
        Ok(trouve) => Relu::La(vers_entree(&trouve)),
        Err(e) => Relu::de_l_echec(&erreur_io(e), || disparu(chemin)),
    }
}

/// Un disque ou un partage entier : aucun dossier ne le liste. Son entrée porte tout son chemin, sans les
/// attributs « caché » et « système » que Windows donne à une racine.
fn relire_une_racine(chemin: &Path) -> Relu {
    let lu = match partage_de(chemin) {
        None => std::fs::metadata(chemin),
        Some(partage) => {
            let chemin = chemin.to_path_buf();
            borner(&partage, PATIENCE, move || std::fs::metadata(chemin))
                .unwrap_or_else(|muet| Err(muet.into()))
        }
    };
    let lu = match lu {
        Ok(lu) => lu,
        // Une racine absente est un disque débranché, pas un élément disparu.
        Err(e) => return Relu::de_l_echec(&e, || false),
    };
    let (modifie_ms, modifie) = date_locale(lu.last_write_time());
    Relu::La(Entree {
        nom: chemin.as_os_str().to_os_string(),
        est_dossier: true,
        modifie_ms,
        modifie,
        attributs: attr::DOSSIER,
        ..Entree::default()
    })
}

/// Ce que Windows trouve à ce chemin ; `ERROR_TIMEOUT` d'un partage muet.
pub(crate) fn lire_trouve(chemin: &Path) -> windows::core::Result<WIN32_FIND_DATAW> {
    let Some(partage) = partage_de(chemin) else {
        return lire_trouve_ici(chemin);
    };
    let chemin = chemin.to_path_buf();
    borner(&partage, PATIENCE, move || lire_trouve_ici(&chemin))
        .unwrap_or_else(|Muet| Err(ERROR_TIMEOUT.into()))
}

fn lire_trouve_ici(chemin: &Path) -> windows::core::Result<WIN32_FIND_DATAW> {
    let large = vers_wide(&chemin_etendu(chemin));
    let mut donnees = WIN32_FIND_DATAW::default();
    // SAFETY: `large` est terminé par 0 ; `donnees` est un WIN32_FIND_DATAW, taille attendue
    // par FindExInfoBasic ; les deux vivent pendant l'appel.
    let poignee = unsafe {
        FindFirstFileExW(
            PCWSTR(large.as_ptr()),
            FindExInfoBasic,
            (&mut donnees as *mut WIN32_FIND_DATAW).cast(),
            FindExSearchNameMatch,
            None,
            FIND_FIRST_EX_FLAGS(0),
        )
    }?;
    drop(Recherche(poignee));
    Ok(donnees)
}

/// Nombre d'éléments d'un dossier (mêmes règles de filtre que [`lister`]).
pub fn compter_elements(dossier: &Path, voir_caches: bool) -> Result<u64, ErreurListe> {
    let mut total = 0;
    parcourir(dossier, voir_caches, &mut |_| {
        total += 1;
        ControlFlow::Continue(())
    })?;
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Une clé retirée ne dit rien de ses fichiers : Windows répond « introuvable » pour toute la lettre.
    #[test]
    fn relire_ne_dit_pas_absent_sur_un_disque_debranche() {
        let presentes = crate::disques::lettres_logiques();
        let libre = ('A'..='Z').rev().find(|l| !presentes.contains(l));
        let libre = libre.expect("une lettre libre");
        for reste in ["", "x.txt", r"dossier\x.txt"] {
            let chemin = PathBuf::from(format!(r"{libre}:\{reste}"));
            assert_eq!(relire(&chemin), Relu::Illisible, "{}", chemin.display());
        }
    }

    /// Un lecteur de cartes vide, une clé éjectée : rien ne dit que ses fichiers n'existent plus.
    #[test]
    fn un_lecteur_vide_ne_dit_pas_absent() {
        use windows::Win32::Foundation::{ERROR_NO_MEDIA_IN_DRIVE, ERROR_NOT_READY};
        for code in [ERROR_NOT_READY, ERROR_NO_MEDIA_IN_DRIVE] {
            let erreur = io::Error::from_raw_os_error(code.0 as i32);
            assert_eq!(Relu::de_l_echec(&erreur, || true), Relu::Illisible);
        }
    }

    #[test]
    fn un_nom_que_windows_change_prend_le_prefixe() {
        for (chemin, attendu) in [
            (r"C:\x\a.", r"\\?\C:\x\a."),
            (r"C:\d.\x", r"\\?\C:\d.\x"),
            (r"C:/d /.\e\..\x", r"\\?\C:\d \x"),
            (r"C:\d.\..", r"\\?\C:\"),
            (r"\\serveur\partage\a.", r"\\?\UNC\serveur\partage\a."),
            // Déjà à la lettre, ou d'aucun disque connu.
            (r"\\?\C:\x\a.", r"\\?\C:\x\a."),
            ("a.", "a."),
            ("C:a.", "C:a."),
            (r"C:\x\nul.txt", r"C:\x\nul.txt"),
        ] {
            assert_eq!(chemin_etendu(Path::new(chemin)), attendu, "{chemin}");
        }
    }

    /// Le texte exact : deux `Path` se comparent par composants, sans les `.` du milieu.
    fn resolu(texte: &str) -> OsString {
        resoudre_points(Path::new(texte)).into_os_string()
    }

    #[test]
    fn points_resolus_dans_un_chemin_absolu() {
        assert_eq!(resolu(r"C:\a\.\b\..\c"), r"C:\a\c");
        assert_eq!(resolu(r"C:\a\b\.."), r"C:\a");
        assert_eq!(resolu(r"C:\a\."), r"C:\a");
        assert_eq!(resolu(r"C:\a\..\.."), r"C:\");
        assert_eq!(resolu(r"\\srv\p\a\..\b"), r"\\srv\p\b");
        // Les points et espaces au bout d'un nom, que Windows ignore.
        assert_eq!(resolu(r"C:\a\b. "), r"C:\a\b");
        // Sans `.` ni `..`, rien ne change.
        assert_eq!(resolu(r"C:\Users\fête 🎉"), r"C:\Users\fête 🎉");
        let long = format!(r"C:\{}\..\b", "a".repeat(300));
        assert_eq!(resolu(&long), r"C:\b");
    }

    #[test]
    fn points_laisses_hors_d_un_chemin_absolu() {
        for texte in [r"a\..\b", r"C:a\..\b", r"\a\..\b", r"\\?\C:\a\..\b", ""] {
            assert_eq!(resolu(texte), texte);
        }
    }

    #[test]
    fn chemin_court_inchange() {
        assert_eq!(
            chemin_etendu(Path::new(r"C:\Users")),
            OsString::from(r"C:\Users")
        );
    }

    #[test]
    fn chemin_long_prefixe() {
        let long = format!(r"C:\{}", "a".repeat(250));
        assert_eq!(
            chemin_etendu(&PathBuf::from(&long)),
            OsString::from(format!(r"\\?\{long}"))
        );
    }

    #[test]
    fn un_chemin_long_perd_ses_points_et_ses_barres() {
        let long = "a".repeat(250);
        assert_eq!(
            chemin_etendu(&PathBuf::from(format!(r"C:/x/./{long}\..\{long}"))),
            OsString::from(format!(r"\\?\C:\x\{long}"))
        );
    }

    #[test]
    fn chemin_unc_long() {
        let long = format!(r"\\serveur\partage\{}", "a".repeat(250));
        assert_eq!(
            chemin_etendu(&PathBuf::from(&long)),
            OsString::from(format!(r"\\?\UNC\serveur\partage\{}", "a".repeat(250)))
        );
    }

    #[test]
    fn chemin_deja_prefixe_garde() {
        let p = format!(r"\\?\C:\{}", "a".repeat(250));
        assert_eq!(chemin_etendu(&PathBuf::from(&p)), OsString::from(&p));
    }

    #[test]
    fn la_longueur_se_compte_en_unites_utf16() {
        // 120 émojis : 123 caractères, mais 243 unités UTF-16, ce que Windows compte.
        let long = format!(r"C:\{}", "🎉".repeat(120));
        assert_eq!(
            chemin_etendu(Path::new(&long)),
            OsString::from(format!(r"\\?\{long}"))
        );
    }

    #[test]
    fn un_nom_qui_n_est_pas_de_l_unicode_valide_reste_intact() {
        // Une moitié de paire de substitution seule : permise dans un nom Windows.
        let mut unites: Vec<u16> = r"\\serveur\partage\".encode_utf16().collect();
        unites.extend(std::iter::repeat_n(u16::from(b'a'), 250));
        unites.push(0xD800);
        let chemin = PathBuf::from(OsString::from_wide(&unites));
        let mut attendu: Vec<u16> = r"\\?\UNC\".encode_utf16().collect();
        attendu.extend(&unites[2..]);
        assert_eq!(chemin_etendu(&chemin), OsString::from_wide(&attendu));
    }

    #[test]
    fn prefixe_etendu_retire() {
        let unites = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        assert_eq!(
            sans_prefixe_etendu(&unites(r"\\?\C:\A~1\B.TXT")),
            unites(r"C:\A~1\B.TXT")
        );
        assert_eq!(
            sans_prefixe_etendu(&unites(r"\\?\UNC\serveur\partage\A~1")),
            unites(r"\\serveur\partage\A~1")
        );
        assert_eq!(sans_prefixe_etendu(&unites(r"C:\a")), unites(r"C:\a"));
        assert_eq!(sans_prefixe_etendu(&unites(r"\\?\C:\")), unites(r"C:\"));
        // Ni disque ni partage : le préfixe reste, le chemin ne devient pas relatif.
        for garde in [
            r"\\?\Volume{0b1e5c2a-9f43-4d1e-8a6b-2c9d4e7f1a30}\$Recycle.Bin\S-1-5-21-1",
            r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy1\a",
            r"\\?\C:",
            r"\\?\1:\a",
        ] {
            assert_eq!(
                sans_prefixe_etendu(&unites(garde)),
                unites(garde),
                "{garde}"
            );
        }
    }

    #[test]
    fn chemin_de_peripherique_garde() {
        let p = format!(r"\\.\C:\{}", "a".repeat(250));
        assert_eq!(chemin_etendu(&PathBuf::from(&p)), OsString::from(&p));
    }
}
