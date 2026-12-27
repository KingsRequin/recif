//! Les disques : lettre, nom du volume, espace et genre, avec un délai commun pour toute la
//! liste. Un volume qui ne répond pas (lecteur réseau déconnecté, lecteur de carte endormi)
//! est marqué non joignable au lieu de bloquer les autres.
//!
//! Chaque lecture de la liste part sur son propre fil. Au bout du délai, les fils en retard
//! sont abandonnés : ils finissent seuls, dans le vide, quand Windows répond enfin. Sur un partage, la lecture est
//! annulée passé sa patience, et les fils qui n'en reviennent pas sont comptés ([`patience`](crate::patience)).
//! [`espace`] lit un seul disque, sur le fil qui l'appelle, sans autre délai que cette patience.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
};
use windows::core::HSTRING;

use crate::patience::{Muet, PATIENCE, borner, partage_de};

mod sans_reveil;

pub(crate) use sans_reveil::designe;
pub use sans_reveil::{SansReveil, est_a_ce_pc};

// Valeurs de retour de `GetDriveTypeW` (winbase.h).
const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;
const DRIVE_REMOTE: u32 = 4;
const DRIVE_CDROM: u32 = 5;

/// Taille du tampon du nom de volume (`MAX_PATH + 1` mots).
const TAILLE_NOM: usize = 261;

/// Le genre d'un disque, d'après `GetDriveTypeW` (défini dans `recif-core`, qui en tire les
/// noms et la jauge).
pub use recif_core::disque::GenreDisque;

/// Un disque tel que la barre latérale l'affiche.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disque {
    pub lettre: char,
    /// Nom du volume ; vide si le disque n'en a pas ou n'a pas répondu.
    pub nom: String,
    pub total: u64,
    pub libre: u64,
    pub genre: GenreDisque,
    /// Faux si le disque n'a pas répondu dans le délai : les autres champs sont alors vides.
    pub joignable: bool,
}

/// Ce que la lecture d'un disque rend quand il répond.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LectureDisque {
    pub nom: String,
    pub total: u64,
    pub libre: u64,
}

/// Ce que le fil d'une lettre rapporte, dans l'ordre : son genre (vite lu), puis le reste.
enum Reponse {
    /// Une lettre à ignorer (disquette).
    Ignoree,
    Genre(GenreDisque),
    Lue(LectureDisque),
}

/// Liste les disques de la machine, triés par lettre. Les lectures qui n'ont pas répondu
/// avant `delai` (commun à toute la liste) donnent un disque non joignable.
pub fn lister_disques(delai: Duration) -> Vec<Disque> {
    lister_avec(
        lettres_logiques(),
        genre_du_lecteur,
        |lettre| patiemment(lettre, lire_disque),
        avant(Instant::now() + delai),
    )
}

/// La réponse suivante, tant que `echeance` n'est pas passée.
fn avant(echeance: Instant) -> impl FnMut(&Receiver<(char, Reponse)>) -> Option<(char, Reponse)> {
    move |reponses| {
        let reste = echeance.saturating_duration_since(Instant::now());
        reponses.recv_timeout(reste).ok()
    }
}

/// Comme [`lister_disques`], avec les lettres, les lectures et l'attente injectées (pour les tests).
/// `genre` rend `None` pour une lettre à ignorer (disquette) ; il est lu avant `lire`, qui
/// peut bloquer, pour qu'un disque injoignable garde son genre (« Lecteur réseau »). `prochaine` attend la
/// réponse suivante ; `None` une fois le délai passé, ou quand plus aucun fil ne répondra : le reste est injoignable.
fn lister_avec(
    lettres: impl IntoIterator<Item = char>,
    genre: impl Fn(char) -> Option<GenreDisque> + Send + Sync + 'static,
    lire: impl Fn(char) -> Result<LectureDisque, Muet> + Send + Sync + 'static,
    mut prochaine: impl FnMut(&Receiver<(char, Reponse)>) -> Option<(char, Reponse)>,
) -> Vec<Disque> {
    let genre = Arc::new(genre);
    let lire = Arc::new(lire);
    let (envoi, reception) = mpsc::channel();

    let mut attendues = HashSet::new();
    for lettre in lettres {
        if !attendues.insert(lettre) {
            continue;
        }
        let (genre, lire) = (Arc::clone(&genre), Arc::clone(&lire));
        let envoi = envoi.clone();
        // Fil détaché : s'il est en retard, personne n'écoute plus ses envois.
        thread::spawn(move || {
            let Some(g) = genre(lettre) else {
                let _ = envoi.send((lettre, Reponse::Ignoree));
                return;
            };
            if envoi.send((lettre, Reponse::Genre(g))).is_ok()
                && let Ok(lue) = lire(lettre)
            {
                let _ = envoi.send((lettre, Reponse::Lue(lue)));
            }
        });
    }
    drop(envoi);

    let mut genres = HashMap::new();
    let mut disques = Vec::new();
    while !attendues.is_empty()
        && let Some((lettre, reponse)) = prochaine(&reception)
    {
        match reponse {
            Reponse::Ignoree => {
                attendues.remove(&lettre);
            }
            Reponse::Genre(g) => {
                genres.insert(lettre, g);
            }
            Reponse::Lue(l) => {
                attendues.remove(&lettre);
                disques.push(Disque {
                    lettre,
                    nom: l.nom,
                    total: l.total,
                    libre: l.libre,
                    genre: genres.get(&lettre).copied().unwrap_or(GenreDisque::Autre),
                    joignable: true,
                });
            }
        }
    }
    disques.extend(attendues.into_iter().map(|lettre| Disque {
        lettre,
        nom: String::new(),
        total: 0,
        libre: 0,
        genre: genres.get(&lettre).copied().unwrap_or(GenreDisque::Autre),
        joignable: false,
    }));
    disques.sort_by_key(|d| d.lettre);
    disques
}

