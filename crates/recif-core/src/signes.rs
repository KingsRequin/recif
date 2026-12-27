//! Les signes d'un nom qui trompent l'œil, et comment les montrer. Un nom écrit par quelqu'un d'autre (une archive, un hôte
//! distant) passe par ici avant tout écran ; jamais avant une action, qui veut le nom exact.

use std::borrow::Cow;

/// Ce qui lie les émojis d'une famille ou d'un métier en un seul dessin.
const LIAISON: char = '\u{200D}';

/// Un émoji, ou la marque et la teinte qui le suivent.
fn emoji(c: char) -> bool {
    matches!(c, '\u{2190}'..='\u{21FF}' | '\u{2600}'..='\u{27BF}' | '\u{2B00}'..='\u{2BFF}' | '\u{FE0F}' | '\u{1F000}'..='\u{1FAFF}')
}

/// Un signe de contrôle, une fin de ligne ou de paragraphe, une marque du sens de lecture, qui
/// peut faire lire « exe.pdf » pour « fdp.exe », ou un signe invisible, qui fait deux noms
/// identiques à l'œil.
fn douteux(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{AD}'
                | '\u{61C}'
                | '\u{180E}'
                | '\u{200B}'..='\u{200F}'
                | '\u{2028}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}'
                | '\u{3164}'
                | '\u{FEFF}'
                | '\u{FFF9}'..='\u{FFFB}'
        )
}

/// Chaque signe de `texte`, et s'il trompe : la liaison d'un émoji composé, entre deux émojis, n'en est pas.
pub fn trompeurs(texte: &str) -> impl Iterator<Item = (char, bool)> {
    let mut signes = texte.chars().peekable();
    let mut avant = '\0';
    std::iter::from_fn(move || {
        let c = signes.next()?;
        let lie = c == LIAISON && emoji(avant) && signes.peek().is_some_and(|&c| emoji(c));
        avant = c;
        Some((c, !lie && douteux(c)))
    })
}

/// `texte` pour l'écran : chaque signe qui trompe y devient « \u{FFFD} », qui se voit.
pub fn sans_tromper<'a>(texte: impl Into<Cow<'a, str>>) -> Cow<'a, str> {
    let texte = texte.into();
    if !trompeurs(&texte).any(|(_, trompe)| trompe) {
        return texte;
    }
    let signes = trompeurs(&texte).map(|(c, trompe)| match trompe {
        true => char::REPLACEMENT_CHARACTER,
        false => c,
    });
    Cow::Owned(signes.collect())
}
