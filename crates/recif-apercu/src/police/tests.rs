//! L'échantillon d'une police, dessiné à partir des polices de l'exe et de deux petites polices
//! d'essai (`tests/donnees`).

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::Instant;

use super::*;
use crate::image::tests::mesures::memoire;

/// Une police de l'exe (`app/polices`).
fn police(nom: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/polices")
        .join(nom)
}

fn donnees(nom: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/donnees")
        .join(nom)
}

/// Un jeton que rien ne périme.
fn jeton() -> Jeton {
    Jeton::new(Default::default(), 0)
}

fn dessinee(chemin: &Path, largeur: u32) -> Echantillon {
    dessiner_police(chemin, largeur, 1.0, &jeton()).unwrap()
}

/// Les pixels du masque où il y a de l'encre.
fn encre(masque: &ImageRgba) -> usize {
    masque
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[3] > 0)
        .count()
}

/// Les bandes de lignes de pixels encrées, séparées par du vide : `(haut, bas)`.
fn bandes(masque: &ImageRgba) -> Vec<(usize, usize)> {
    let mut bandes: Vec<(usize, usize)> = Vec::new();
    for (y, ligne) in masque
        .pixels
        .chunks_exact(masque.largeur as usize * 4)
        .enumerate()
    {
        if ligne.iter().all(|&o| o == 0) {
            continue;
        }
        match bandes.last_mut() {
            Some((_, bas)) if *bas + 1 == y => *bas = y,
            _ => bandes.push((y, y)),
        }
    }
    bandes
}

#[test]
fn echantillon_de_kingsrequin() {
    let e = dessinee(&police("KingsRequin-Bold.ttf"), 600);
    assert_eq!(e.masque.largeur, 600);
    assert_eq!(e.masque.pixels.len(), 600 * e.masque.hauteur as usize * 4);
    assert!(encre(&e.masque) > 5_000, "{}", encre(&e.masque));
    assert_eq!(
        (e.famille.as_str(), e.style.as_str()),
        ("KingsRequin", "Bold")
    );
    assert_eq!(e.version.as_deref(), Some("0.103"));
    assert_eq!(e.glyphes, 668);
    // Un masque blanc prémultiplié : la couleur suit la couverture, que Slint teinte.
    assert!(
        e.masque
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| *p == [p[3]; 4])
    );
    // Il y a des bords adoucis, pas seulement du plein et du vide.
    assert!(
        e.masque
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| (1..255).contains(&p[3]))
    );
}

/// Cinq lignes : la phrase de plus en plus petite, puis l'alphabet et les chiffres.
#[test]
fn l_echantillon_a_ses_cinq_lignes() {
    let e = dessinee(&police("CascadiaMono.ttf"), 600);
    let hauteurs: Vec<usize> = bandes(&e.masque).iter().map(|(h, b)| b - h + 1).collect();
    assert_eq!(hauteurs.len(), 5, "{hauteurs:?}");
    assert!(hauteurs[..4].is_sorted_by(|a, b| a > b), "{hauteurs:?}");
}

/// Une ligne trop longue s'arrête après un mot entier, le dernier qui tient ; une police de
/// symboles, après un glyphe entier (R413).
#[test]
fn une_ligne_trop_longue_s_arrete_apres_un_mot() {
    // Les colonnes encrées de la première ligne.
    let colonnes = |masque: &ImageRgba| -> Vec<bool> {
        let (haut, bas) = bandes(masque)[0];
        let largeur = masque.largeur as usize;
        let encree = |x| (haut..=bas).any(|y| masque.pixels[(y * largeur + x) * 4 + 3] > 0);
        (0..largeur).map(encree).collect()
    };
    let fin = |colonnes: &[bool]| colonnes.iter().rposition(|&e| e).unwrap() + 1;
    // Pas KingsRequin : la queue de son « j » passe sous le blanc qui le précède.
    let mots = police("CascadiaMono.ttf");
    let entiere = colonnes(&dessinee(&mots, 950).masque);
    for largeur in (200..700).step_by(19) {
        let coupee = colonnes(&dessinee(&mots, largeur).masque);
        let fin = fin(&coupee);
        assert_eq!(coupee[..fin], entiere[..fin], "à {largeur}");
        // Un blanc suit : aucune lettre n'est tranchée.
        assert!(entiere[fin..fin + 10].iter().all(|&e| !e), "à {largeur}");
    }
    // Sans mots, la fin ne suit pas la largeur : elle avance glyphe par glyphe.
    let fins: std::collections::HashSet<usize> = (200..300)
        .map(|largeur| {
            fin(&colonnes(
                &dessinee(&donnees("symboles.ttf"), largeur).masque,
            ))
        })
        .collect();
    assert!((2..=10).contains(&fins.len()), "{fins:?}");
}