/// Espace total et libre (pour l'utilisateur courant, en octets) du disque `lettre`, ou
/// `None` en cas d'erreur, ou d'un partage muet. Peut attendre toute la patience d'un partage : à
/// appeler depuis un ouvrier, qui ne sert alors que ces lectures.
pub fn espace(lettre: char) -> Option<(u64, u64)> {
    patiemment(lettre, espace_ici).ok().flatten()
}

/// `lire` le disque `lettre`, sur ce fil, ou borné s'il est sur un partage.
fn patiemment<T: Send + 'static>(
    lettre: char,
    lire: impl FnOnce(char) -> T + Send + 'static,
) -> Result<T, Muet> {
    match partage_de(Path::new(&format!(r"{lettre}:\"))) {
        Some(partage) => borner(&partage, PATIENCE, move || lire(lettre)),
        None => Ok(lire(lettre)),
    }
}

fn espace_ici(lettre: char) -> Option<(u64, u64)> {
    let racine = racine(lettre);
    let (mut libre, mut total) = (0u64, 0u64);
    // SAFETY: `racine` est terminée par un zéro ; `libre` et `total` sont des `u64` valides
    // pendant l'appel ; le troisième compteur est omis.
    unsafe {
        GetDiskFreeSpaceExW(&racine, Some(&mut libre), Some(&mut total), None).ok()?;
    }
    Some((total, libre))
}

/// Les lettres des lecteurs présents, d'après `GetLogicalDrives` (un bit par lettre).
pub(crate) fn lettres_logiques() -> Vec<char> {
    // SAFETY: appel sans pointeur ni condition préalable.
    let masque = unsafe { GetLogicalDrives() };
    ('A'..='Z')
        .enumerate()
        .filter(|(rang, _)| masque & (1 << rang) != 0)
        .map(|(_, lettre)| lettre)
        .collect()
}

fn racine(lettre: char) -> HSTRING {
    HSTRING::from(format!("{lettre}:\\"))
}

#[cfg(test)]
mod tests;

/// Le genre du lecteur `lettre`, ou `None` pour une disquette (ignorée). Lu avant le volume,
/// qui peut bloquer : un disque injoignable garde ainsi son genre s'il a pu le donner.
pub(crate) fn genre_du_lecteur(lettre: char) -> Option<GenreDisque> {
    let genre = genre_de_la_racine(&racine(lettre));
    let disquette = genre == GenreDisque::Amovible && matches!(lettre, 'A' | 'B');
    (!disquette).then_some(genre)
}

/// Le genre du disque dont c'est la racine : `C:\`, le dossier où il est monté, ou un partage.
pub(crate) fn genre_de_la_racine(racine: &HSTRING) -> GenreDisque {
    // SAFETY: `racine` est une chaîne UTF-16 terminée par un zéro, vivante pendant l'appel.
    match unsafe { GetDriveTypeW(racine) } {
        DRIVE_FIXED => GenreDisque::Fixe,
        DRIVE_REMOVABLE => GenreDisque::Amovible,
        DRIVE_REMOTE => GenreDisque::Reseau,
        DRIVE_CDROM => GenreDisque::Optique,
        _ => GenreDisque::Autre,
    }
}

/// La vraie lecture : nom du volume et espace. Peut bloquer longtemps sur un volume qui ne
/// répond pas : toujours l'appeler par [`patiemment`], depuis un fil détachable. Un lecteur sans média (optique
/// vide, carte absente) reste listé, sans nom ni espace.
fn lire_disque(lettre: char) -> LectureDisque {
    let nom = lire_nom(&racine(lettre)).unwrap_or_default();
    let (total, libre) = espace_ici(lettre).unwrap_or((0, 0));
    LectureDisque { nom, total, libre }
}

fn lire_nom(racine: &HSTRING) -> Option<String> {
    let mut tampon = [0u16; TAILLE_NOM];
    // SAFETY: `racine` est terminée par un zéro ; `tampon` est un tampon de sortie valide dont
    // la longueur est transmise ; les autres sorties sont absentes.
    unsafe {
        GetVolumeInformationW(racine, Some(&mut tampon), None, None, None, None).ok()?;
    }
    let longueur = tampon.iter().position(|&c| c == 0).unwrap_or(tampon.len());
    Some(
        OsString::from_wide(&tampon[..longueur])
            .to_string_lossy()
            .into_owned(),
    )
}
