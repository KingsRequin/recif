//! Chemins Windows : découpe en segments cliquables, dossier parent, saisie de l'utilisateur.
//! Logique pure : aucun accès au disque. Les chemins restent des `Path` (unités UTF-16 gardées) ;
//! le texte n'est que l'affichage.

mod cles;
mod repli;
mod saisie;
#[cfg(test)]
mod tests;

pub use cles::{CleDeChemin, ClesDesAncetres, memes_chemins};
pub use repli::{Repli, replier};
pub use saisie::normaliser_saisie;

use std::ffi::{OsStr, OsString};
use std::path::{Component, Path, PathBuf, Prefix};

/// Un morceau du chemin, tel qu'on l'affiche dans la barre d'adresse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    /// Texte affiché (`E:`, `Voyages`, `\\machine\partage`…), sans le préfixe long. C'est du texte
    /// d'interface : il peut avoir perdu des unités UTF-16 isolées, jamais s'en servir pour agir.
    pub nom: String,
    /// Chemin réel qui mène jusqu'à ce segment (préfixe long gardé pour l'accès), construit
    /// sur les composants du chemin et non sur le texte affiché.
    pub chemin: PathBuf,
}

/// La lettre d'un préfixe de disque (`E:` ou `\\?\E:`).
fn lettre_du_prefixe(prefixe: Prefix<'_>) -> Option<char> {
    match prefixe {
        Prefix::Disk(l) | Prefix::VerbatimDisk(l) => Some(char::from(l.to_ascii_uppercase())),
        _ => None,
    }
}

