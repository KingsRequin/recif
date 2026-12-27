//! Les essais du lecteur des SVG : des SVG écrits par l'essai dans un dossier temporaire, et le
//! logo des rendus (`outils/rendus/medias/logo.svg`).

use std::fs;
use std::io::Write;

mod lourds;
mod mesures;

use super::*;
use crate::image::tests::fabriques::{media, png};

/// Un jeton que rien ne périme.
fn jeton() -> Jeton {
    Jeton::new(Default::default(), 0)
}

fn pixel(image: &ImageRgba, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * image.largeur + x) * 4) as usize;
    image.pixels[i..i + 4].try_into().unwrap()
}

fn proche(a: [u8; 4], b: [u8; 4], ecart: u8) -> bool {
    a.iter().zip(b).all(|(&x, y)| x.abs_diff(y) <= ecart)
}

const ROUGE: [u8; 4] = [255, 0, 0, 255];
const BLEU: [u8; 4] = [0, 0, 255, 255];

/// Un SVG de 100 × 50 (son seul `viewBox`) : la moitié gauche rouge, la droite bleue.
const DEUX_MOITIES: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 50">
  <rect x="0" y="0" width="50" height="50" fill="#FF0000"/>
  <rect x="50" y="0" width="50" height="50" fill="#0000FF"/>
</svg>"##;

/// Écrit `contenu` dans `nom`, dans `dossier`.
fn ecrire(dossier: &Path, nom: &str, contenu: impl AsRef<[u8]>) -> std::path::PathBuf {
    let chemin = dossier.join(nom);
    fs::write(&chemin, contenu).unwrap();
    chemin
}

/// `octets` compressés en gzip.
fn gzip(octets: &[u8]) -> Vec<u8> {
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(octets).unwrap();
    gz.finish().unwrap()
}

/// Un dessin de 100 × 50 dont seize groupes translucides s'emboîtent : un calque de la taille de
/// l'image chacun.
fn calques_emboites() -> String {
    let (debut, fin) = ("<g opacity=\"0.9\">".repeat(16), "</g>".repeat(16));
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 50\">{debut}\
         <rect width=\"100\" height=\"50\" fill=\"#FF0000\"/>\
         <rect width=\"50\" height=\"50\" fill=\"#0000FF\"/>{fin}</svg>"
    )
}

#[test]
fn svg_trop_lourd_en_grand_se_reduit_jusqu_au_cadre_du_panneau() {
    // 3 712 × 1 856 : 27,6 Mo par calque, 17 images en tout, bien au-delà de la garde (134 Mo).
    let dossier = tempfile::tempdir().unwrap();
    let chemin = ecrire(dossier.path(), "calques.svg", calques_emboites());
    let grand = (3712, 2104);
    assert!(matches!(
        dessiner_svg(&chemin, grand, &jeton()),
        Err(Echec::TropGros)
    ));
    let cadre = |au_moins| CadreDeLecture {
        voulu: grand,
        au_moins,
    };
    // En grand, il se dessine plus petit, jamais au-dessous du panneau ; sans place pour le
    // panneau, de même.
    for au_moins in [(507, 714), (0, 0)] {
        let lue = dessiner_svg(&chemin, cadre(au_moins), &jeton()).expect("dessiné");
        let (l, h) = (lue.image.largeur, lue.image.hauteur);
        assert!(
            (1000..3712).contains(&l) && l.abs_diff(2 * h) <= 1,
            "{l} × {h}"
        );
        assert_eq!(lue.taille_reelle, (100, 50));
    }
    // Un panneau où il ne tiendrait pas non plus : trop gros.
    assert!(matches!(
        dessiner_svg(&chemin, cadre((3000, 3000)), &jeton()),
        Err(Echec::TropGros)
    ));
}

