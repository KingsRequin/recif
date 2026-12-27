//! Des PDF d'essai, écrits par les tests.

use std::io::Write;

use flate2::Compression;
use flate2::write::ZlibEncoder;

/// Un PDF de `pages`, chacune la fin de son dictionnaire (« /MediaBox [0 0 595 842] »), une case
/// noire dans son coin bas gauche ; `info`, l'intérieur du dictionnaire de sa fiche. Les objets :
/// 1 le catalogue, 2 les pages, 3 la case, 4 la fiche, puis les pages.
pub(super) fn pdf(pages: &[&str], info: &[u8]) -> Vec<u8> {
    en_clair(&objets(pages, info), "")
}

/// [`pdf`], sa table en flux compressé et ses objets sans flux dans un paquet (PDF 1.5).
pub(super) fn pdf_compresse(pages: &[&str], info: &[u8]) -> Vec<u8> {
    pdf_compresse_long(pages, info, None)
}

/// [`pdf_compresse`], la longueur de son paquet dans un objet à part, le dernier : `ailleurs`, où
/// « LONG » est la vraie.
pub(super) fn pdf_compresse_long(pages: &[&str], info: &[u8], ailleurs: Option<&str>) -> Vec<u8> {
    let objets = objets(pages, info);
    let (case, ranges): (Vec<_>, Vec<_>) = objets.iter().enumerate().partition(|&(i, _)| i == 2);
    let mut sortie = b"%PDF-1.5\n".to_vec();
    let place_case = sortie.len();
    sortie.extend([b"3 0 obj\n", &case[0].1[..], b"\nendobj\n"].concat());
    // Le paquet : l'index, puis les objets.
    let (mut index, mut corps) = (String::new(), Vec::new());
    for (i, objet) in &ranges {
        index += &format!("{} {} ", i + 1, corps.len());
        corps.extend([&objet[..], b" "].concat());
    }
    let paquet = objets.len() + 1;
    let place_paquet = sortie.len();
    let contenu = [index.as_bytes(), &corps].concat();
    let entete = format!("/Type /ObjStm /N {} /First {}", ranges.len(), index.len());
    let reference = ailleurs.map(|_| format!("{} 0 R", paquet + 2));
    let long = ajouter_un_flux(&mut sortie, paquet, &entete, &contenu, reference);
    let place_longueur = sortie.len();
    if let Some(ailleurs) = ailleurs {
        let longueur = ailleurs.replace("LONG", &long.to_string());
        sortie.extend(format!("{} 0 obj\n{longueur}\nendobj\n", paquet + 2).as_bytes());
    }
    // La table : genre, place ou paquet, rang ; prédite d'une ligne à l'autre.
    let table = sortie.len();
    let mut lignes = vec![[0, 0, 0, 0, 0]];
    let ligne = |genre: u8, deux: usize, trois: usize| {
        let deux = (deux as u32).to_be_bytes();
        [genre, deux[1], deux[2], deux[3], trois as u8]
    };
    for i in 0..objets.len() {
        lignes.push(match ranges.iter().position(|(r, _)| *r == i) {
            Some(rang) => ligne(2, paquet, rang),
            None => ligne(1, place_case, 0),
        });
    }
    lignes.push(ligne(1, place_paquet, 0));
    lignes.push(ligne(1, table, 0));
    if ailleurs.is_some() {
        lignes.push(ligne(1, place_longueur, 0));
    }
    let mut octets = Vec::new();
    let mut dessus = [0; 5];
    for ligne in &lignes {
        octets.push(2);
        octets.extend(
            ligne
                .iter()
                .zip(dessus)
                .map(|(a, b): (&u8, u8)| a.wrapping_sub(b)),
        );
        dessus = *ligne;
    }
    let entete = format!(
        "/Type /XRef /Size {} /W [1 3 1] /Root 1 0 R /Info 4 0 R \
         /DecodeParms << /Predictor 12 /Columns 5 >>",
        lignes.len()
    );
    ajouter_un_flux(&mut sortie, paquet + 1, &entete, &octets, None);
    sortie.extend(format!("startxref\n{table}\n%%EOF\n").as_bytes());
    sortie
}

pub(super) fn objets(pages: &[&str], info: &[u8]) -> Vec<Vec<u8>> {
    let enfants: String = (0..pages.len())
        .map(|i| format!("{} 0 R ", i + 5))
        .collect();
    let case = "0 0 50 50 re f";
    let mut objets = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        format!(
            "<< /Type /Pages /Kids [{enfants}] /Count {} >>",
            pages.len()
        )
        .into_bytes(),
        format!("<< /Length {} >>\nstream\n{case}\nendstream", case.len()).into_bytes(),
        [b"<< ", info, b" >>"].concat(),
    ];
    for page in pages {
        objets.push(
            format!("<< /Type /Page /Parent 2 0 R /Contents 3 0 R /Resources << >> {page} >>")
                .into_bytes(),
        );
    }
    objets
}

/// Les `objets`, numérotés depuis 1, et leur table en clair ; `fin`, ce que son dictionnaire a de
/// plus.
pub(super) fn en_clair(objets: &[Vec<u8>], fin: &str) -> Vec<u8> {
    let mut sortie = b"%PDF-1.4\n".to_vec();
    let mut lignes = String::new();
    for (i, objet) in objets.iter().enumerate() {
        lignes += &format!("{:010} 00000 n \n", sortie.len());
        let entete = format!("{} 0 obj\n", i + 1);
        sortie.extend([entete.as_bytes(), objet, b"\nendobj\n"].concat());
    }
    let table = sortie.len();
    let nombre = objets.len() + 1;
    let suite = format!(
        "xref\n0 {nombre}\n0000000000 65535 f \n{lignes}\
         trailer\n<< /Size {nombre} /Root 1 0 R /Info 4 0 R {fin} >>\nstartxref\n{table}\n%%EOF\n"
    );
    sortie.extend(suite.as_bytes());
    sortie
}

/// Ajoute le flux `octets`, compressé ; rend sa longueur, que son dictionnaire écrit `longueur` si
/// elle est donnée.
fn ajouter_un_flux(
    sortie: &mut Vec<u8>,
    numero: usize,
    entete: &str,
    octets: &[u8],
    longueur: Option<String>,
) -> usize {
    let mut compresse = ZlibEncoder::new(Vec::new(), Compression::default());
    compresse.write_all(octets).unwrap();
    let compresse = compresse.finish().unwrap();
    let longueur = longueur.unwrap_or_else(|| compresse.len().to_string());
    let debut =
        format!("{numero} 0 obj\n<< {entete} /Filter /FlateDecode /Length {longueur} >>\nstream\n");
    sortie.extend([debut.as_bytes(), &compresse, b"\nendstream\nendobj\n"].concat());
    compresse.len()
}
