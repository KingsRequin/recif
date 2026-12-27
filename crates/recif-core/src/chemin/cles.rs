//! Les clés qui rangent les chemins sans regarder leur casse.

use std::borrow::Borrow;
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

#[cfg(test)]
use super::REPLIS;
use super::{lettre_du_prefixe, partage_du_prefixe, sans_casse};

/// Ajoute à `cle` ce texte, casse repliée ; tel quel s'il n'est pas de l'Unicode valide.
fn replier_la_casse(texte: &OsStr, cle: &mut Vec<u8>) {
    match texte.to_str() {
        Some(t) if t.is_ascii() => cle.extend(t.bytes().map(|o| o.to_ascii_lowercase())),
        Some(t) => {
            for c in sans_casse(t) {
                cle.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
            }
        }
        None => cle.extend_from_slice(texte.as_encoded_bytes()),
    }
}

/// La clé d'un chemin, pour le ranger ou le chercher dans un ensemble : deux chemins ont la même
/// clé si et seulement si [`super::meme_chemin`] les dit égaux. Ce sont les octets du chemin casse repliée, ou
/// les siens tels quels s'il n'est pas de l'Unicode valide (il ne ressemble alors qu'à lui-même).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CleDeChemin(pub(super) Vec<u8>);

impl CleDeChemin {
    pub fn de(chemin: impl AsRef<Path>) -> Self {
        #[cfg(test)]
        REPLIS.set(REPLIS.get() + 1);
        let brut = chemin.as_ref().as_os_str();
        let mut cle = Vec::with_capacity(brut.len());
        replier_la_casse(brut, &mut cle);
        Self(cle)
    }

    /// La clé des composants de `chemin` : deux chemins ont la même si et seulement si
    /// [`super::memes_composants`] les dit égaux.
    pub fn des_composants(chemin: &Path) -> Self {
        Self(ClesDesAncetres::de(chemin).octets)
    }
}

/// Une clé de [`ClesDesAncetres`], à garder.
impl From<&[u8]> for CleDeChemin {
    fn from(octets: &[u8]) -> Self {
        Self(octets.to_vec())
    }
}

/// Une clé se cherche aussi par ses octets : voir [`ClesDesAncetres`].
impl Borrow<[u8]> for CleDeChemin {
    fn borrow(&self) -> &[u8] {
        &self.0
    }
}

/// Les clés d'un chemin et de tous ceux qui le contiennent, bâties d'un seul coup : chacune est le début
/// de celle du chemin.
pub struct ClesDesAncetres {
    octets: Vec<u8>,
    /// Où finit chaque clé, de la plus courte à la plus longue.
    fins: Vec<usize>,
}

impl ClesDesAncetres {
    pub fn de(chemin: &Path) -> Self {
        #[cfg(test)]
        REPLIS.set(REPLIS.get() + 1);
        let mut octets = Vec::with_capacity(chemin.as_os_str().len() + 2);
        // Un chemin relatif finit par le chemin vide.
        let entier = matches!(
            chemin.components().next(),
            Some(Component::Prefix(_) | Component::RootDir)
        );
        let mut fins = if entier { Vec::new() } else { vec![0] };
        for composant in chemin.components() {
            match composant {
                Component::Prefix(p) => {
                    if let Some(lettre) = lettre_du_prefixe(p.kind()) {
                        octets.extend([lettre.to_ascii_lowercase() as u8, b':']);
                    } else if let Some((serveur, partage)) = partage_du_prefixe(p.kind()) {
                        octets.extend(br"\\");
                        replier_la_casse(serveur, &mut octets);
                        octets.push(b'\\');
                        replier_la_casse(partage, &mut octets);
                    } else {
                        replier_la_casse(p.as_os_str(), &mut octets);
                    }
                }
                // La racine d'un disque ne contient pas « C: », le dossier courant de ce disque.
                Component::RootDir => fins.clear(),
                autre => replier_la_casse(autre.as_os_str(), &mut octets),
            }
            // Après chaque composant, racine comprise : `C:x` n'est pas `C:\x`.
            octets.push(b'\\');
            fins.push(octets.len());
        }
        Self { octets, fins }
    }

    /// La clé ([`CleDeChemin::des_composants`]) de chaque chemin de [`Path::ancestors`], dans le même ordre.
    pub fn iter(&self) -> impl Iterator<Item = &[u8]> {
        self.fins.iter().rev().map(|&fin| &self.octets[..fin])
    }
}

/// Vrai si les deux listes désignent les mêmes chemins au sens de [`super::meme_chemin`], en ensemble :
/// ni l'ordre ni les doublons ne comptent.
pub fn memes_chemins(a: &[PathBuf], b: &[PathBuf]) -> bool {
    cles_sans_casse(a) == cles_sans_casse(b)
}

/// Les clés triées et sans doublon de `liste`.
fn cles_sans_casse(liste: &[PathBuf]) -> Vec<CleDeChemin> {
    let mut cles: Vec<_> = liste.iter().map(CleDeChemin::de).collect();
    cles.sort();
    cles.dedup();
    cles
}
