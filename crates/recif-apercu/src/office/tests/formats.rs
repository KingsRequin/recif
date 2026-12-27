//! Ce que contient un fichier au nom d'un document Office. Les formes viennent d'essais sur le vrai Word : ce
//! qu'il montre est un document ; ce qui ouvre sa boîte de conversion n'en est pas un (R931). Word 2 et
//! Excel 4 n'ont pas pu être essayés.

use std::fs;

use tempfile::TempDir;

use super::super::formats::{Contenu, contenu_de};

/// Ce que dit `contenu_de` d'un « essai.doc » fait de `octets`.
fn contenu(octets: impl AsRef<[u8]>) -> Contenu {
    let dossier = TempDir::new().unwrap();
    let chemin = dossier.path().join("essai.doc");
    fs::write(&chemin, octets).unwrap();
    contenu_de(&chemin)
}

fn utf16(texte: &str) -> Vec<u8> {
    let unites = std::iter::once(0xFEFF).chain(texte.encode_utf16());
    unites.flat_map(u16::to_le_bytes).collect()
}

#[test]
fn un_document_dont_l_extension_ment_va_a_office() {
    let word_xml = "<?xml version=\"1.0\"?>\r\n<?mso-application progid=\"Word.Document\"?>\r\n<w:wordDocument/>";
    let page = "<html><body><p>Déjà</p></body></html>";
    for (nom, octets) in [
        ("docx", b"PK\x03\x04\x14\x00\x06\x00".to_vec()),
        (
            "doc",
            vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, 0, 0],
        ),
        ("Word 2", vec![0xDB, 0xA5, 0x2D, 0, 0, 0]),
        ("Excel 4", vec![0x09, 0x04, 0x06, 0, 0, 0]),
        ("rtf", br"{\rtf1\ansi Bonjour\par}".to_vec()),
        ("rtf après une ligne", b"\r\n {\\rtf1 x}".to_vec()),
        ("xml", word_xml.into()),
        ("xml en utf-16", utf16(word_xml)),
        ("html", page.into()),
        ("html en utf-16", utf16(page)),
        ("html après un BOM", format!("\u{FEFF}{page}").into()),
        ("html en majuscules", "<HTML><BODY>x".into()),
        ("html commenté", format!("<!-- un export -->{page}").into()),
        ("doctype", "\r\n<!DOCTYPE html><p>x</p>".into()),
        ("tableau", "<table><tr><td>a</td></tr></table>".into()),
        (
            "mht",
            "MIME-Version: 1.0\r\nContent-Type: multipart/related\r\n\r\nx".into(),
        ),
        (
            "mht de Word",
            "From: \"Word\"\r\nMIME-Version: 1.0\r\n\r\nx".into(),
        ),
    ] {
        assert_eq!(contenu(octets), Contenu::Document, "{nom}");
    }
}

/// Un classeur au format XML d'Excel 2003 : son `<Table>` n'est pas celui d'une page.
const CLASSEUR_XML: &str = "<?xml version=\"1.0\"?>\r\n<?mso-application progid=\"Excel.Sheet\"?>\r\n\
    <Workbook xmlns=\"urn:schemas-microsoft-com:office:spreadsheet\"><Worksheet><Table><Row/></Table>\
    </Worksheet></Workbook>";

