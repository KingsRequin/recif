//! Une image dans l'aperçu (R266) : la photo ajustée au média, ses infos en tête ; le portrait
//! debout (orientation EXIF) ; le zoom à la molette, sa région redécodée et sa pastille
//! (dessin B).

use super::*;

/// À 1920 × 1030, le média d'un fichier qui a `lignes` lignes d'infos : de 1391 à 1898 (507 px)
/// et de 101, sous la tête, à la marge au-dessus de ses infos, le pied commençant à 981 ; une
/// image s'y ajuste pour les neuf lignes de son genre, 507 × 610 (R332), et s'y centre.
const fn media(lignes: u32) -> (u32, u32, u32, u32) {
    let infos = 1 + 2 * 14 + lignes * 19 + (lignes - 1) * 7;
    (1391, 1898, 101, 981 - infos - 14)
}

/// Rend, à 1920 × 1030, le média d'essai `source` nommé `nom`, choisi, puis `gestes`.
fn rendre(essai: &Essai, image: &str, media: (&str, &str), gestes: &str) -> Rendu {
    rendre_le_media(essai, image, (1920, 1030), media, gestes)
}

/// Vrai si `pixel` est à 8 près de `couleur` (`0xRRGGBB`) sur chaque composante.
fn proche(pixel: u32, couleur: u32) -> bool {
    [16, 8, 0]
        .iter()
        .all(|&d| ((pixel >> d) & 0xFF).abs_diff((couleur >> d) & 0xFF) <= 8)
}

/// Le rectangle dessiné dans `media` : sa première et sa dernière colonne, sa première et sa
/// dernière ligne.
fn dessine(image: &Image, media: (u32, u32, u32, u32)) -> (u32, u32, u32, u32) {
    let (gauche, droite, haut, bas) = media;
    let colonne = |x: u32| (haut..bas).any(|y| image.pixel(x, y) != ECRAN_SOMBRE);
    let ligne = |y: u32| (gauche..droite).any(|x| image.pixel(x, y) != ECRAN_SOMBRE);
    (
        (gauche..droite).find(|&x| colonne(x)).unwrap(),
        (gauche..droite).rfind(|&x| colonne(x)).unwrap(),
        (haut..bas).find(|&y| ligne(y)).unwrap(),
        (haut..bas).rfind(|&y| ligne(y)).unwrap(),
    )
}

#[test]
fn une_photo_ajustee_avec_ses_infos() {
    // Huit lignes d'infos : le média va de 101 à 737. 1200 × 800 ajustée à 507 × 338 dans les
    // 507 × 610 de son genre, centrée dans le média, de 250 à 588.
    let essai = Essai::avec_apercu();
    let rendu = rendre(&essai, "photo", ("photo.jpg", "photo.jpg"), "");
    let image = Image::lire(&rendu.image);
    let (gauche, droite, haut, bas) = dessine(&image, media(8));
    assert_eq!((gauche, droite), (1391, 1897), "en largeur");
    assert!(
        haut.abs_diff(250) <= 1 && bas.abs_diff(587) <= 1,
        "de {haut} à {bas}"
    );
    // Lue une seule fois : le cadre est connu avant la lecture, les infos qui arrivent changent
    // le média sans la relancer.
    let lectures = rendu
        .journal
        .matches("aperçu : image « photo.jpg » lue en ")
        .count();
    assert_eq!(lectures, 1, "{}", rendu.journal);
    // Les infos lues en tête (Dimensions, Prise le, Appareil, Prise de vue), puis celles de la
    // liste : huit lignes de texte entre leur trait (751) et celui du pied (981).
    assert_eq!(image.pixel(1600, 751), TRAIT_SOMBRE, "le trait des infos");
    let lignes = bandes(&image, (1394, 1500), (752, 981));
    assert_eq!(lignes.len(), 8, "{lignes:?}");
}

