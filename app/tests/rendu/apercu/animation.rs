//! Un GIF animé et un SVG dans l'aperçu (R267, R268) : l'image montrée suit l'horloge du rendu
//! (R297), la pastille d'une animation trop lourde, et le dessin vectoriel qui remplit le média
//! puis se redessine au zoom.

use super::*;

/// À 1920 × 1030, le média d'un GIF ou d'un SVG, que suivent cinq lignes d'infos (Dimensions
/// et celles de la liste, R350) : de 1391 à 1898, de 101 à 815.
const MEDIA: (u32, u32, u32, u32) = (1391, 1898, 101, 815);

/// Rend, à 1920 × 1030, le GIF animé d'essai (160 × 120, douze images de 80 ms) choisi, puis
/// `gestes`.
fn rendre_la_bille(essai: &Essai, nom: &str, gestes: &str) -> Rendu {
    rendre_le_media(essai, nom, (1920, 1030), ("bille.gif", "anime.gif"), gestes)
}

/// Les pixels du média.
fn media(image: &Image) -> Vec<u8> {
    let (gauche, droite, haut, bas) = MEDIA;
    image.zone(haut, bas, gauche, droite)
}

#[test]
fn gif_anime_avance_avec_l_horloge() {
    // Reçu à 0, le GIF en est à 1 000 ms quand l'image est dessinée (la seconde des animations) :
    // 40 ms dans sa première image. 80 ms de plus, l'image suivante ; 960, un tour de plus, la
    // même. Chaque rendu ne le lit qu'une fois (un essai chacun : le journal s'y cumule).
    let essais = [(); 3].map(|()| Essai::avec_apercu());
    let rendus = [
        rendre_la_bille(&essais[0], "gif", ""),
        rendre_la_bille(&essais[1], "gif-80", ", { attendre = 80 }"),
        rendre_la_bille(&essais[2], "gif-960", ", { attendre = 960 }"),
    ];
    for rendu in &rendus {
        let lectures = rendu
            .journal
            .matches("aperçu : animation « bille.gif » lue en ")
            .count();
        assert_eq!(lectures, 1, "{}", rendu.journal);
        assert!(alertes(&rendu.journal).is_empty(), "{}", rendu.journal);
    }
    let [sans, apres_80, apres_960] = rendus.map(|r| media(&Image::lire(&r.image)));
    assert!(sans.iter().any(|&o| o > 0x40), "le GIF est dessiné");
    assert!(sans != apres_80, "80 ms plus tard, l'image suivante");
    assert!(sans == apres_960, "un tour plus tard, la même image");
}

/// Écrit dans `dossier` un GIF de `toile` pixels à `nombre` images de 80 ms : sa première orange, pleine,
/// puis un pixel chacune, en (10, 10), bleu aux rangs impairs. Les codes LZW y sont tous littéraux, sur 8 bits (un code d'effacement
/// tous les cent), pour s'écrire sans compresseur.
pub(super) fn gif_qui_clignote(dossier: &Path, toile: (u16, u16), nombre: usize) -> PathBuf {
    let mut octets = b"GIF89a".to_vec();
    octets.extend_from_slice(&toile.0.to_le_bytes());
    octets.extend_from_slice(&toile.1.to_le_bytes());
    octets.extend_from_slice(&[0x80, 0, 0]);
    octets.extend_from_slice(&[0x28, 0x50, 0xDC, 0xFF, 0xB0, 0x20]);
    for rang in 0..nombre {
        let (coin, (largeur, hauteur)) = if rang == 0 { (0, toile) } else { (10, (1, 1)) };
        octets.extend_from_slice(&[0x21, 0xF9, 4, 0, 8, 0, 0, 0, 0x2C, coin, 0, coin, 0]);
        octets.extend_from_slice(&largeur.to_le_bytes());
        octets.extend_from_slice(&hauteur.to_le_bytes());
        octets.extend_from_slice(&[0, 7]);
        let pixels = usize::from(largeur) * usize::from(hauteur);
        let couleur = u8::from(rang % 2 == 0);
        let mut codes = Vec::new();
        for debut in (0..pixels).step_by(100) {
            codes.push(0x80);
            codes.extend(std::iter::repeat_n(couleur, (pixels - debut).min(100)));
        }
        codes.push(0x81);
        for bloc in codes.chunks(255) {
            octets.push(bloc.len() as u8);
            octets.extend_from_slice(bloc);
        }
        octets.push(0);
    }
    octets.push(0x3B);
    let chemin = dossier.join("couleur.gif");
    std::fs::write(&chemin, octets).unwrap();
    chemin
}

/// Le pixel de la pastille d'une animation, à `dx` pixels du bord gauche du média.
fn pastille(image: &Image, dx: u32) -> u32 {
    let (gauche, _, _, bas) = MEDIA;
    image.pixel(gauche + dx, bas - 21)
}

