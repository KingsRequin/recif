//! Comparaison de textes sans casse ni accents, et le motif d'une recherche.

mod motif;

use unicode_normalization::UnicodeNormalization;

pub(crate) use motif::Mot;
pub use motif::Motif;

/// Vrai pour une diacritique combinante : les blocs des accents (U+0300–036F et leurs
/// suppléments U+1AB0–1AFF, U+1DC0–1DFF), des symboles (U+20D0–20FF) et des demi-marques
/// (U+FE20–FE2F). Les autres marques combinantes restent : elles changent la lettre (le
/// dakuten de « が ») ou écrivent une voyelle (devanagari, thaï, hébreu).
fn est_diacritique(c: char) -> bool {
    matches!(
        c,
        '\u{0300}'..='\u{036F}'
            | '\u{1AB0}'..='\u{1AFF}'
            | '\u{1DC0}'..='\u{1DFF}'
            | '\u{20D0}'..='\u{20FF}'
            | '\u{FE20}'..='\u{FE2F}'
    )
}

/// Une lettre sans accent qui ne se décompose pas : liée (œ, æ, ß) ou barrée (ø, ł, đ).
fn replier_lettre(c: char) -> impl Iterator<Item = char> {
    let (premier, second) = match c {
        'œ' | 'Œ' => ('o', Some('e')),
        'æ' | 'Æ' => ('a', Some('e')),
        'ß' | 'ẞ' => ('s', Some('s')),
        'ø' | 'Ø' => ('o', None),
        'ł' | 'Ł' => ('l', None),
        'đ' | 'Đ' => ('d', None),
        _ => (c, None),
    };
    premier.to_lowercase().chain(second)
}

/// Les caractères de `texte` tels qu'on les compare : décomposés (NFD : « é » composé et « e »
/// suivi de l'accent combinant, forme courante d'un nom venu d'un Mac, deviennent pareils),
/// sans leurs accents ([`est_diacritique`]), lettres liées ou barrées remplacées, en
/// minuscules.
pub(crate) fn caracteres_replies(texte: &str) -> impl Iterator<Item = char> + '_ {
    texte
        .nfd()
        .filter(|&c| !est_diacritique(c))
        .flat_map(replier_lettre)
        // Une minuscule peut porter une marque (« İ » donne « i » et un point combinant).
        .filter(|&c| !est_diacritique(c))
}

/// Vrai si `a` et `b` ne diffèrent que par la casse ou les accents (PROJETS = Projets, é = e).
pub fn egaux_sans_casse_ni_accents(a: &str, b: &str) -> bool {
    if a.is_ascii() && b.is_ascii() {
        return a.eq_ignore_ascii_case(b);
    }
    caracteres_replies(a).eq(caracteres_replies(b))
}

/// Le texte en minuscules, accents repliés : la forme sous laquelle on compare deux noms.
pub fn replie(texte: &str) -> String {
    if texte.is_ascii() {
        return texte.to_ascii_lowercase();
    }
    caracteres_replies(texte).collect()
}

#[cfg(test)]
mod tests;