#[test]
fn un_octet_nul_ne_fait_pas_un_faux() {
    let rtf = br"{\rtf1\ansi Bonjour\par}".as_slice();
    let page = b"<html><body>Bonjour</body></html>".as_slice();
    for (nom, octets) in [
        ("rtf", [rtf, b"\0"].concat()),
        ("rtf rempli de zéros", [rtf, &[0; 900]].concat()),
        ("rtf après des blancs", [b"\r\n ", rtf, b"\0"].concat()),
        ("html", [page, b"\0"].concat()),
        (
            "html, un zéro au milieu",
            [&page[..9], b"\0", &page[9..]].concat(),
        ),
        ("html en utf-16", utf16("<html><body>Déjà</body></html>\0")),
    ] {
        assert_eq!(contenu(octets), Contenu::Document, "{nom}");
    }
    // Word ouvre sa boîte de conversion devant ceux-là.
    let xml = "<?xml version=\"1.0\"?><w:wordDocument/>\0";
    assert_eq!(contenu(xml), Contenu::Autre);
    assert_eq!(contenu(utf16(xml)), Contenu::Autre);
    // Et celui-là n'a pas été essayé : sa fiche plutôt qu'une boîte à l'écran.
    let message = "MIME-Version: 1.0\r\nContent-Type: multipart/related\r\n\r\nx\0";
    assert_eq!(contenu(message), Contenu::Autre);
}

#[test]
fn seule_une_racine_html_fait_du_xhtml() {
    assert_eq!(contenu(CLASSEUR_XML), Contenu::Document);
    let page_en_donnee = "<?xml version=\"1.0\"?><notes><html>x</html></notes>";
    assert_eq!(contenu(page_en_donnee), Contenu::Document);
    for xhtml in [
        "<?xml version=\"1.0\"?>\r\n<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.0\"><html/>",
        "<?xml version=\"1.0\"?><!-- un export --><?style x?>\n<html xmlns=\"x\"><body/></html>",
    ] {
        assert_eq!(contenu(xhtml), Contenu::Texte, "{xhtml}");
    }
}

#[test]
fn un_rtf_que_word_ne_reconnait_pas_se_montre_en_texte() {
    // Derrière un BOM, ou en UTF-16, il ouvre sa boîte de conversion.
    assert_eq!(contenu("\u{FEFF}{\\rtf1 x}"), Contenu::Texte);
    assert_eq!(contenu(utf16("{\\rtf1 x}")), Contenu::Texte);
}

#[test]
fn du_texte_se_montre_sans_office() {
    // Une lettre coupée au bout de ce qui se lit : « ” » finit par 0x9D.
    let coupee = format!("{}”", "x".repeat(8 * 1024 - 1));
    for (nom, octets) in [
        ("sans accent", "x".repeat(3000).into_bytes()),
        ("utf-8", "Une ligne déjà écrite.\r\n".repeat(20).into()),
        ("windows-1252", b"D\xe9j\xe0 \xe9crit.\r\n".to_vec()),
        ("utf-16", utf16("Une ligne déjà écrite.")),
        ("lettre coupée", coupee.into()),
        ("chevrons", "<important> à lire".into()),
        ("fragment", "<div><p>Déjà</p></div>".into()),
        ("balise voisine", "<header>Déjà</header>".into()),
        (
            "xhtml",
            "<?xml version=\"1.0\"?><!DOCTYPE html><html><body>x".into(),
        ),
        (
            "lettre",
            "From: Paul\r\n\r\nMIME-Version: je ne sais pas.".into(),
        ),
    ] {
        assert_eq!(contenu(octets), Contenu::Texte, "{nom}");
    }
}

#[test]
fn le_reste_n_est_pas_un_document() {
    let hasard: Vec<u8> = (0..3000u32).map(|i| (i * i % 251 + 1) as u8).collect();
    for (nom, octets) in [
        ("zéros", vec![0; 3000]),
        ("sans aucun zéro", hasard),
        ("png", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec()),
        ("pdf sans aucun zéro", b"%PDF-1.7\r\n1 0 obj".to_vec()),
        ("programme", b"MZ\x90\0\x03\0".to_vec()),
    ] {
        assert_eq!(contenu(octets), Contenu::Autre, "{nom}");
    }
}

#[test]
fn un_fichier_qui_ne_se_lit_pas_est_laisse_a_son_gestionnaire() {
    let dossier = TempDir::new().unwrap();
    let absent = dossier.path().join("absent.docx");
    assert_eq!(contenu_de(&absent), Contenu::Document);
}
