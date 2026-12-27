//! Les entités XML d'un SVG (R355, R360, R364). roxmltree développe chaque renvoi `&nom;` du
//! document en texte : sous un renvoi, au plus 10 niveaux et 255 renvois, mais au niveau du
//! document autant de renvois qu'il y en a. Une entité de 8 Mo appelée 2,8 millions de fois
//! demanderait des To, et la lecture s'arrêterait sur une allocation impossible. Le
//! développement se compte donc sur le texte du SVG, avant son analyse (`chiffrage`).
//!
//! Une entité dont la valeur contient du balisage (`<`) ou un renvoi (`&`) rend le SVG trop
//! gros : roxmltree ferait de l'une des éléments et des attributs, bien plus lourds que leur
//! texte, et recopierait l'autre en morceaux. Sans elles, rien ne s'imbrique : un renvoi
//! développe sa valeur telle quelle, et le chiffre est exact. Les entités d'Illustrator
//! (adresses d'espaces de noms, styles comme `fill:#FFF;`) n'en ont pas.
//!
//! Le chiffre reste un majorant : chaque `<!ENTITY` du texte est une déclaration et chaque
//! `&nom;` un renvoi, y compris dans un commentaire ; une entité déclarée plusieurs fois vaut sa
//! valeur la plus longue (roxmltree garde la première, peut-être cachée dans un commentaire).
//! Seules les entités générales comptent : roxmltree 0.21 ne garde pas les entités paramètres
//! (`<!ENTITY % nom …>`), qu'aucun renvoi `&nom;` n'appelle.

use std::collections::HashMap;

use super::NOM_AU_PLUS;

/// Les noms des cinq entités prédéfinies, que roxmltree remplace par leur caractère.
const PREDEFINIES: [&str; 5] = ["lt", "gt", "amp", "apos", "quot"];

/// Le développement des entités d'un SVG.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(super) struct Developpement<'a> {
    /// Les octets de texte développés, que l'arbre XML garde.
    pub octets: u64,
    /// Les renvois développés.
    pub renvois: u64,
    /// Les déclarations d'entités générales, doublons compris, parmi lesquelles roxmltree
    /// cherche chaque renvoi, une à une.
    pub declarees: u64,
    /// La longueur de la plus longue valeur de chaque entité générale déclarée.
    longueurs: HashMap<&'a str, u64>,
}

impl Developpement<'_> {
    /// La longueur de `valeur` (un attribut) une fois ses renvois développés, au plus : chaque
    /// renvoi déclaré `&nom;` prend la place de la plus longue valeur de son entité ; un renvoi
    /// de caractère n'allonge rien, un renvoi inconnu (que roxmltree refusera) compte tel quel.
    pub fn longueur_developpee(&self, valeur: &str) -> u64 {
        renvois(valeur).fold(valeur.len() as u64, |longueur, nom| {
            match self.longueurs.get(nom) {
                Some(&developpe) => longueur
                    .saturating_add(developpe)
                    .saturating_sub(nom.len() as u64 + 2),
                None => longueur,
            }
        })
    }
}

/// Le développement des entités du SVG `texte` ; nul sans aucune déclaration d'entité, `None`
/// si la valeur d'une entité générale contient du balisage ou un renvoi, ou si son nom a plus
/// de [`NOM_AU_PLUS`] octets. Un renvoi à un nom non déclaré ne développe rien (roxmltree
/// refusera le SVG).
pub(super) fn developpement(texte: &str) -> Option<Developpement<'_>> {
    if !texte.contains("<!ENTITY") {
        return Some(Developpement::default());
    }
    let (longueurs, declarees) = declarations(texte)?;
    let mut total = Developpement {
        declarees,
        longueurs,
        ..Developpement::default()
    };
    for nom in renvois(texte) {
        total.renvois += 1;
        let octets = total.longueurs.get(nom).copied().unwrap_or(0);
        total.octets = total.octets.saturating_add(octets);
    }
    Some(total)
}

/// Les entités générales déclarées dans `texte` (`<!ENTITY nom "valeur">` ou `'valeur'`),
/// chacune avec la longueur de sa plus longue valeur, et le nombre de leurs déclarations,
/// doublons compris ; `None` si une valeur contient du balisage ou un renvoi, ou si un nom a
/// plus de [`NOM_AU_PLUS`] octets (roxmltree compare le nom de chaque renvoi à ceux des
/// déclarations). Une entité paramètre (`<!ENTITY % nom …>`) n'en est pas une. Une entité
/// externe (`SYSTEM`, `PUBLIC`) compte parmi les déclarations, mais ne se développe pas :
/// roxmltree n'a pas de quoi la lire.
fn declarations(texte: &str) -> Option<(HashMap<&str, u64>, u64)> {
    let mut longueurs: HashMap<&str, u64> = HashMap::new();
    let mut nombre = 0;
    for (debut, motif) in texte.match_indices("<!ENTITY") {
        let reste = texte[debut + motif.len()..].trim_start_matches(espace);
        if reste.starts_with('%') {
            continue;
        }
        nombre += 1;
        let fin_du_nom = reste.find(fin_de_nom).unwrap_or(reste.len());
        if fin_du_nom > NOM_AU_PLUS {
            return None;
        }
        let (nom, reste) = reste.split_at(fin_du_nom);
        let reste = reste.trim_start_matches(espace);
        let Some(guillemet) = reste.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
            continue;
        };
        let Some(fin) = reste[1..].find(guillemet) else {
            continue;
        };
        let valeur = &reste[1..=fin];
        if valeur.contains(['<', '&']) {
            return None;
        }
        if !nom.is_empty() {
            let longueur = longueurs.entry(nom).or_default();
            *longueur = (*longueur).max(valeur.len() as u64);
        }
    }
    Some((longueurs, nombre))
}

/// Les noms des renvois `&nom;` de `texte`, hors des renvois de caractères (`&#38;`) et des
/// entités prédéfinies. Chaque octet n'est lu qu'une fois.
fn renvois(texte: &str) -> impl Iterator<Item = &str> {
    let mut i = 0;
    std::iter::from_fn(move || {
        loop {
            let debut = i + texte[i..].find('&')? + 1;
            let fin = texte[debut..]
                .find(fin_de_nom)
                .map_or(texte.len(), |n| debut + n);
            i = fin;
            let nom = &texte[debut..fin];
            if texte[fin..].starts_with(';')
                && !nom.is_empty()
                && !nom.starts_with('#')
                && !PREDEFINIES.contains(&nom)
            {
                return Some(nom);
            }
        }
    })
}

/// Vrai pour un caractère qui ne peut pas être dans un nom XML, et le termine.
fn fin_de_nom(c: char) -> bool {
    espace(c) || matches!(c, ';' | '&' | '<' | '>' | '"' | '\'' | '=' | '/' | '%')
}

/// Vrai pour un espace au sens de XML : seulement ces quatre-là (U+1680, une espace pour
/// Unicode, peut être dans un nom).
pub(super) fn espace(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n')
}

#[cfg(test)]
mod tests;