#[test]
fn gif_lourd_bouge_sans_pastille() {
    // À sa taille, 2 000 × 75 Kio dépassent le budget des animations (128 Mio) : au fil de l'eau, une image
    // de plus à chaque échéance. La seconde des animations en fait une, au point bleu ; 80 ms avant elle, une
    // autre, orange.
    let rendu = |nom: &str, gestes: &str| {
        let essai = Essai::avec_apercu();
        let lourd = gif_qui_clignote(essai.dossier.path(), (160, 120), 2000);
        let source = lourd.display().to_string();
        let rendu = rendre_le_media(&essai, nom, (1920, 1030), ("lourd.gif", &source), gestes);
        assert!(alertes(&rendu.journal).is_empty(), "{}", rendu.journal);
        Image::lire(&rendu.image)
    };
    let une = rendu("gif-lourd", "");
    let deux = rendu("gif-lourd-80", ", { attendre = 80 }");
    let bleus = |image: &Image| {
        let (gauche, droite, haut, bas) = MEDIA;
        (haut..bas)
            .flat_map(|y| (gauche..droite).map(move |x| (x, y)))
            .filter(|&(x, y)| image.pixel(x, y) == 0x2850DC)
            .count()
    };
    assert_eq!((bleus(&une), bleus(&deux)), (1, 0));
    for image in [une, deux] {
        assert_eq!(image.pixel(1644, 458), 0xFFB020, "au milieu du média");
        assert_eq!(pastille(&image, 17), ECRAN_SOMBRE, "rien à dire");
    }
}

#[test]
fn animation_trop_lourde_le_dit_en_bas_a_gauche() {
    // Sur 4 100 × 4 100 (67 Mo), une première image à remettre ensuite à ce qui était dessous : l'image et sa
    // sauvegarde passent la garde (128 Mio), seule la première se montre. Ses données s'arrêtent à sa première
    // ligne : le fichier est minuscule.
    let essai = Essai::avec_apercu();
    let mut octets = std::fs::read(gif_qui_clignote(essai.dossier.path(), (1, 1), 2)).unwrap();
    let toile = 4100u16.to_le_bytes();
    let premiere = octets.iter().position(|&o| o == 0x2C).unwrap();
    // L'écran logique, la place de la première image, puis sa disposition (3, « précédente »).
    for debut in [6, 8, premiere + 5, premiere + 7] {
        octets[debut..debut + 2].copy_from_slice(&toile);
    }
    octets[premiere - 5] = 3 << 2;
    let lourd = essai.dossier.path().join("precedente.gif");
    std::fs::write(&lourd, octets).unwrap();
    let rendu = rendre_le_media(
        &essai,
        "gif-trop-lourd",
        (1920, 1030),
        ("lourd.gif", &lourd.display().to_string()),
        "",
    );
    let image = Image::lire(&rendu.image);
    // La pastille : son trait à 12 px du bord gauche du média, son fond juste après.
    assert_eq!(pastille(&image, 12), TRAIT_NET_SOMBRE, "son trait");
    assert_eq!(pastille(&image, 17), BOITIER_SOMBRE, "son fond");
}

#[test]
fn svg_remplit_le_media_et_se_redessine_au_zoom() {
    // 320 × 120 unités : dessiné à la largeur du média (507 × 190), centré, nettement au-delà
    // de sa taille, et lu une seule fois ; un cran de molette le fait redessiner, région par
    // région, sans le relire entier (un essai par rendu : le journal s'y cumule).
    let [essai, essai_zoome] = [(); 2].map(|()| Essai::avec_apercu());
    let lectures = |journal: &str| {
        journal
            .matches("aperçu : dessin vectoriel « logo.svg » lu en ")
            .count()
    };
    let rendu = rendre_le_media(&essai, "svg", (1920, 1030), ("logo.svg", "logo.svg"), "");
    assert_eq!(lectures(&rendu.journal), 1, "{}", rendu.journal);
    assert!(alertes(&rendu.journal).is_empty(), "{}", rendu.journal);
    let image = Image::lire(&rendu.image);
    let (gauche, droite, haut, bas) = MEDIA;
    let ligne = |y: u32| (gauche..droite).any(|x| image.pixel(x, y) != ECRAN_SOMBRE);
    let colonne = |x: u32| (haut..bas).any(|y| image.pixel(x, y) != ECRAN_SOMBRE);
    let (premiere, derniere) = (
        (haut..bas).find(|&y| ligne(y)).unwrap(),
        (haut..bas).rfind(|&y| ligne(y)).unwrap(),
    );
    assert!(
        colonne(gauche) && colonne(droite - 1),
        "toute la largeur du média"
    );
    assert!(
        (derniere + 1 - premiere).abs_diff(190) <= 2 && premiere.abs_diff(363) <= 2,
        "de {premiere} à {derniere}"
    );
    let zoome = rendre_le_media(
        &essai_zoome,
        "svg-zoom",
        (1920, 1030),
        ("logo.svg", "logo.svg"),
        ", { molette = [1644.0, 458.0, 60.0] }",
    );
    assert_eq!(lectures(&zoome.journal), 1, "{}", zoome.journal);
    assert!(
        zoome
            .journal
            .contains("aperçu : région du dessin « logo.svg » lue en "),
        "{}",
        zoome.journal
    );
    assert!(alertes(&zoome.journal).is_empty(), "{}", zoome.journal);
}