/// « Version 5.72 » se montre « 5.72 » : la fiche dit déjà « Version ».
#[test]
fn la_version_ne_repete_pas_son_libelle() {
    for (brute, montree) in [
        ("Version 5.72", Some("5.72")),
        ("VERSION 1.0;signature", Some("1.0")),
        ("version: 2", Some("2")),
        ("Version1.5", Some("1.5")),
        ("3.1 beta", Some("3.1 beta")),
        ("Versionnée 2", Some("Versionnée 2")),
        ("Version ", None),
    ] {
        assert_eq!(version_courte(brute).as_deref(), montree, "{brute}");
    }
}

#[test]
fn une_police_annulee_ne_se_lit_pas() {
    let perime = Jeton::new(Arc::new(AtomicU64::new(2)), 1);
    let lue = dessiner_police(&police("KingsRequin-Bold.ttf"), 600, 1.0, &perime);
    assert_eq!(lue, Err(Echec::Annule));
}

/// À une échelle de 1,5, les mêmes points logiques font 1,5 fois plus de pixels ; une place plus
/// large que la phrase à 40 px (la vue en grand) agrandit l'échantillon.
#[test]
fn l_echantillon_suit_l_echelle_et_la_place() {
    let chemin = police("KingsRequin-Bold.ttf");
    let un = dessinee(&chemin, 600).masque;
    let gros = dessiner_police(&chemin, 900, 1.5, &jeton()).unwrap().masque;
    assert_eq!(gros.largeur, 900);
    let rapport = f64::from(gros.hauteur) / f64::from(un.hauteur);
    assert!((1.45..1.55).contains(&rapport), "{rapport}");
    let etroit = dessinee(&chemin, 300).masque;
    assert_eq!((etroit.largeur, etroit.hauteur), (300, un.hauteur));
    let grand = dessinee(&chemin, 1_900).masque;
    assert!(
        grand.hauteur * 2 > un.hauteur * 3,
        "{} {}",
        grand.hauteur,
        un.hauteur
    );
}

#[test]
fn police_invalide_dit_illisible() {
    let dossier = tempfile::tempdir().unwrap();
    let lue = |nom: &str, octets: &[u8]| {
        let chemin = dossier.path().join(nom);
        fs::write(&chemin, octets).unwrap();
        dessiner_police(&chemin, 600, 1.0, &jeton()).map(|e| e.glyphes)
    };
    assert_eq!(lue("x.ttf", &[0; 1024]), Err(Echec::Illisible));
    assert_eq!(lue("vide.ttf", b""), Err(Echec::Vide));
    // Une police coupée net au milieu ne fait pas tomber le lecteur.
    let entiere = fs::read(police("KingsRequin-Bold.ttf")).unwrap();
    assert!(lue("coupee.ttf", &entiere[..200]).is_err());
    // Le Web compresse les siennes : la fiche (R282).
    assert_eq!(
        lue("x.woff", b"wOFF\0\x01\0\0rien"),
        Err(Echec::SansLecteur)
    );
    assert_eq!(
        lue("x.woff2", b"wOF2\0\x01\0\0rien"),
        Err(Echec::SansLecteur)
    );
}

/// Un `.ttc` montre sa première police.
#[test]
fn une_collection_montre_sa_premiere_police() {
    // L'en-tête de la collection, puis la police entière, ses tables décalées d'autant.
    let mut police = fs::read(police("KingsRequin-Bold.ttf")).unwrap();
    let decalage = 16_u32;
    let tables = u16::from_be_bytes([police[4], police[5]]) as usize;
    for i in 0..tables {
        let place = 12 + i * 16 + 8;
        let ancien = u32::from_be_bytes(police[place..place + 4].try_into().unwrap());
        police[place..place + 4].copy_from_slice(&(ancien + decalage).to_be_bytes());
    }
    let entete = [
        b"ttcf\0\x01\0\0\0\0\0\x01".as_slice(),
        &decalage.to_be_bytes(),
    ]
    .concat();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("a.ttc");
    fs::write(&chemin, [entete, police].concat()).unwrap();
    let e = dessinee(&chemin, 600);
    assert_eq!(e.famille, "KingsRequin");
    assert_eq!(
        e.masque,
        dessinee(&self::police("KingsRequin-Bold.ttf"), 600).masque
    );
}

