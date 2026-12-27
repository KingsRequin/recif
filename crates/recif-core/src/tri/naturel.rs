//! L'ordre « naturel » des noms, celui de Windows (R954).
//!
//! Place par place : la fin du nom, les signes, les nombres par valeur, puis les lettres, sans casse,
//! accents repliés. `fichier 2` passe avant `fichier 10`, et `c.txt` avant `c1.txt`.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::iter::Peekable;

use unicode_normalization::char::is_combining_mark;

use crate::texte::caracteres_replies;

/// Ce qu'un caractère replié met à sa place, dans l'ordre du tri.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Place {
    /// Un signe ASCII ou une espace : son rang ([`RANGS`]).
    Signe(u8),
    /// Un signe d'ailleurs, un émoji : par code.
    SigneAilleurs(char),
    Chiffre(u8),
    Lettre(char),
}

/// Les signes ASCII dont le rang ne suit pas le code : ceux qui ouvrent l'ordre, et ceux qui le ferment.
/// Les séparateurs d'abord : un chemin se range dossier par dossier.
const PREMIERS: &[u8] = b"/\\ -'";
const DERNIERS: &[u8] = b"+=";

/// Le rang des signes ASCII : [`PREMIERS`], les autres par code, puis [`DERNIERS`].
const RANGS: [u8; 128] = {
    const fn contient(signes: &[u8], code: u8) -> bool {
        let mut i = 0;
        while i < signes.len() {
            if signes[i] == code {
                return true;
            }
            i += 1;
        }
        false
    }
    let mut rangs = [0; 128];
    let mut suivant = 0;
    while suivant < PREMIERS.len() {
        rangs[PREMIERS[suivant] as usize] = suivant as u8;
        suivant += 1;
    }
    let mut code = 0u8;
    while code < 128 {
        if !code.is_ascii_alphanumeric() && !contient(PREMIERS, code) && !contient(DERNIERS, code) {
            rangs[code as usize] = suivant as u8;
            suivant += 1;
        }
        code += 1;
    }
    let mut i = 0;
    while i < DERNIERS.len() {
        rangs[DERNIERS[i] as usize] = suivant as u8;
        suivant += 1;
        i += 1;
    }
    // Dans une clé, les signes passent avant ces deux marques.
    assert!(suivant <= SIGNE_AILLEURS as usize && SIGNE_AILLEURS < NOMBRE && NOMBRE < b'a');
    rangs
};

impl Place {
    /// La place d'un caractère déjà replié.
    fn de(c: char) -> Self {
        match c {
            '0'..='9' => Self::Chiffre(c as u8),
            'a'..='z' => Self::Lettre(c),
            _ if c.is_ascii() => Self::Signe(RANGS[c as usize]),
            _ if c.is_alphanumeric() || change_la_lettre(c) => Self::Lettre(c),
            _ => Self::SigneAilleurs(c),
        }
    }
}

/// Vrai pour une marque qui s'écrit avec la lettre d'avant : le « ゛ » de « が », une voyelle, un ton (les
/// accents, eux, sont déjà repliés). Un sélecteur de variante ne dit que l'allure d'un signe.
fn change_la_lettre(c: char) -> bool {
    is_combining_mark(c) && !matches!(c, '\u{FE00}'..='\u{FE0F}' | '\u{E0100}'..='\u{E01EF}')
}

/// Les places d'un nom ASCII, le cas courant : il se replie sans passer par Unicode.
fn places_ascii(nom: &str) -> impl Iterator<Item = Place> + '_ {
    nom.bytes()
        .map(|o| Place::de(char::from(o.to_ascii_lowercase())))
}

/// Les places d'un nom quelconque.
fn places(nom: &str) -> impl Iterator<Item = Place> + '_ {
    caracteres_replies(nom).map(Place::de)
}

/// Le chiffre qui suit, s'il y en a un.
fn chiffre(places: &mut Peekable<impl Iterator<Item = Place>>) -> Option<u8> {
    match places.peek() {
        Some(&Place::Chiffre(c)) => {
            places.next();
            Some(c)
        }
        _ => None,
    }
}

/// Le nombre qui suit : combien de zéros l'ouvrent, et son premier autre chiffre.
fn sans_zeros(places: &mut Peekable<impl Iterator<Item = Place>>) -> (usize, Option<u8>) {
    let mut zeros = 0;
    loop {
        match chiffre(places) {
            Some(b'0') => zeros += 1,
            autre => return (zeros, autre),
        }
    }
}

/// Deux nombres, chiffre par chiffre, sans les convertir (aucun dépassement) : par valeur, et leurs
/// zéros de tête à part.
fn comparer_nombres(
    a: &mut Peekable<impl Iterator<Item = Place>>,
    b: &mut Peekable<impl Iterator<Item = Place>>,
) -> (Ordering, Ordering) {
    let ((zeros_a, mut ca), (zeros_b, mut cb)) = (sans_zeros(a), sans_zeros(b));
    // À longueur égale, le premier chiffre qui diffère décide.
    let mut valeur = Ordering::Equal;
    while ca.is_some() && cb.is_some() {
        valeur = valeur.then(ca.cmp(&cb));
        (ca, cb) = (chiffre(a), chiffre(b));
    }
    let longueur = ca.is_some().cmp(&cb.is_some());
    (longueur.then(valeur), zeros_a.cmp(&zeros_b))
}