#[test]
fn svg_dessine_a_la_taille_du_cadre() {
    let dossier = tempfile::tempdir().unwrap();
    let chemin = ecrire(dossier.path(), "moities.svg", DEUX_MOITIES);
    let lue = dessiner_svg(&chemin, (400, 400), &jeton()).expect("lu");
    // Agrandi à la largeur du cadre, net : il se redessine à cette taille.
    assert_eq!(lue.taille_reelle, (100, 50));
    assert_eq!((lue.image.largeur, lue.image.hauteur), (400, 200));
    assert!(proche(pixel(&lue.image, 10, 100), ROUGE, 2));
    assert!(proche(pixel(&lue.image, 390, 100), BLEU, 2));
    // Le bord des moitiés tombe pile entre les pixels 199 et 200.
    assert!(proche(pixel(&lue.image, 199, 100), ROUGE, 2));
    assert!(proche(pixel(&lue.image, 200, 100), BLEU, 2));
    // Réduit dans un petit cadre.
    let lue = dessiner_svg(&chemin, (40, 40), &jeton()).expect("lu");
    assert_eq!((lue.image.largeur, lue.image.hauteur), (40, 20));
    // `width` et `height` donnent la taille nominale, le `viewBox` ce qui s'y dessine.
    let chemin = ecrire(
        dossier.path(),
        "nominal.svg",
        DEUX_MOITIES.replace("viewBox=", r#"width="300" height="150" viewBox="#),
    );
    let lue = dessiner_svg(&chemin, (600, 600), &jeton()).expect("lu");
    assert_eq!(lue.taille_reelle, (300, 150));
    assert_eq!((lue.image.largeur, lue.image.hauteur), (600, 300));
    // Un SVGZ se lit comme le SVG qu'il contient.
    let chemin = ecrire(
        dossier.path(),
        "moities.svgz",
        gzip(DEUX_MOITIES.as_bytes()),
    );
    let lue = dessiner_svg(&chemin, (400, 400), &jeton()).expect("lu");
    assert_eq!((lue.image.largeur, lue.image.hauteur), (400, 200));
    // Un jeton périmé ne dessine rien.
    let perime = Jeton::new(Default::default(), 1);
    assert!(matches!(
        dessiner_svg(&chemin, (400, 400), &perime),
        Err(Echec::Annule)
    ));
}

#[test]
fn svg_d_illustrator_lu_avec_ses_entites() {
    // Illustrator déclare ses espaces de noms en entités, que ses attributs renvoient, et ses
    // styles aussi (« attributs de style, renvois d'entités ») : leurs valeurs n'ont ni
    // balisage ni renvoi, leur développement est minuscule, le dessin se lit.
    let dossier = tempfile::tempdir().unwrap();
    let illustrator = DEUX_MOITIES
        .replace(
            r#"<svg xmlns="http://www.w3.org/2000/svg""#,
            r#"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd" [
	<!ENTITY ns_extend "http://ns.adobe.com/Extensibility/1.0/">
	<!ENTITY ns_ai "http://ns.adobe.com/AdobeIllustrator/10.0/">
	<!ENTITY ns_graphs "http://ns.adobe.com/Graphs/1.0/">
	<!ENTITY ns_vars "http://ns.adobe.com/Variables/1.0/">
	<!ENTITY st0 "fill:#FF0000;">
	<!ENTITY st1 "fill:#0000FF;">
]>
<svg xmlns:x="&ns_extend;" xmlns:i="&ns_ai;" xmlns:graph="&ns_graphs;" xmlns="http://www.w3.org/2000/svg""#,
        )
        .replace(r##"fill="#FF0000""##, r#"style="&st0;""#)
        .replace(r##"fill="#0000FF""##, r#"style="&st1;""#);
    let chemin = ecrire(dossier.path(), "illustrator.svg", illustrator);
    let lue = dessiner_svg(&chemin, (100, 50), &jeton()).expect("lu");
    assert!(proche(pixel(&lue.image, 10, 25), ROUGE, 2));
    assert!(proche(pixel(&lue.image, 90, 25), BLEU, 2));
}

#[test]
fn svg_texte_dessine_avec_les_polices_chargees() {
    let dossier = tempfile::tempdir().unwrap();
    // Un texte blanc sur fond transparent : sans police, rien ne se dessinerait.
    let texte = |famille: &str| {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="60">
  <text x="10" y="45" font-family="{famille}" font-size="40" fill="#FFFFFF">Récif</text>
</svg>"##
        )
    };
    let [segoe, kingsrequin, absente] =
        ["Segoe UI", "KingsRequin", "Une police absente"].map(|famille| {
            let chemin = ecrire(dossier.path(), "texte.svg", texte(famille));
            let lue = dessiner_svg(&chemin, (200, 60), &jeton()).expect("lu");
            let encre = lue
                .image
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[3] > 128)
                .count();
            // Les cinq lettres de 40 px couvrent bien plus que 300 pixels de la boîte du texte.
            assert!(encre > 300, "{famille} : {encre} pixels d'encre");
            lue.image.pixels
        });
    // KingsRequin est bien la sienne ; une police absente prend Segoe UI.
    assert!(kingsrequin != segoe, "KingsRequin dessinée en Segoe UI");
    assert!(absente == segoe, "la police absente n'est pas Segoe UI");
    // Le logo des rendus : son texte en Segoe UI gras est dessiné à droite du disque.
    let lue = dessiner_svg(&media("logo.svg"), (320, 120), &jeton()).expect("lu");
    let clair = |x: u32, y: u32| pixel(&lue.image, x, y)[0] > 150;
    let dans_le_texte = (112..300)
        .flat_map(|x| (40..80).map(move |y| (x, y)))
        .filter(|&(x, y)| clair(x, y))
        .count();
    assert!(dans_le_texte > 300, "{dans_le_texte}");
}