/// Découpe un chemin en segments : racine (lettre, partage UNC ou `\\?\`) puis dossiers.
pub fn segments(chemin: &Path) -> Vec<Segment> {
    let mut resultat: Vec<Segment> = Vec::new();
    let mut cumul = PathBuf::new();
    for composant in chemin.components() {
        match composant {
            Component::Prefix(p) => {
                let (nom, barre) = match (lettre_du_prefixe(p.kind()), p.kind()) {
                    (Some(lettre), _) => (format!("{lettre}:"), true),
                    (
                        None,
                        Prefix::UNC(machine, partage) | Prefix::VerbatimUNC(machine, partage),
                    ) => (
                        format!(
                            r"\\{}\{}",
                            machine.to_string_lossy(),
                            partage.to_string_lossy()
                        ),
                        false,
                    ),
                    (None, _) => (p.as_os_str().to_string_lossy().into_owned(), false),
                };
                cumul.push(p.as_os_str());
                if barre {
                    // `E:` seul désigne le dossier courant du disque : la racine garde sa barre.
                    cumul.push(r"\");
                }
                resultat.push(Segment {
                    nom,
                    chemin: cumul.clone(),
                });
            }
            // La barre d'une racine de disque ou de partage est déjà posée par le préfixe.
            Component::RootDir if !resultat.is_empty() => {}
            Component::RootDir => {
                cumul.push(r"\");
                resultat.push(Segment {
                    nom: r"\".to_string(),
                    chemin: cumul.clone(),
                });
            }
            Component::CurDir => {}
            Component::ParentDir | Component::Normal(_) => {
                let nom = composant.as_os_str();
                cumul.push(nom);
                resultat.push(Segment {
                    nom: nom.to_string_lossy().into_owned(),
                    chemin: cumul.clone(),
                });
            }
        }
    }
    resultat
}

/// Dossier parent, ou `None` à la racine.
pub fn parent(chemin: &Path) -> Option<PathBuf> {
    let mut s = segments(chemin);
    if s.len() < 2 {
        return None;
    }
    s.pop();
    s.pop().map(|p| p.chemin)
}

/// La lettre du disque qui porte `chemin` (« E: », `E:\Visuels`, `\\?\E:\…`), en majuscule ;
/// `None` pour un partage UNC ou un chemin relatif.
pub fn lettre_du_chemin(chemin: impl AsRef<Path>) -> Option<char> {
    match chemin.as_ref().components().next() {
        Some(Component::Prefix(p)) => lettre_du_prefixe(p.kind()),
        _ => None,
    }
}

/// Vrai si `a` et `b` désignent le même chemin pour Windows : la casse ne compte pas, les
/// accents si (`Été` n'est pas `Ete`). Un chemin qui n'est pas de l'Unicode valide ne
/// ressemble qu'à lui-même : ses unités isolées ne se replient pas.
pub fn meme_chemin(a: impl AsRef<Path>, b: impl AsRef<Path>) -> bool {
    let (a, b) = (a.as_ref().as_os_str(), b.as_ref().as_os_str());
    if a == b {
        return true;
    }
    #[cfg(test)]
    REPLIS.set(REPLIS.get() + 1);
    match (a.to_str(), b.to_str()) {
        (Some(a), Some(b)) if a.is_ascii() && b.is_ascii() => a.eq_ignore_ascii_case(b),
        (Some(a), Some(b)) => sans_casse(a).eq(sans_casse(b)),
        _ => false,
    }
}

/// Le texte, casse repliée comme Windows compare les noms (voir [`meme_chemin`]).
fn sans_casse(texte: &str) -> impl Iterator<Item = char> + '_ {
    texte.chars().flat_map(char::to_lowercase)
}

#[cfg(test)]
thread_local! {
    /// Combien de comparaisons et de clés ont replié la casse d'un chemin sur ce fil, pour les essais
    /// qui comptent ce travail.
    pub(crate) static REPLIS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Le serveur et le partage d'un préfixe réseau (`\\serveur\partage` ou
/// `\\?\UNC\serveur\partage`).
fn partage_du_prefixe(prefixe: Prefix<'_>) -> Option<(&OsStr, &OsStr)> {
    match prefixe {
        Prefix::UNC(serveur, partage) | Prefix::VerbatimUNC(serveur, partage) => {
            Some((serveur, partage))
        }
        _ => None,
    }
}

/// `chemin` sans son préfixe étendu : `\\?\E:\a` devient `E:\a`, `\\?\UNC\s\p\a` devient `\\s\p\a`.
/// `None` s'il n'en a pas, ou s'il n'a pas d'autre écriture (`\\?\Volume{…}`). Windows nettoie un
/// chemin simple (point ou espace en fin de nom) : à l'appelant de vérifier où il mène.
pub fn sans_prefixe_etendu(chemin: &Path) -> Option<PathBuf> {
    let mut composants = chemin.components();
    let Some(Component::Prefix(prefixe)) = composants.next() else {
        return None;
    };
    let mut simple = OsString::new();
    match prefixe.kind() {
        Prefix::VerbatimDisk(lettre) => simple.push(format!("{}:", char::from(lettre))),
        Prefix::VerbatimUNC(serveur, partage) => {
            simple.push(r"\\");
            simple.push(serveur);
            simple.push(r"\");
            simple.push(partage);
        }
        _ => return None,
    }
    simple.push(composants.as_path());
    Some(simple.into())
}

/// `chemin` tel que Windows le prend à la lettre : préfixé de `\\?\`, `D:\a.` n'est plus `D:\a`. Ses `.`, `..` et `/`, que Windows ne
/// comprend plus alors, sont résolus. Rendu tel quel s'il est déjà préfixé, relatif, ou de périphérique (`\\.\`). C'est ici, et
/// nulle part ailleurs, que le préfixe s'ajoute.
pub fn chemin_exact(chemin: &Path) -> PathBuf {
    let mut composants = chemin.components();
    let Some(Component::Prefix(prefixe)) = composants.next() else {
        return chemin.to_owned();
    };
    let mut exact = OsString::from(r"\\?\");
    match prefixe.kind() {
        // « D:a » part du dossier courant de D:.
        Prefix::Disk(lettre) if chemin.has_root() => {
            exact.push(format!("{}:", char::from(lettre)));
        }
        Prefix::UNC(serveur, partage) => {
            exact.push(r"UNC\");
            exact.push(serveur);
            exact.push(r"\");
            exact.push(partage);
        }
        _ => return chemin.to_owned(),
    }
    let mut noms = Vec::new();
    for composant in composants {
        match composant {
            Component::Normal(nom) => noms.push(nom),
            Component::ParentDir => {
                noms.pop();
            }
            _ => {}
        }
    }
    if noms.is_empty() {
        exact.push(r"\");
    }
    for nom in noms {
        exact.push(r"\");
        exact.push(nom);
    }
    exact.into()
}

/// Vrai si les deux composants désignent la même chose pour Windows : un disque s'écrit avec ou
/// sans `\\?\`, un partage avec ou sans `\\?\UNC\`, et les noms se comparent comme
/// [`meme_chemin`] (sans casse, accents comptés).
fn meme_composant(a: Component<'_>, b: Component<'_>) -> bool {
    match (a, b) {
        (Component::Prefix(a), Component::Prefix(b)) => {
            match (lettre_du_prefixe(a.kind()), lettre_du_prefixe(b.kind())) {
                (Some(x), Some(y)) => x == y,
                (None, None) => {
                    match (partage_du_prefixe(a.kind()), partage_du_prefixe(b.kind())) {
                        (Some((s1, p1)), Some((s2, p2))) => {
                            meme_chemin(s1, s2) && meme_chemin(p1, p2)
                        }
                        (None, None) => meme_chemin(a.as_os_str(), b.as_os_str()),
                        _ => false,
                    }
                }
                _ => false,
            }
        }
        (Component::Normal(a), Component::Normal(b)) => meme_chemin(a, b),
        (a, b) => a == b,
    }
}

/// Vrai si `a` et `b` désignent le même chemin pour Windows : mêmes composants, comparés sans
/// casse (accents comptés), un disque écrit avec ou sans `\\?\`, un partage avec ou sans
/// `\\?\UNC\`.
pub fn memes_composants(a: &Path, b: &Path) -> bool {
    let (mut a, mut b) = (a.components(), b.components());
    loop {
        match (a.next(), b.next()) {
            (None, None) => return true,
            (Some(x), Some(y)) if meme_composant(x, y) => {}
            _ => return false,
        }
    }
}

/// `chemin` vu après que `ancien` est devenu `nouveau` (renommé ou déplacé) : `nouveau` suivi de
/// ce que `chemin` a sous `ancien`. Les composants se comparent sans casse, comme Windows (un
/// disque ou un partage s'écrivent avec ou sans `\\?\`) ; `None` si `chemin` n'est ni `ancien`
/// ni dessous. `.` et `..` comptent comme des noms, à la lettre : rien n'est résolu, et
/// `D:\a\..\b` n'est pas sous `D:\b`. Un chemin tapé dans la barre d'adresse n'en a plus
/// (résolus à la saisie, R241) ; un chemin venu d'ailleurs qui en garde n'est rebasé que si
/// `ancien` les écrit de même.
pub fn rebaser(chemin: &Path, ancien: &Path, nouveau: &Path) -> Option<PathBuf> {
    let mut reste = chemin.components();
    for composant in ancien.components() {
        if !meme_composant(reste.next()?, composant) {
            return None;
        }
    }
    let reste = reste.as_path();
    // `join` d'un chemin vide ajouterait une barre au bout.
    Some(if reste.as_os_str().is_empty() {
        nouveau.to_path_buf()
    } else {
        nouveau.join(reste)
    })
}

/// [`rebaser`], ou `None` si le chemin reste écrit à la lettre près : ce que suit un onglet.
pub fn deplace(chemin: &Path, ancien: &Path, nouveau: &Path) -> Option<PathBuf> {
    rebaser(chemin, ancien, nouveau).filter(|suivi| suivi.as_os_str() != chemin.as_os_str())
}

/// Le chemin affiché d'un dossier suivi, après que son chemin réel (celui que Windows lit sur sa
/// poignée) est passé de `avant` à `apres`. Le chemin affiché peut différer du chemin réel sans
/// que rien n'ait bougé : un lecteur réseau (`Z:` pour `\\serveur\partage`), un lecteur `subst`,
/// une jonction ou un lien traversés. D'où la règle (R229) :
/// - le chemin affiché est le chemin réel d'avant (sans casse) : il devient le nouveau ;
/// - seul le nom a changé (même parent réel) et le chemin affiché finit par ce nom : il garde
///   son parent affiché et prend le nouveau nom (le lecteur `Z:` reste) ;
/// - sinon, il devient le nouveau chemin réel. Un nom affiché qui n'est pas celui du dossier
///   (une jonction, la racine d'un lecteur `subst`) ne mène pas au dossier renommé.
///
/// Un chemin réel qui n'a pas bougé (identique à la lettre) dit que c'est le chemin affiché qui
/// ne mène plus au dossier (une jonction ou un dossier de montage renommés, un lecteur
/// réaffecté, R239) : il devient le chemin réel.
pub fn affiche_apres_deplacement(affiche: &Path, avant: &Path, apres: &Path) -> PathBuf {
    if avant.as_os_str() == apres.as_os_str() || memes_composants(affiche, avant) {
        return apres.to_path_buf();
    }
    let meme_parent = match (avant.parent(), apres.parent()) {
        (Some(a), Some(b)) => memes_composants(a, b),
        _ => false,
    };
    let meme_nom = match (affiche.file_name(), avant.file_name()) {
        (Some(a), Some(b)) => meme_chemin(a, b),
        _ => false,
    };
    match (affiche.parent(), apres.file_name()) {
        (Some(parent), Some(nom)) if meme_parent && meme_nom => parent.join(nom),
        _ => apres.to_path_buf(),
    }
}
