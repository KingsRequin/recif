//! Les 3MF : leur zip, leurs objets et ce qui les place.

use std::io::{Cursor, Write};

use zip::write::SimpleFileOptions;

use super::*;
use crate::modele3d::troismf::lire_borne;

const RACINE: &str = "3D/3dmodel.model";

fn zip(entrees: &[(&str, &str)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (nom, contenu) in entrees {
        zip.start_file(*nom, SimpleFileOptions::default()).unwrap();
        zip.write_all(contenu.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// Un carré de 2 × 1 : quatre sommets, deux triangles.
const CARRE: &str = "<mesh><vertices><vertex x=\"0\" y=\"0\" z=\"0\"/><vertex x='2' y='0' z='0'/>\
    <vertex x=\"2\" y=\"1\" z=\"0\" /><vertex x=\"0\" y=\"1\" z=\"0\"/></vertices>\
    <triangles><triangle v1=\"0\" v2=\"1\" v3=\"2\"/><triangle v1=\"0\" v2=\"2\" v3=\"3\"/>\
    </triangles></mesh>";

fn modele(unite: &str, objets: &str, items: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?>\n<!-- un > et un \" -->\n<model {unite} xmlns=\"x\" xmlns:p=\"y\">\
         <metadata name=\"a>b\">&lt;vertex/></metadata><resources>{objets}</resources>\
         <build>{items}</build></model>"
    )
}

fn lu_de(objets: &str, items: &str) -> Result<Maillage, Echec> {
    lu("a.3mf", &zip(&[(RACINE, &modele("", objets, items))]))
}

#[test]
fn troismf_lu() {
    let objet = format!("<object id=\"1\" type=\"model\">{CARRE}</object>");
    let texte = modele("unit=\"millimeter\"", &objet, "<item objectid=\"1\"/>");
    let lu = lu(
        "a.3mf",
        &zip(&[("[Content_Types].xml", "<a/>"), (RACINE, &texte)]),
    )
    .unwrap();
    assert_eq!((lu.sommets.len(), lu.triangles.len()), (4, 2));
    assert_eq!(dimensions(&lu), [2.0, 1.0, 0.0]);
    assert_eq!((lu.format, lu.haut, lu.unite), ("3MF", Haut::Z, Some("mm")));
    // Une unité que rien ne dit ne s'invente pas ; sans `build`, les objets se montrent.
    let lu = lu_de(&objet, "").unwrap();
    assert_eq!((lu.unite, lu.triangles.len()), (None, 2));
}

#[test]
fn troismf_les_transformations_placent() {
    // Un quart de tour (x devient y), dix plus loin en z ; puis l'objet, deux fois.
    let objets = format!(
        "<object id=\"1\">{CARRE}</object><object id=\"2\"><components>\
         <component objectid=\"1\"/>\
         <component objectid=\"1\" transform=\"0 1 0 -1 0 0 0 0 1 0 0 10\"/>\
         </components></object>"
    );
    let seul = lu_de(&objets, "<item objectid=\"2\"/>").unwrap();
    assert_eq!(seul.triangles.len(), 4);
    assert_eq!(dimensions(&seul), [3.0, 2.0, 10.0]);
    let deux = "<item objectid=\"2\"/><item objectid=\"2\" transform=\"3 0 0 0 1 0 0 0 1 0 0 0\"/>";
    let deux = lu_de(&objets, deux).unwrap();
    assert_eq!(deux.triangles.len(), 8);
    assert_eq!(dimensions(&deux), [9.0, 2.0, 10.0]);
}

#[test]
fn troismf_en_plusieurs_parties() {
    // Comme les écrivent les trancheurs d'impression 3D.
    let racine = modele(
        "",
        "<object id=\"8\"><components><component p:path=\"/3D/Objects/piece_1.model\" \
         objectid=\"1\"/></components></object>",
        "<item objectid=\"8\"/>",
    );
    let partie = modele("", &format!("<object id=\"1\">{CARRE}</object>"), "");
    let entrees = [
        (RACINE, racine.as_str()),
        ("3D/Objects/piece_1.model", &partie),
    ];
    assert_eq!(lu("a.3mf", &zip(&entrees)).unwrap().triangles.len(), 2);
    // La partie manque.
    assert_eq!(echec("a.3mf", &zip(&entrees[..1])), Echec::Illisible);
}

#[test]
fn troismf_des_objets_en_boucle_finissent() {
    let seul = "<object id=\"1\"><components><component objectid=\"1\"/></components></object>";
    let item = "<item objectid=\"1\"/>";
    assert_eq!(lu_de(seul, item).err(), Some(Echec::Illisible));
    // Chaque étage double le précédent, sans aucun sommet.
    let etages: String = (2..=30)
        .map(|i| {
            let dessous = format!("<component objectid=\"{}\"/>", i - 1);
            format!("<object id=\"{i}\"><components>{dessous}{dessous}</components></object>")
        })
        .collect();
    let objets = format!("<object id=\"1\"><mesh/></object>{etages}");
    let item = "<item objectid=\"30\"/>";
    assert_eq!(lu_de(&objets, item).err(), Some(Echec::TropGros));
}

#[test]
fn troismf_abime_dit_illisible() {
    let objet = format!("<object id=\"1\">{CARRE}</object>");
    let entier = modele("", &objet, "<item objectid=\"1\"/>");
    for coupe in [10, 200, entier.len() - 9] {
        let zip = zip(&[(RACINE, &entier[..coupe])]);
        assert_eq!(echec("a.3mf", &zip), Echec::Illisible, "{coupe}");
    }
    assert_eq!(echec("a.3mf", &zip(&[("a.txt", "a")])), Echec::Illisible);
    assert_eq!(echec("a.3mf", b"PK pas un zip"), Echec::Illisible);
    // Une entité qui grossirait (« billion laughs ») demande une DTD : refusée.
    let dtd = entier.replace("<!-- un > et un \" -->", "<!DOCTYPE a [<!ENTITY b \"c\">]>");
    let dtd = zip(&[(RACINE, &dtd)]);
    assert_eq!(echec("a.3mf", &dtd), Echec::Illisible);
    // Un indice hors bornes ne se dessine pas, un objet absent non plus.
    let hors = entier.replace("v3=\"3\"", "v3=\"4\"");
    let hors = lu("a.3mf", &zip(&[(RACINE, &hors)])).unwrap();
    assert_eq!(hors.triangles.len(), 1);
    assert_eq!(
        lu_de(&objet, "<item objectid=\"9\"/>").err(),
        Some(Echec::Illisible)
    );
}

#[test]
fn troismf_ne_decompresse_pas_sans_fin() {
    let objet = format!("<object id=\"1\">{CARRE}</object>");
    let blancs = " ".repeat(100_000);
    let texte = modele("", &format!("{blancs}{objet}"), "<item objectid=\"1\"/>");
    let octets = zip(&[(RACINE, &texte)]);
    assert!(octets.len() < 2_000, "il se compresse");
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("a.3mf");
    std::fs::write(&chemin, octets).unwrap();
    let jeton = jeton();
    let lire = |borne| lire_borne(Source::ouvrir(&chemin, &jeton).unwrap(), &jeton, borne);
    assert_eq!(lire(50_000).err(), Some(Echec::TropGros));
    assert!(lire(200_000).is_ok());
}

#[test]
fn une_balise_sans_fin_s_arrete() {
    // Hors d'une valeur, rien ne se passe sans être gardé.
    let texte = format!("<model {}", "x".repeat(1 << 20));
    assert_eq!(echec("a.3mf", &zip(&[(RACINE, &texte)])), Echec::TropGros);
    let texte = format!("<model a=\"{}", "x".repeat(1 << 20));
    assert_eq!(echec("a.3mf", &zip(&[(RACINE, &texte)])), Echec::Illisible);
}

#[test]
fn troismf_peint_se_lit() {
    // La peinture d'un triangle, telle que l'écrivent les trancheurs, avant et après ses sommets.
    let peinture = "4C>8".repeat(50_000);
    let carre = CARRE
        .replace("v3=\"2\"", &format!("v3=\"2\" paint_color=\"{peinture}\""))
        .replace(
            "<triangle v1=\"0\" v2=\"2\"",
            &format!("<triangle slic3rpe:mmu_segmentation='{peinture}' v1=\"0\" v2=\"2\""),
        );
    let objet = format!("<!--{peinture}--><object id=\"1\">{carre}</object>");
    let lu = lu_de(&objet, "<item objectid=\"1\"/>").unwrap();
    assert_eq!(lu.triangles, [[0, 1, 2], [0, 2, 3]]);
}

#[test]
fn un_commentaire_finit_ou_il_finit() {
    // Sa fin tombe à chaque place autour de la taille d'une lecture ; il cache un objet.
    for longueur in (65_520..65_550).chain([0, 1, 2]) {
        let cache = format!("<!--{}<object id=\"1\">--><!---->", " ".repeat(longueur));
        let objets = format!("{cache}<object id=\"1\">{CARRE}</object>");
        let lu = lu_de(&objets, "<item objectid=\"1\"/>").unwrap();
        assert_eq!(lu.triangles.len(), 2, "{longueur}");
    }
}

#[test]
fn troismf_sans_build_ne_montre_que_les_pieces() {
    let objet = |id: u32, genre: &str| format!("<object id=\"{id}\" {genre}>{CARRE}</object>");
    let objets = [
        objet(1, ""),
        objet(2, "type=\"model\""),
        objet(3, "type=\"surface\""),
        objet(4, "type=\"support\""),
        objet(5, "type=\"solidsupport\""),
        objet(6, "type=\"other\""),
    ]
    .concat();
    assert_eq!(lu_de(&objets, "").unwrap().triangles.len(), 6);
    // Posé, un support se fabrique : il se montre.
    let pose = lu_de(&objets, "<item objectid=\"4\"/>").unwrap();
    assert_eq!(pose.triangles.len(), 2);
}