#[test]
fn svg_invalide_dit_illisible() {
    let dossier = tempfile::tempdir().unwrap();
    let chemin = ecrire(dossier.path(), "x.svg", "<svg");
    assert!(matches!(
        dessiner_svg(&chemin, (400, 400), &jeton()),
        Err(Echec::Illisible)
    ));
    // Un gzip abîmé, un fichier vide, un fichier absent.
    let chemin = ecrire(dossier.path(), "x.svgz", [0x1F, 0x8B, 8, 0, 1, 2, 3]);
    assert!(matches!(
        dessiner_svg(&chemin, (400, 400), &jeton()),
        Err(Echec::Illisible)
    ));
    let chemin = ecrire(dossier.path(), "vide.svg", "");
    assert!(matches!(
        dessiner_svg(&chemin, (400, 400), &jeton()),
        Err(Echec::Illisible)
    ));
    let absent = dossier.path().join("absent.svg");
    assert!(matches!(
        dessiner_svg(&absent, (400, 400), &jeton()),
        Err(Echec::Illisible)
    ));
}

#[test]
fn zoom_d_un_svg_redessine_par_resvg() {
    let dossier = tempfile::tempdir().unwrap();
    let chemin = ecrire(dossier.path(), "moities.svg", DEUX_MOITIES);
    let region = Region {
        x: 50,
        y: 0,
        largeur: 25,
        hauteur: 25,
    };
    let image = dessiner_region(&chemin, region, (200, 200), &jeton()).expect("région");
    assert_eq!((image.largeur, image.hauteur), (200, 200));
    assert!(
        image
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|&p| proche(p, BLEU, 2))
    );
    // À cheval sur les deux moitiés : rouge à gauche, bleu à droite, le bord au milieu.
    let region = Region {
        x: 40,
        y: 10,
        largeur: 20,
        hauteur: 20,
    };
    let image = dessiner_region(&chemin, region, (200, 200), &jeton()).expect("région");
    assert!(proche(pixel(&image, 99, 100), ROUGE, 2));
    assert!(proche(pixel(&image, 100, 100), BLEU, 2));
}

