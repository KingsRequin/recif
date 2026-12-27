//! Le texte de l'aperçu (R269) : son encodage, ce qu'on en garde (2 Mo, 2 000 lignes, 2 000
//! caractères par ligne), et le JSON d'une seule ligne remis en lignes.

use serde::de::IgnoredAny;
use unicode_segmentation::UnicodeSegmentation;

use crate::format::nombre;

/// Au plus ce nombre de lignes montrées.
pub const LIGNES_MAX: usize = 2000;
/// Au plus ces octets lus d'un fichier.
pub const OCTETS_MAX: usize = 2 * 1024 * 1024;
/// Une ligne plus longue se coupe là, et finit par « … ».
pub const CARACTERES_MAX: usize = 2000;
/// Une tabulation avance à la colonne suivante multiple de ce nombre.
pub const TABULATION: usize = 4;
/// Les premiers octets, qui disent si un fichier est du texte.
pub const SONDE: usize = 8 * 1024;

/// Vrai si `debut`, les premiers octets d'un fichier d'un type inconnu, ne sont pas du texte. Un caractère coupé à la fin n'en dit rien.
pub fn est_un_binaire(debut: &[u8]) -> bool {
    debut.contains(&0) || std::str::from_utf8(debut).is_err_and(|e| e.error_len().is_some())
}

/// Au-delà de cette imbrication, un JSON garde sa ligne : chaque niveau décale les suivants.
const PROFONDEUR_MAX: usize = 128;

const BOM_UTF8: &[u8] = &[0xEF, 0xBB, 0xBF];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encodage {
    Utf8,
    Utf16,
    Windows1252,
}

impl Encodage {
    /// Son nom, pour les infos.
    pub fn nom(self) -> &'static str {
        match self {
            Encodage::Utf8 => "UTF-8",
            Encodage::Utf16 => "UTF-16",
            Encodage::Windows1252 => "Windows-1252",
        }
    }
}

/// Ce qui manque à la fin d'un texte borné.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Coupe {
    Aucune,
    /// Il ne garde que ses premières lignes, sur `total` quand tout le fichier a été lu.
    Lignes {
        total: Option<usize>,
    },
    /// Il s'arrête au dernier octet lu.
    Octets,
}

impl Coupe {
    /// La dernière ligne de l'aperçu, qui dit ce qui manque (dessin C) ; vide si rien ne manque.
    pub fn phrase(self) -> String {
        let debut = || format!("{} premières lignes", nombre(LIGNES_MAX as u64));
        match self {
            Coupe::Aucune => String::new(),
            Coupe::Lignes { total: None } => debut(),
            Coupe::Lignes { total: Some(total) } => {
                format!("{} sur {}", debut(), nombre(total as u64))
            }
            Coupe::Octets => "2 premiers Mo".to_owned(),
        }
    }