/// Les contours cubiques d'un `.otf` (CFF) se dessinent comme les autres.
#[test]
fn une_police_cff_se_dessine() {
    let e = dessinee(&donnees("cff.otf"), 600);
    assert_eq!(
        (e.famille.as_str(), e.style.as_str()),
        ("Essai CFF", "Regular")
    );
    assert_eq!(e.version, None);
    // Les mêmes dessins que KingsRequin, à l'arrondi des contours près : quatre lignes, la
    // dernière n'ayant que les lettres qu'elle connaît.
    assert!(encre(&e.masque) > 5_000, "{}", encre(&e.masque));
}

/// Une police sans lettres latines montre des glyphes qu'elle a, pas des carrés vides.
#[test]
fn une_police_de_symboles_montre_ses_glyphes() {
    let e = dessinee(&donnees("symboles.ttf"), 600);
    assert_eq!(e.famille, "Essai Symboles");
    assert!(encre(&e.masque) > 5_000, "{}", encre(&e.masque));
    // Des glyphes différents, pas le même répété : les colonnes de la première ligne varient.
    let (haut, bas) = bandes(&e.masque)[0];
    let profil = |x: usize| {
        (haut..=bas)
            .filter(|y| e.masque.pixels[(y * 600 + x) * 4 + 3] > 0)
            .count()
    };
    let profils: std::collections::HashSet<usize> = (0..600).map(profil).collect();
    assert!(profils.len() > 10, "{profils:?}");
}

/// Un signe que la police n'a pas se saute : pas de carré vide au milieu de la phrase.
#[test]
fn un_signe_absent_ne_se_dessine_pas() {
    let octets = fs::read(donnees("cff.otf")).unwrap();
    let police = FontRef::try_from_slice(&octets).unwrap();
    assert_eq!(
        glyphes_du_texte(&police, "Po#€"),
        glyphes_du_texte(&police, "Po")
    );
    assert_eq!(glyphes_du_texte(&police, "P o").len(), 3);
}

/// Les mesures d'une vraie police (temps, mémoire), à la main et en release :
/// `RECIF_POLICE=chemin;chemin cargo test -p recif-apercu --release -- --ignored mesurer_une_police --nocapture`.
#[test]
#[ignore = "mesure à la main, sur les polices de RECIF_POLICE"]
fn mesurer_une_police() {
    let chemins = std::env::var_os("RECIF_POLICE").expect("RECIF_POLICE");
    for chemin in std::env::split_paths(&chemins) {
        let debut = Instant::now();
        let lue = dessiner_police(&chemin, 1_900, 1.0, &jeton());
        let duree = debut.elapsed();
        let bilan = lue.as_ref().map(|e| {
            let taille = (e.masque.largeur, e.masque.hauteur);
            (
                &e.famille,
                &e.style,
                &e.version,
                e.glyphes,
                taille,
                encre(&e.masque),
            )
        });
        println!(
            "{} : {bilan:?} en {duree:.0?}, pointe {} Mo",
            chemin.file_name().unwrap().display(),
            memoire().1
        );
        // L'image, pour la regarder : à côté, dans le dossier donné.
        if let (Ok(e), Some(sortie)) = (&lue, std::env::var_os("RECIF_SORTIE")) {
            let nom = chemin.file_stem().unwrap().display().to_string() + ".png";
            let fichier = fs::File::create(PathBuf::from(sortie).join(nom)).unwrap();
            let mut png = png::Encoder::new(fichier, e.masque.largeur, e.masque.hauteur);
            png.set_color(png::ColorType::Grayscale);
            let gris: Vec<u8> = e
                .masque
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| p[3])
                .collect();
            png.write_header().unwrap().write_image_data(&gris).unwrap();
        }
    }
}