#[test]
fn svg_trop_gros_jamais_lu_en_entier() {
    let dossier = tempfile::tempdir().unwrap();
    // Plus de 16 Mo, en clair puis en SVGZ de quelques Ko.
    let gros = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\">{}</svg>",
        " ".repeat(SVG_AU_PLUS as usize)
    );
    let chemin = ecrire(dossier.path(), "gros.svg", &gros);
    assert!(matches!(
        dessiner_svg(&chemin, (100, 100), &jeton()),
        Err(Echec::TropGros)
    ));
    let bombe = gzip(gros.as_bytes());
    assert!(bombe.len() < 100_000);
    let chemin = ecrire(dossier.path(), "bombe.svgz", bombe);
    assert!(matches!(
        dessiner_svg(&chemin, (100, 100), &jeton()),
        Err(Echec::TropGros)
    ));
}

#[test]
fn le_fichier_se_lit_dans_un_tampon_a_sa_taille() {
    // 8 Mio et un octet : un tampon qui double en se remplissant en tiendrait 16, qui vivraient
    // pendant l'analyse et la conversion. Le tampon a la taille du fichier, décompressé ou non.
    let dossier = tempfile::tempdir().unwrap();
    let contenu = vec![b' '; (8 << 20) + 1];
    let octets =
        lire_les_octets(&ecrire(dossier.path(), "huit.svg", &contenu), SVG_AU_PLUS).unwrap();
    assert_eq!(
        (octets.len(), octets.capacity()),
        (contenu.len(), contenu.len())
    );
    let compresse = ecrire(dossier.path(), "huit.svgz", gzip(&contenu));
    let svg = decompresser(
        lire_les_octets(&compresse, SVG_AU_PLUS).unwrap(),
        SVG_AU_PLUS,
    )
    .unwrap();
    assert_eq!((svg.len(), svg.capacity()), (contenu.len(), contenu.len()));
}

#[test]
fn au_dela_de_son_plafond_un_fichier_ne_se_lit_ni_ne_se_decompresse() {
    // Une image liée ne se lit que si elle tient dans ce qui reste de la garde (R375) : au-delà,
    // le fichier n'est pas lu, le SVGZ pas décompressé plus loin.
    let dossier = tempfile::tempdir().unwrap();
    let chemin = ecrire(dossier.path(), "onze.svg", "<svg></svg>");
    assert!(matches!(lire_les_octets(&chemin, 10), Err(Echec::TropGros)));
    assert_eq!(lire_les_octets(&chemin, 11).unwrap().len(), 11);
    let compresse = gzip(&[b' '; 100]);
    assert!(matches!(
        decompresser(compresse.clone(), 99),
        Err(Echec::TropGros)
    ));
    assert_eq!(decompresser(compresse, 100).unwrap().len(), 100);
}

#[test]
fn svg_trop_lourd_a_dessiner_dit_trop_gros() {
    let dossier = tempfile::tempdir().unwrap();
    // Des groupes à demi opaques imbriqués, chacun sur tout le dessin : chacun a son calque,
    // tous vivants ensemble. Trois se dessinent ; quarante passeraient la garde des images.
    let imbriques = |n: usize| {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">{}<rect width="100" height="100" fill="#FF0000"/>{}</svg>"##,
            r#"<g opacity="0.9">"#.repeat(n),
            "</g>".repeat(n)
        )
    };
    let chemin = ecrire(dossier.path(), "trois.svg", imbriques(3));
    let lue = dessiner_svg(&chemin, (1000, 1000), &jeton()).expect("lu");
    assert!(pixel(&lue.image, 500, 500)[0] > 100);
    let chemin = ecrire(dossier.path(), "quarante.svg", imbriques(40));
    assert!(matches!(
        dessiner_svg(&chemin, (1000, 1000), &jeton()),
        Err(Echec::TropGros)
    ));
    // Un motif dont la tuile ferait 100 000 × 100 000 pixels à l'écran.
    let motif = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">
  <defs><pattern id="m" width="10000" height="10000" patternUnits="userSpaceOnUse">
    <rect width="10" height="10" fill="#00FF00"/></pattern></defs>
  <rect width="100" height="100" fill="url(#m)"/>
