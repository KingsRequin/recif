//! Où mène un lien cliqué dans un Markdown (R272, R387). Le fichier peut venir de n'importe où :
//! un clic ne lance jamais un programme, et ne va chercher un fichier ni sur un autre ordinateur
//! ni par un protocole inconnu.

use std::path::{Component, Path, PathBuf};

use super::genre::{Genre, genre_de};
use crate::noms::type_de_windows;

/// Ce que fait un clic sur un lien.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lien {
    /// Une adresse web ou de courriel, pour le navigateur ou la messagerie.
    Adresse(String),
    /// Un document à ouvrir avec son appli.
    Ouvrir(PathBuf),
    /// Tout autre fichier, ou un dossier : la liste le montre, rien ne se lance.
    Montrer(PathBuf),
}

/// Les seuls protocoles suivis.
const PROTOCOLES: [&str; 3] = ["http://", "https://", "mailto:"];

/// Les documents d'Office qui peuvent porter des macros : montrés, pas ouverts.
const AVEC_MACROS: [&str; 5] = ["docm", "xlsm", "doc", "xls", "ppt"];

/// Où mène `lien`, écrit dans le fichier `document` ; `None` s'il ne mène nulle part (une ancre,
/// un autre protocole, un chemin absolu ou d'un autre ordinateur).
pub fn cible_du_lien(document: &Path, lien: &str) -> Option<Lien> {
    if let Some(adresse) = adresse_suivie(lien) {
        return Some(Lien::Adresse(adresse));
    }
    let chemin = lien.split(['?', '#']).next().unwrap_or_default();
    let chemin = decoder_les_pourcents(chemin)?;
    // Un deux-points est un protocole, un lecteur ou un flux d'un fichier ; une barre en tête, un
    // chemin absolu ou un autre ordinateur.
    if chemin.contains(':')
        || chemin.chars().any(char::is_control)
        || chemin.starts_with(['/', '\\'])
    {
        return None;
    }
    let cible = joindre(document.parent()?, &chemin)?;
    Some(if s_ouvre(&cible) {
        Lien::Ouvrir(cible)
    } else {
        Lien::Montrer(cible)
    })
}

/// `adresse`, prête à partir au navigateur ou à la messagerie, si son protocole se suit ; aussi
/// celle d'un raccourci internet.
pub fn adresse_suivie(adresse: &str) -> Option<String> {
    PROTOCOLES
        .iter()
        .any(|p| {
            adresse
                .get(..p.len())
                .is_some_and(|debut| debut.eq_ignore_ascii_case(p))
        })
        .then(|| encoder(adresse))
}

/// `adresse` avec ses blancs, ses guillemets et ses autres signes interdits en `%XX` : Windows la
/// passe au navigateur dans une ligne de commande, où ils ouvriraient d'autres arguments.
fn encoder(adresse: &str) -> String {
    let mut encodee = String::with_capacity(adresse.len());
    for c in adresse.chars() {
        if c.is_whitespace() || c.is_control() || matches!(c, '"' | '<' | '>' | '\\') {
            for octet in c.encode_utf8(&mut [0; 4]).bytes() {
                encodee.push_str(&format!("%{octet:02X}"));
            }
        } else {
            encodee.push(c);
        }
    }
    encodee
}

/// `texte` avec ses `%XX` décodés ; `None` si le résultat n'est pas de l'UTF-8. Un `%` seul reste.
fn decoder_les_pourcents(texte: &str) -> Option<String> {
    let octets = texte.as_bytes();
    let chiffre = |i: usize| octets.get(i).and_then(|&o| char::from(o).to_digit(16));
    let mut decodes = Vec::with_capacity(octets.len());
    let mut i = 0;
    while let Some(&o) = octets.get(i) {
        match (o, chiffre(i + 1), chiffre(i + 2)) {
            (b'%', Some(haut), Some(bas)) => {
                decodes.push((haut * 16 + bas) as u8);
                i += 3;
            }
            _ => {
                decodes.push(o);
                i += 1;
            }
        }
    }
    String::from_utf8(decodes).ok()
}

/// `relatif` depuis `dossier`, sans `.` ni `..` ; `None` s'il remonte au-dessus de la racine ou ne
/// désigne aucun nom. Les points et les espaces à la fin d'un nom s'en vont, comme Windows le fait
/// à l'ouverture : « a.exe. » y est « a.exe ».
fn joindre(dossier: &Path, relatif: &str) -> Option<PathBuf> {
    let mut chemin = dossier.to_path_buf();
    let mut nomme = false;
    for nom in relatif.split(['/', '\\']) {
        match nom {
            "" | "." => {}
            ".." => {
                if !matches!(chemin.components().next_back(), Some(Component::Normal(_))) {
                    return None;
                }
                chemin.pop();
            }
            _ => {
                let nom = nom.trim_end_matches(['.', ' ']);
                if nom.is_empty() || est_un_peripherique(nom) {
                    return None;
                }
                chemin.push(nom);
                nomme = true;
            }
        }
    }
    nomme.then_some(chemin)
}

/// Vrai pour `CON`, `NUL`, `COM1`… : ouvrir un périphérique peut attendre sans fin.
fn est_un_peripherique(nom: &str) -> bool {
    let base = nom.split('.').next().unwrap_or_default().trim_end();
    let numerote = |p: &str| {
        base.len() == 4
            && base.get(..3).is_some_and(|b| b.eq_ignore_ascii_case(p))
            && base.ends_with(|c: char| c.is_ascii_digit())
    };
    ["con", "prn", "aux", "nul"]
        .iter()
        .any(|p| base.eq_ignore_ascii_case(p))
        || numerote("com")
        || numerote("lpt")
}

/// Vrai si `chemin` s'ouvre d'un clic : un document, dont l'ouverture ne lance que l'appli qui le
/// lit. La liste dit ce qui s'ouvre, non ce qui ne s'ouvre pas : une extension oubliée se montre.
fn s_ouvre(chemin: &Path) -> bool {
    let Some(nom) = chemin.file_name() else {
        return false;
    };
    let avec_macros = type_de_windows(&nom.to_string_lossy()).is_some_and(|e| {
        AVEC_MACROS
            .iter()
            .any(|macros| e.eq_ignore_ascii_case(macros))
    });
    !avec_macros
        && matches!(
            genre_de(nom),
            Genre::Image
                | Genre::Animation
                | Genre::Texte
                | Genre::Markdown
                | Genre::Video
                | Genre::Son
                | Genre::Pdf
                | Genre::Office
        )
}

#[cfg(test)]
mod tests;
