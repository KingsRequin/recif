//! Le nom d'un élément distant, et son chemin depuis la racine de son hôte : des octets.

use std::fmt;

use super::noms::montrer;

/// Le nom d'un élément : ni vide, ni `.`, ni `..`, sans `/` ni zéro. Un hôte qui en donne un autre ment (R2219).
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NomDistant(Vec<u8>);

impl NomDistant {
    pub fn new(octets: impl Into<Vec<u8>>) -> Option<Self> {
        let octets = octets.into();
        let bon = !matches!(&octets[..], b"" | b"." | b"..")
            && !octets.iter().any(|octet| matches!(octet, b'/' | 0));
        bon.then_some(Self(octets))
    }

    pub fn octets(&self) -> &[u8] {
        &self.0
    }

    /// Pour l'écran seulement (voir [`montrer`]).
    pub fn affiche(&self) -> String {
        montrer(&self.0)
    }

    /// Il commence par un point : caché, comme un fichier caché de Windows.
    pub fn est_cache(&self) -> bool {
        self.0.starts_with(b".")
    }
}

impl fmt::Debug for NomDistant {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("…")
    }
}

/// Un chemin absolu, dont les segments sont séparés par un seul `/`, sans `.` ni `..`. Le parent d'un lien est donc le
/// dossier qui le montre, jamais celui de sa cible.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CheminDistant(Vec<u8>);

impl CheminDistant {
    pub fn racine() -> Self {
        Self(b"/".to_vec())
    }

    /// Les `/` doublés ou de fin s'effacent ; `None` si le chemin est relatif, ou si un segment n'est pas un nom.
    pub fn new(octets: impl AsRef<[u8]>) -> Option<Self> {
        let segments = octets.as_ref().strip_prefix(b"/")?.split(|&o| o == b'/');
        segments
            .filter(|segment| !segment.is_empty())
            .try_fold(Self::racine(), |chemin, segment| {
                Some(chemin.joindre(&NomDistant::new(segment)?))
            })
    }

    pub fn octets(&self) -> &[u8] {
        &self.0
    }

    pub fn joindre(&self, nom: &NomDistant) -> Self {
        let mut octets = self.0.clone();
        if octets != b"/" {
            octets.push(b'/');
        }
        octets.extend_from_slice(&nom.0);
        Self(octets)
    }

    /// `None` à la racine.
    pub fn parent(&self) -> Option<Self> {
        let coupe = self.0.iter().rposition(|&octet| octet == b'/')?;
        match &self.0[..coupe] {
            [] if self.0.len() == 1 => None,
            [] => Some(Self::racine()),
            avant => Some(Self(avant.to_vec())),
        }
    }

    /// Le dernier segment ; `None` à la racine.
    pub fn nom(&self) -> Option<NomDistant> {
        self.segments().next_back()
    }

    /// Du premier au dernier ; aucun à la racine.
    pub fn segments(&self) -> impl DoubleEndedIterator<Item = NomDistant> {
        let segments = self.0.split(|&octet| octet == b'/');
        segments
            .filter(|segment| !segment.is_empty())
            .map(|segment| NomDistant(segment.to_vec()))
    }

    /// La racine, ou un dossier qu'elle porte (`/etc`, `/srv`, `/sdcard`) : il ne se supprime ni ne se renomme (R2216).
    pub fn est_de_premier_niveau(&self) -> bool {
        self.segments().nth(1).is_none()
    }

    /// Vrai pour `dossier` lui-même, et tout ce qu'il contient.
    pub fn est_dans(&self, dossier: &Self) -> bool {
        let reste = self.0.strip_prefix(&dossier.0[..]);
        reste.is_some_and(|reste| reste.is_empty() || reste.starts_with(b"/") || dossier.0 == b"/")
    }

    /// L'arrivée d'une écriture encore en cours, d'après son seul nom.
    pub fn est_provisoire(&self) -> bool {
        self.nom().is_some_and(|nom| est_un_nom_provisoire(&nom))
    }

    /// Pour l'écran seulement (voir [`montrer`]).
    pub fn affiche(&self) -> String {
        montrer(&self.0)
    }
}

impl fmt::Debug for CheminDistant {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("…")
    }
}

const DEBUT_D_UN_PROVISOIRE: &[u8] = b".recif-";
const FIN_D_UN_PROVISOIRE: &[u8] = b".partiel";
const CHIFFRES_D_UN_PROVISOIRE: usize = 16;

/// Le nom d'une arrivée tant qu'elle n'est pas entière (R2213) ; `marque` se tire au sort.
pub fn nom_provisoire(marque: u64) -> NomDistant {
    NomDistant(format!(".recif-{marque:016x}.partiel").into_bytes())
}

pub fn est_un_nom_provisoire(nom: &NomDistant) -> bool {
    let marque = (nom.0.strip_prefix(DEBUT_D_UN_PROVISOIRE))
        .and_then(|reste| reste.strip_suffix(FIN_D_UN_PROVISOIRE));
    marque.is_some_and(|marque| {
        marque.len() == CHIFFRES_D_UN_PROVISOIRE
            && (marque.iter()).all(|octet| matches!(octet, b'0'..=b'9' | b'a'..=b'f'))
    })
}