/// Combien d'octets du début, pareils dans les deux noms, ne décident de rien : beaucoup de noms d'un
/// dossier commencent de même. Ils s'arrêtent devant un caractère ASCII qui n'est pas un chiffre : ni un
/// nombre ni une lettre et son accent n'y sont coupés.
fn debut_commun(a: &str, b: &str) -> usize {
    let mut commun = 0;
    for (rang, (x, y)) in a.bytes().zip(b.bytes()).enumerate() {
        if x != y {
            break;
        }
        if x.is_ascii() && !x.is_ascii_digit() {
            commun = rang;
        }
    }
    commun
}

/// L'ordre naturel de deux noms. À égalité, les zéros de tête (`a01` après `a1`), puis la comparaison
/// ordinale des chaînes d'origine tranchent.
pub fn comparer_naturel(a: &str, b: &str) -> Ordering {
    let commun = debut_commun(a, b);
    let (fin_a, fin_b) = (&a[commun..], &b[commun..]);
    let ordre = if fin_a.is_ascii() && fin_b.is_ascii() {
        comparer_places(places_ascii(fin_a), places_ascii(fin_b))
    } else {
        comparer_places(places(fin_a), places(fin_b))
    };
    ordre.then_with(|| a.cmp(b))
}

/// L'ordre de deux noms par leurs places, puis par les zéros de tête.
fn comparer_places(a: impl Iterator<Item = Place>, b: impl Iterator<Item = Place>) -> Ordering {
    let (mut a, mut b) = (a.peekable(), b.peekable());
    // Le premier écart de zéros de tête entre deux nombres de même valeur.
    let mut zeros = Ordering::Equal;
    loop {
        let ordre = match (a.peek(), b.peek()) {
            (None, None) => return zeros,
            (Some(Place::Chiffre(_)), Some(Place::Chiffre(_))) => {
                let (ordre, ecart) = comparer_nombres(&mut a, &mut b);
                zeros = zeros.then(ecart);
                ordre
            }
            // `None`, la fin du nom, passe avant tout.
            _ => a.next().cmp(&b.next()),
        };
        if ordre != Ordering::Equal {
            return ordre;
        }
    }
}

/// Dans une clé, ce qui précède un signe d'ailleurs, puis un nombre : après les signes ASCII, avant les
/// lettres.
const SIGNE_AILLEURS: u8 = 0x50;
const NOMBRE: u8 = 0x60;

/// Un nom préparé une fois pour toutes : un tri compare ses octets autant de fois qu'il faut sans rien
/// recalculer. Même ordre que [`comparer_naturel`].
pub(super) struct CleNaturelle<'a> {
    brut: Cow<'a, str>,
    octets: Vec<u8>,
}

impl<'a> CleNaturelle<'a> {
    pub(super) fn new(brut: Cow<'a, str>) -> Self {
        let octets = if brut.is_ascii() {
            octets_de(places_ascii(&brut), brut.len())
        } else {
            octets_de(places(&brut), brut.len())
        };
        Self { brut, octets }
    }
}

/// Les octets de la clé d'un nom de cette longueur.
fn octets_de(places: impl Iterator<Item = Place>, longueur: usize) -> Vec<u8> {
    // La place d'un nombre ou deux en plus, sans agrandir.
    let mut octets = Vec::with_capacity(longueur + 10);
    let mut places = places.peekable();
    while let Some(place) = places.next() {
        match place {
            Place::Signe(rang) => octets.push(rang),
            Place::SigneAilleurs(c) => {
                octets.push(SIGNE_AILLEURS);
                ecrire(c, &mut octets);
            }
            Place::Chiffre(premier) => ecrire_nombre(premier, &mut places, &mut octets),
            Place::Lettre(c) => ecrire(c, &mut octets),
        }
    }
    octets
}

/// Un caractère en UTF-8, dont les octets suivent l'ordre des codes.
fn ecrire(c: char, octets: &mut Vec<u8>) {
    octets.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
}

/// Le nombre qui commence par `premier` : combien de chiffres sans les zéros de tête, puis eux.
fn ecrire_nombre(
    premier: u8,
    places: &mut Peekable<impl Iterator<Item = Place>>,
    octets: &mut Vec<u8>,
) {
    octets.push(NOMBRE);
    let longueur = octets.len();
    octets.extend([0; 4]);
    let debut = octets.len();
    let mut suivant = Some(premier);
    while let Some(c) = suivant {
        if c != b'0' || octets.len() > debut {
            octets.push(c);
        }
        suivant = chiffre(places);
    }
    let chiffres = (octets.len() - debut) as u32;
    octets[longueur..debut].copy_from_slice(&chiffres.to_be_bytes());
}

/// [`comparer_naturel`] sur deux clés déjà calculées.
pub(super) fn comparer_cles(a: &CleNaturelle, b: &CleNaturelle) -> Ordering {
    // À clés égales, seuls les noms d'origine départagent : c'est rare.
    (a.octets.cmp(&b.octets)).then_with(|| comparer_naturel(&a.brut, &b.brut))
}
