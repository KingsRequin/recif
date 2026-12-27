//! Ce que contient un fichier au nom d'un document Office, d'après ses premiers octets. Devant un texte ou
//! des octets qu'il ne reconnaît pas, l'aperçu de Word ouvre sa boîte de conversion à l'écran, et laisse
//! une fenêtre vide quand on la referme (R931) : ceux-là ne vont pas jusqu'à lui.
//!
//! L'extension, elle, ne dit rien : Word montre un RTF, une page HTML ou un docx nommés « .doc ».

use std::fs::File;
use std::io::Read;
use std::path::Path;

use recif_core::apercu::texte::{SONDE, decoder};

/// Un document composé (MS-CFB, 2.2) : Word, Excel et PowerPoint d'avant 2007, Outlook, et tout document
/// chiffré.
pub(super) const COMPOSE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
/// Ce qui commence un document qu'un gestionnaire d'Office sait lire.
const DOCUMENTS: [&[u8]; 6] = [
    &COMPOSE,
    // Une archive : Office Open XML et OpenDocument.
    b"PK\x03\x04",
    // D'avant les documents composés : Word 2, puis Excel 2, 3 et 4.
    &[0xDB, 0xA5],
    &[0x09, 0x00, 0x04, 0x00],
    &[0x09, 0x02, 0x06, 0x00],
    &[0x09, 0x04, 0x06, 0x00],
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Contenu {
    /// Un format d'Office, ou un fichier que l'on n'a pas pu lire : son gestionnaire en jugera.
    Document,
    /// Du texte seul : Récif le montre lui-même.
    Texte,
    /// Rien de tout cela.
    Autre,
}

/// Ce que contient `chemin`, sur un ouvrier. Lit 8 Kio.
pub fn contenu_de(chemin: &Path) -> Contenu {
    let mut debut = Vec::with_capacity(SONDE);
    let lu = File::open(chemin).and_then(|f| f.take(SONDE as u64).read_to_end(&mut debut));
    lu.map_or(Contenu::Document, |_: usize| reconnaitre(&debut))
}

fn reconnaitre(debut: &[u8]) -> Contenu {
    if DOCUMENTS.iter().any(|d| debut.starts_with(d)) || est_un_rtf(debut) {
        return Contenu::Document;
    }
    if debut.starts_with(b"%PDF-") {
        return Contenu::Autre;
    }
    let Some((texte, _)) = decoder(debut) else {
        // Des octets nuls : Word passe ceux d'une page HTML, pas ceux d'un document XML.
        let sans_nuls: Vec<u8> = debut.iter().copied().filter(|&o| o != 0).collect();
        let page = decoder(&sans_nuls).is_some_and(|(texte, _)| est_une_page(&texte));
        return if page {
            Contenu::Document
        } else {
            Contenu::Autre
        };
    };
    let xml = est_du_xml(&texte) && !texte.contains('\0');
    if xml || est_une_page(&texte) || est_un_message(&texte) {
        Contenu::Document
    } else if texte.chars().any(est_une_commande) {
        Contenu::Autre
    } else {
        Contenu::Texte
    }
}

/// Un RTF, lu sur ses octets : il finit parfois par un octet nul. Word le veut sans BOM, ni UTF-16.
fn est_un_rtf(debut: &[u8]) -> bool {
    let debut = debut.trim_ascii_start();
    debut
        .get(..5)
        .is_some_and(|d| d.eq_ignore_ascii_case(b"{\\rtf"))
}

/// Une page HTML, telle que Word la reconnaît. Un fragment (`<p>`, `<div>`) est pour lui du texte, et il
/// refuse le XHTML qui commence comme du XML : essayés un à un.
fn est_une_page(texte: &str) -> bool {
    const PAGES: [&str; 5] = ["<html", "<head", "<body", "<table", "<!doctype html"];
    let debut = texte.trim_start().to_ascii_lowercase();
    let page = |balise: &&str| {
        debut
            .match_indices(*balise)
            .any(|(ici, _)| ouvre(&debut[ici..], balise))
    };
    debut.starts_with('<') && !debut.starts_with("<?xml") && PAGES.iter().any(page)
}

/// Un document XML, celui d'Office ou un autre ; pas du XHTML, que dit son doctype ou sa racine.
fn est_du_xml(texte: &str) -> bool {
    let texte = texte.trim_start().to_ascii_lowercase();
    let mut reste = texte.as_str();
    if !reste.starts_with("<?xml") {
        return false;
    }
    // Ce qui précède la racine : la déclaration, des instructions, des commentaires.
    while let Some(fin) = [("<?", "?>"), ("<!--", "-->")]
        .iter()
        .find_map(|(debut, fin)| reste.starts_with(debut).then_some(*fin))
    {
        let suite = reste.split_once(fin).map_or("", |(_, suite)| suite);
        reste = suite.trim_start();
    }
    !ouvre(reste, "<!doctype html") && !ouvre(reste, "<html")
}

/// Vrai si `texte` commence par `balise`, et non par une autre plus longue.
fn ouvre(texte: &str, balise: &str) -> bool {
    texte
        .strip_prefix(balise)
        .is_some_and(|suite| !suite.starts_with(|c: char| c.is_ascii_alphanumeric()))
}

/// Une page web d'un seul fichier (MHTML) : un message, dont l'en-tête dit la forme.
fn est_un_message(texte: &str) -> bool {
    let entete = texte.lines().take_while(|ligne| !ligne.trim().is_empty());
    entete.map(str::to_ascii_lowercase).any(|ligne| {
        ligne.starts_with("mime-version:") || ligne.starts_with("content-type: multipart/")
    })
}

/// Un caractère de commande que n'a pas un texte. Ceux d'après 0x7F ne disent rien : une lettre coupée au
/// bout de la lecture en donne.
fn est_une_commande(c: char) -> bool {
    c < ' ' && !matches!(c, '\t' | '\n' | '\r' | '\x0B' | '\x0C' | '\x1A' | '\x1B')
}