#[test]
fn un_portrait_se_montre_debout() {
    // Stocké 1200 × 800, orientation 6 : vu 800 × 1200, ajusté à 407 × 610. Sans EXIF autre
    // que l'orientation, cinq lignes d'infos : le média va de 101 à 815, la photo s'y centre, de
    // 153 à 763, et les infos suivent sa marge, sans place vide au-dessus d'elles. Ses quarts
    // vus : bleu en haut à gauche, rouge en haut à droite, blanc en bas à gauche, vert en bas à
    // droite (`medias/fabriquer.py`).
    let essai = Essai::avec_apercu();
    let rendu = rendre(
        &essai,
        "portrait",
        ("carte postale.jpg", "portrait.jpg"),
        "",
    );
    let image = Image::lire(&rendu.image);
    let (gauche, droite, haut, bas) = dessine(&image, media(5));
    assert!(
        (droite - gauche).abs_diff(406) <= 2 && haut.abs_diff(153) <= 1 && bas.abs_diff(762) <= 1,
        "de {gauche} à {droite}, de {haut} à {bas}"
    );
    assert_eq!(image.pixel(1600, 829), TRAIT_SOMBRE, "le trait des infos");
    let lignes = bandes(&image, (1394, 1500), (830, 981));
    assert_eq!(lignes.len(), 5, "{lignes:?}");
    assert!(
        lignes[0].0 - 830 < 20,
        "la première ligne sous le trait : {lignes:?}"
    );
    let (x1, x2) = (gauche + 100, droite - 100);
    let (y1, y2) = (haut + 150, bas - 150);
    for ((x, y), couleur, quart) in [
        ((x1, y1), 0x2850DC, "en haut à gauche, bleu"),
        ((x2, y1), 0xDC2828, "en haut à droite, rouge"),
        ((x1, y2), 0xF5F5F5, "en bas à gauche, blanc"),
        ((x2, y2), 0x28B446, "en bas à droite, vert"),
    ] {
        let p = image.pixel(x, y);
        assert!(proche(p, couleur), "{quart} : {p:06X} en ({x}, {y})");
    }
}

#[test]
fn le_zoom_redecode_la_region_et_montre_sa_pastille() {
    // Six crans au milieu de la photo : 1,25⁶ ≈ 3,81 fois l'ajusté, 161 % des pixels réels. La
    // photo couvre tout le média, la région visible est lue aux pixels de l'écran, et la
    // pastille se tient à 12 px du coin bas droit.
    let essai = Essai::avec_apercu();
    let rendu = rendre(
        &essai,
        "zoom",
        ("photo.jpg", "photo.jpg"),
        ", { molette = [1644.0, 406.0, 360.0] }",
    );
    let image = Image::lire(&rendu.image);
    let (_, _, _, bas) = media(8);
    assert_eq!(
        dessine(&image, media(8)),
        (1391, 1897, 101, bas - 1),
        "la photo couvre le média"
    );
    assert!(
        rendu
            .journal
            .contains("aperçu : région de l'image « photo.jpg » lue en "),
        "{}",
        rendu.journal
    );
    // Lisse : la région est agrandie par WIC aux pixels de l'écran (bicubique, R335), et Slint la
    // pose au pixel près. Agrandie par Slint (au plus proche), une colonne sur trois environ du
    // soleil serait la copie de sa voisine ; ici, aucune ou presque.
    let colonne = |x: u32| (430..670).map(|y| image.pixel(x, y)).collect::<Vec<_>>();
    let copies = (1560..1730)
        .filter(|&x| colonne(x) == colonne(x + 1))
        .count();
    assert!(
        copies <= 3,
        "{copies} colonnes du soleil copiées de leur voisine"
    );
    // La pastille : son fond `boitier` dans sa marge droite, son trait à 12 px du bord du média.
    assert_eq!(
        image.pixel(1880, bas - 21),
        BOITIER_SOMBRE,
        "le fond de la pastille"
    );
    assert_eq!(
        image.pixel(1885, bas - 21),
        TRAIT_NET_SOMBRE,
        "le trait de la pastille"
    );
}