    /// Le nombre de lignes du fichier, pour les infos, quand l'aperçu en montre `montrees`.
    pub fn lignes(self, montrees: usize) -> String {
        match self {
            Coupe::Aucune => nombre(montrees as u64),
            Coupe::Lignes { total: Some(total) } => nombre(total as u64),
            Coupe::Lignes { total: None } | Coupe::Octets => {
                format!("plus de {}", nombre(montrees as u64))
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TexteBorne {
    pub lignes: Vec<String>,
    /// Chacune telle que le fichier l'écrit, si elle ne se montre pas ainsi.
    pub origines: Vec<Option<Box<str>>>,
    pub coupe: Coupe,
}

/// Le texte de `octets` (R269) : UTF-8 (avec ou sans BOM), UTF-16 avec BOM, sinon Windows-1252 ;
/// `None` pour un binaire (un NUL dans les [`SONDE`] premiers octets, hors UTF-16).
pub fn decoder(octets: &[u8]) -> Option<(String, Encodage)> {
    if let Some(suite) = octets.strip_prefix(&[0xFF, 0xFE]) {
        return Some((utf16(suite, u16::from_le_bytes), Encodage::Utf16));
    }
    if let Some(suite) = octets.strip_prefix(&[0xFE, 0xFF]) {
        return Some((utf16(suite, u16::from_be_bytes), Encodage::Utf16));
    }
    if octets[..octets.len().min(SONDE)].contains(&0) {
        return None;
    }
    // Un BOM dit l'encodage, même si un octet abîmé suit.
    if let Some(suite) = octets.strip_prefix(BOM_UTF8) {
        return Some((String::from_utf8_lossy(suite).into_owned(), Encodage::Utf8));
    }
    Some(match std::str::from_utf8(octets) {
        Ok(texte) => (texte.to_owned(), Encodage::Utf8),
        Err(_) => (
            octets.iter().map(|&o| windows_1252(o)).collect(),
            Encodage::Windows1252,
        ),
    })
}

/// L'UTF-16 `octets`, sans son BOM ; un octet seul à la fin (une lecture bornée) s'en va.
fn utf16(octets: &[u8], unite: fn([u8; 2]) -> u16) -> String {
    let unites = octets.as_chunks::<2>().0.iter().map(|&o| unite(o));
    char::decode_utf16(unites)
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

/// Le caractère de l'octet `o` en Windows-1252 : Latin-1, sauf de 0x80 à 0x9F (les cinq octets
/// sans caractère y gardent leur code de commande, comme dans Windows).
fn windows_1252(o: u8) -> char {
    const DE_80_A_9F: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8D}', 'Ž',
        '\u{8F}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9D}',
        'ž', 'Ÿ',
    ];
    match o {
        0x80..=0x9F => DE_80_A_9F[usize::from(o - 0x80)],
        _ => char::from(o),
    }
}

/// Les lignes de `texte` : où chacune commence, et son texte sans sa fin (`\n`, `\r\n` ou `\r`) ;
/// une fin de ligne en dernier n'en ouvre pas une de plus.
fn lignes_de(texte: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut debut = 0;
    std::iter::from_fn(move || {
        let reste = &texte[debut..];
        if reste.is_empty() {
            return None;
        }
        let ici = debut;
        let fin = reste.find(['\n', '\r']).unwrap_or(reste.len());
        debut += fin
            + match &reste[fin..] {
                "" => 0,
                suite if suite.starts_with("\r\n") => 2,
                _ => 1,
            };
        Some((ici, &reste[..fin]))
    })
}

/// Le début de `texte` que l'aperçu garde, ses [`LIGNES_MAX`] premières lignes telles quelles, et ce
/// qui manque ; `entier` si tout le fichier a été lu.
pub fn debut(texte: &str, entier: bool) -> (&str, Coupe) {
    let mut lignes = lignes_de(texte);
    let Some((fin, _)) = lignes.nth(LIGNES_MAX) else {
        let coupe = if entier { Coupe::Aucune } else { Coupe::Octets };
        return (texte, coupe);
    };
    let total = entier.then(|| LIGNES_MAX + 1 + lignes.count());
    (&texte[..fin], Coupe::Lignes { total })
}

/// Les lignes que l'aperçu montre de `texte` ; `entier` si tout le fichier a été lu.
pub fn borner(texte: &str, entier: bool) -> TexteBorne {
    let (debut, coupe) = debut(texte, entier);
    let (lignes, origines) = lignes_de(debut)
        .map(|(_, ligne)| {
            let montree = ligne_montree(ligne);
            let origine = (montree != ligne).then(|| ligne.into());
            (montree, origine)
        })
        .unzip();
    TexteBorne {
        lignes,
        origines,
        coupe,
    }
}

/// `ligne` telle qu'elle se montre : tabulations en espaces, coupée à [`CARACTERES_MAX`], ses
/// caractères de commande en espaces (certains la couperaient en deux à l'écran).
pub(super) fn ligne_montree(ligne: &str) -> String {
    let mut montree = String::with_capacity(ligne.len().min(CARACTERES_MAX + 3));
    let mut n = 0;
    for c in ligne.chars() {
        if n == CARACTERES_MAX {
            montree.push('…');
            break;
        }
        if c == '\t' {
            let espaces = espaces_de_tabulation(n);
            montree.extend(std::iter::repeat_n(' ', espaces));
            n += espaces;
            continue;
        }
        montree.push(match c {
            '\u{2028}' | '\u{2029}' => ' ',
            c if c.is_control() => ' ',
            c => c,
        });
        n += 1;
    }
    montree
}

/// Les espaces que montre une tabulation après `n` caractères montrés.
pub(super) fn espaces_de_tabulation(n: usize) -> usize {
    (TABULATION - n % TABULATION).min(CARACTERES_MAX - n)
}

/// Vrai si `ligne`, rendue par [`borner`], a perdu sa fin.
pub fn est_coupee(ligne: &str) -> bool {
    ligne.ends_with('…') && ligne.chars().count() > CARACTERES_MAX
}

/// Le JSON `texte` remis en lignes, deux espaces par niveau, sans toucher à l'ordre des clés ni à
/// l'écriture des nombres (`serde_json` trierait les unes et réécrirait les autres). `None` si ce
/// n'est pas du JSON valide, ou s'il est imbriqué au-delà de [`PROFONDEUR_MAX`]. Il s'arrête après
/// [`LIGNES_MAX`] lignes et une de plus : l'aperçu n'en montre pas davantage.
pub fn reindenter_json(texte: &str) -> Option<String> {
    serde_json::from_str::<IgnoredAny>(texte).ok()?;
    let mut sortie = String::new();
    let mut niveau = 0;
    let mut lignes = 1;
    let mut a_la_ligne = |sortie: &mut String, niveau: usize| {
        lignes += 1;
        sortie.push('\n');
        sortie.extend(std::iter::repeat_n("  ", niveau));
        lignes > LIGNES_MAX
    };
    let mut reste = texte;
    while let Some(c) = reste.chars().next() {
        let mut lus = c.len_utf8();
        let pleine = match c {
            '"' => {
                lus = fin_de_chaine(reste);
                sortie.push_str(&reste[..lus]);
                false
            }
            '{' | '[' => {
                sortie.push(c);
                let suite = reste[1..].trim_start();
                if suite.starts_with(['}', ']']) {
                    sortie.push_str(&suite[..1]);
                    lus = reste.len() - suite.len() + 1;
                    false
                } else {
                    niveau += 1;
                    if niveau > PROFONDEUR_MAX {
                        return None;
                    }
                    a_la_ligne(&mut sortie, niveau)
                }
            }
            '}' | ']' => {
                niveau -= 1;
                let pleine = a_la_ligne(&mut sortie, niveau);
                sortie.push(c);
                pleine
            }
            ',' => {
                sortie.push(c);
                a_la_ligne(&mut sortie, niveau)
            }
            ':' => {
                sortie.push_str(": ");
                false
            }
            c if c.is_ascii_whitespace() => false,
            c => {
                sortie.push(c);
                false
            }
        };
        if pleine {
            // Un signe sur la ligne de trop : elle compte comme une ligne.
            sortie.push('…');
            break;
        }
        reste = &reste[lus..];
    }
    Some(sortie)
}

/// La longueur de la chaîne JSON au début de `texte`, guillemets compris.
fn fin_de_chaine(texte: &str) -> usize {
    let mut echappe = false;
    for (i, o) in texte.bytes().enumerate().skip(1) {
        match o {
            _ if echappe => echappe = false,
            b'\\' => echappe = true,
            b'"' => return i + 1,
            _ => {}
        }
    }
    texte.len()
}

/// Combien de colonnes de chasse fixe prend `texte`, signe par signe tel que l'œil les voit.
pub fn colonnes(texte: &str) -> usize {
    if texte.is_ascii() {
        return texte.len();
    }
    texte.graphemes(true).map(colonnes_d_un_signe).sum()
}

/// Les colonnes d'un seul signe, un graphème d'Unicode : celles de son caractère le plus large, deux pour un
/// idéogramme ou un émoji. U+FE0F en fait un émoji (« ⚠ » en prend une, « ⚠️ » deux), et deux lettres
/// régionales un drapeau. Prennent leur place : les voyelles des écritures de l'Inde, du khmer et du birman, le
/// « ำ » thaï ou lao, les marques du katakana demi-chasse.
pub(super) fn colonnes_d_un_signe(signe: &str) -> usize {
    let regionale = |c: char| ('\u{1F1E6}'..='\u{1F1FF}').contains(&c);
    let mut suite = signe.chars();
    let premiere = suite.next().unwrap_or_default();
    if colonnes_du_caractere(premiere) == 0 {
        0
    } else if signe.contains('\u{FE0F}') || (regionale(premiere) && suite.clone().any(regionale)) {
        2
    } else if indienne(premiere) {
        signe.chars().count()
    } else {
        let large = signe.chars().map(colonnes_du_caractere).max();
        let marques =
            suite.filter(|c| matches!(c, '\u{E33}' | '\u{EB3}' | '\u{FF9E}' | '\u{FF9F}'));
        large.unwrap_or_default() + marques.count()
    }
}

/// Vrai pour les écritures de l'Inde, le khmer et le birman : leurs voyelles prennent de la place, et leur dessin
/// déborde de ses colonnes.
pub fn indienne(c: char) -> bool {
    matches!(u32::from(c), 0x0900..=0x0DFF | 0x1000..=0x109F | 0x1780..=0x17FF)
}

fn colonnes_du_caractere(c: char) -> usize {
    match u32::from(c) {
        0x0300..=0x036F | 0x200B..=0x200F | 0xFE00..=0xFE0F => 0,
        0x1100..=0x115F
        | 0x2E80..=0x303E
        | 0x3041..=0xA4CF
        | 0xAC00..=0xD7A3
        | 0xF900..=0xFAFF
        | 0xFE30..=0xFE6F
        | 0xFF00..=0xFF60
        | 0xFFE0..=0xFFE6
        | 0x1F300..=0x1FAFF
        | 0x20000..=0x3FFFD => 2,
        // Les émojis en couleur du plan de base (Unicode, `Emoji_Presentation`).
        0x231A..=0x231B
        | 0x23E9..=0x23EC
        | 0x23F0
        | 0x23F3
        | 0x25FD..=0x25FE
        | 0x2614..=0x2615
        | 0x2648..=0x2653
        | 0x267F
        | 0x2693
        | 0x26A1
        | 0x26AA..=0x26AB
        | 0x26BD..=0x26BE
        | 0x26C4..=0x26C5
        | 0x26CE
        | 0x26D4
        | 0x26EA
        | 0x26F2..=0x26F3
        | 0x26F5
        | 0x26FA
        | 0x26FD
        | 0x2705
        | 0x270A..=0x270B
        | 0x2728
        | 0x274C
        | 0x274E
        | 0x2753..=0x2755
        | 0x2757
        | 0x2795..=0x2797
        | 0x27B0
        | 0x27BF
        | 0x2B1B..=0x2B1C
        | 0x2B50
        | 0x2B55 => 2,
        _ => 1,
    }
}

#[cfg(test)]
mod tests;