</svg>"##;
    let chemin = ecrire(dossier.path(), "motif.svg", motif);
    assert!(matches!(
        dessiner_svg(&chemin, (1000, 1000), &jeton()),
        Err(Echec::TropGros)
    ));
    // Zoomé, une région se redessine tant que ses calques restent sous la garde : resvg les
    // dessine sur tout le groupe, jusqu'à 5 × 5 fois la sortie. À 800 %, les trois calques de
    // 4 000 × 4 000 la passeraient.
    let chemin = ecrire(dossier.path(), "trois.svg", imbriques(3));
    let region = |cote| Region {
        x: 25,
        y: 25,
        largeur: cote,
        hauteur: cote,
    };
    assert!(dessiner_region(&chemin, region(50), (400, 400), &jeton()).is_ok());
    assert!(dessiner_region(&chemin, region(100), (800, 800), &jeton()).is_ok());
    assert!(matches!(
        dessiner_region(&chemin, region(10), (800, 800), &jeton()),
        Err(Echec::TropGros)
    ));
}

#[test]
fn image_liee_lue_seulement_dans_le_dossier_du_svg() {
    let dossier = tempfile::tempdir().unwrap();
    let sous = dossier.path().join("sous");
    fs::create_dir(&sous).unwrap();
    png(&dossier.path().join("rouge.png"), 4, 4, |_, _| ROUGE);
    png(&sous.join("rouge.png"), 4, 4, |_, _| ROUGE);
    let avec_l_image = |lien: &str| {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="40" height="40"><image width="40" height="40" xlink:href="{lien}"/></svg>"#
        )
    };
    let dessine = |svg: &Path, lien: &str| {
        let chemin = ecrire(svg, "lien.svg", avec_l_image(lien));
        let lue = dessiner_svg(&chemin, (40, 40), &jeton()).expect("lu");
        proche(pixel(&lue.image, 20, 20), ROUGE, 2)
    };
    // Dans le dossier du SVG, ou en dessous.
    assert!(dessine(dossier.path(), "rouge.png"));
    assert!(dessine(dossier.path(), "sous/rouge.png"));
    assert!(dessine(dossier.path(), "./sous/rouge.png"));
    // Au-dessus, par un chemin absolu, un lecteur ou une adresse : rien.
    assert!(!dessine(&sous, "../rouge.png"));
    let absolu = dossier.path().join("rouge.png");
    assert!(!dessine(&sous, &absolu.to_string_lossy()));
    assert!(!dessine(
        &sous,
        &format!("file:///{}", absolu.to_string_lossy())
    ));
    // Un partage réseau n'est jamais ouvert : le chemin est refusé avant toute lecture.
    let options = Options {
        resources_dir: Some(dossier.path().to_path_buf()),
        ..Options::default()
    };
    for lien in [
        r"\\serveur\partage\x.png",
        "//serveur/partage/x.png",
        r"C:x.png",
        "http://x/y.png",
    ] {
        assert_eq!(liens::dans_le_dossier(lien, &options), None, "{lien}");
    }
    assert_eq!(
        liens::dans_le_dossier("sous/x.png", &options),
        Some(dossier.path().join("sous/x.png"))
    );
}

/// L'ouvrir la téléchargerait (R396).
#[test]
fn image_liee_restee_dans_le_nuage_ne_se_lit_pas() {
    use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_OFFLINE, SetFileAttributesW};
    let dossier = tempfile::tempdir().unwrap();
    let voisine = dossier.path().join("rouge.png");
    png(&voisine, 4, 4, |_, _| ROUGE);
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="40" height="40"><image width="40" height="40" xlink:href="rouge.png"/></svg>"#;
    let chemin = ecrire(dossier.path(), "lien.svg", svg);
    let rouge = || {
        let lue = dessiner_svg(&chemin, (40, 40), &jeton()).expect("le reste du dessin se lit");
        proche(pixel(&lue.image, 20, 20), ROUGE, 2)
    };
    assert!(rouge());
    let nom = windows::core::HSTRING::from(voisine.as_os_str());
    // SAFETY: chemin en UTF-16 terminé, vivant pendant l'appel.
    unsafe { SetFileAttributesW(&nom, FILE_ATTRIBUTE_OFFLINE) }.unwrap();
    assert!(!rouge());
}
