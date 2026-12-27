//! Un nom distant dans une liste, et retour (R2201).
//!
//! [`Entree::nom`](crate::entree::Entree::nom) est un texte de Windows, où `\` sépare un dossier de son contenu. Un nom
//! distant y entre par une écriture réversible : l'UTF-8 valide tel quel ; un `\`, un octet hors de l'UTF-8, et chaque
//! octet d'un caractère réservé à cette écriture, ou d'un signe qui trompe l'œil ([`trompeurs`]), deviennent un caractère
//! de U+F000 à U+F0FF. Ce module seul la fait et la défait.

use std::borrow::Cow;
use std::ffi::{OsStr, OsString};

use unicode_normalization::UnicodeNormalization;

use super::NomDistant;
use crate::signes::{sans_tromper, trompeurs};

/// Le caractère de l'octet zéro ; ceux des autres le suivent.
const RESERVE: u32 = 0xF000;

/// L'octet que `c` représente, s'il est un des caractères réservés.
fn octet_reserve(c: char) -> Option<u8> {
    u8::try_from(u32::from(c).checked_sub(RESERVE)?).ok()
}

fn reserver(octet: u8) -> char {
    char::from_u32(RESERVE + u32::from(octet)).unwrap_or(char::REPLACEMENT_CHARACTER)
}

/// Le nom à mettre dans une liste. Deux noms différents y restent différents.
pub fn en_liste(nom: &NomDistant) -> OsString {
    let mut ecrit = String::with_capacity(nom.octets().len());
    for morceau in nom.octets().utf8_chunks() {
        for (c, trompe) in trompeurs(morceau.valid()) {
            if trompe || c == '\\' || octet_reserve(c).is_some() {
                let mut place = [0; 4];
                ecrit.extend(c.encode_utf8(&mut place).bytes().map(reserver));
            } else {
                ecrit.push(c);
            }
        }
        ecrit.extend(morceau.invalid().iter().copied().map(reserver));
    }
    ecrit.into()
}

/// Les octets que dit un texte, chaque caractère réservé valant le sien.
fn octets(texte: &str) -> Vec<u8> {
    let mut octets = Vec::with_capacity(texte.len());
    for c in texte.chars() {
        match octet_reserve(c) {
            Some(octet) => octets.push(octet),
            None => octets.extend(c.encode_utf8(&mut [0; 4]).bytes()),
        }
    }
    octets
}

/// L'inverse exact de [`en_liste`] ; `None` pour un texte qu'elle n'a pas pu rendre.
pub fn depuis_la_liste(texte: &OsStr) -> Option<NomDistant> {
    let nom = depuis_la_saisie(texte.to_str()?)?;
    (en_liste(&nom) == texte).then_some(nom)
}

/// Le nom d'un texte que l'utilisateur a tapé, ou repris d'une liste et changé : un `\` tapé est un `\`. `None` s'il ne
/// peut pas nommer un élément.
pub fn depuis_la_saisie(texte: &str) -> Option<NomDistant> {
    NomDistant::new(octets(texte))
}

/// Le texte d'un champ où ce nom de liste se change : [`depuis_la_saisie`] en rend l'octet exact tant qu'il n'est pas touché.
pub fn a_saisir(texte: &OsStr) -> String {
    // Le seul caractère réservé qui se tape.
    texte.to_string_lossy().replace(reserver(b'\\'), r"\")
}

/// Le nom qu'un élément de ce PC, nommé `nom`, prend chez un hôte ; `None` s'il n'est pas de l'Unicode valide.
pub fn d_un_nom_du_pc(nom: &OsStr) -> Option<NomDistant> {
    NomDistant::new(nom.to_str()?)
}

/// Des octets d'un hôte, tels que les compare un téléphone : sans la casse, un « é » d'un seul tenant valant un « e » suivi de son
/// accent (R2600). Jamais pour agir.
pub fn sans_casse(octets: &[u8]) -> String {
    let texte = String::from_utf8_lossy(octets);
    // Une minuscule peut porter une marque de plus, qui se recompose.
    texte.nfc().flat_map(char::to_lowercase).nfc().collect()
}

/// Des octets d'un hôte (un nom, un chemin, la cible d'un lien) pour l'écran : ce qui n'est pas du texte, ou trompe l'œil,
/// y devient « \u{FFFD} ».
pub fn montrer(octets: &[u8]) -> String {
    sans_tromper(String::from_utf8_lossy(octets)).into_owned()
}

/// Ce que l'écran montre d'un nom de liste : le `\` y est un `\`, le reste comme [`montrer`]. Jamais pour agir.
pub fn lisible<'a>(texte: impl Into<Cow<'a, str>>) -> Cow<'a, str> {
    let texte = texte.into();
    if !texte.contains(|c| octet_reserve(c).is_some()) {
        return sans_tromper(texte);
    }
    montrer(&octets(&texte)).into()
}
