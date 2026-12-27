//! La place de l'aperçu (R263) : à droite ou en bas, le média d'au moins 160 px (R329) et les
//! infos qui gardent leur place (R330), sinon l'aperçu se cache ; à droite, les infos d'une
//! image qui ne tiennent pas défilent (R332).

use super::*;

/// Le dernier pixel dessiné de la ligne `haut..bas`, entre `gauche` et `droite`.
fn fin_de_l_encre(image: &Image, (gauche, droite): (u32, u32), (haut, bas): (u32, u32)) -> u32 {
    (gauche..droite)
        .rev()
        .find(|&x| (haut..bas).any(|y| image.pixel(x, y) != ECRAN_SOMBRE))
        .unwrap_or(gauche)
}

#[test]
fn le_media_garde_160_px_sinon_l_apercu_se_cache() {
    // 1000 × 450 : à droite, 300 px de 692 à 992, la carte de 40 à 442. Le média y a juste
    // 160 px avec quatre lignes d'infos (R329), comme le Rust le compte : sous la tête (son
    // trait à 86) et sa marge, de 101 à 261. Une photo en a huit : le média garde ses 160 px,
    // que la photo ajustée (240 × 160) emplit en hauteur, et ses infos défilent sous leur trait
    // (275) dans les 125 px qui restent avant le pied (401), la première en haut (R332).
    let essai = Essai::avec_apercu();
    let photo = ("photo.jpg", "photo.jpg");
    let juste = Image::lire(&rendre_le_media(&essai, "media-160", (1000, 450), photo, "").image);
    for (y, encre, quoi) in [
        (86, Some(TRAIT_SOMBRE), "le trait de la tête"),
        (100, Some(ECRAN_SOMBRE), "la marge sur le média"),
        (101, None, "le haut de la photo"),
        (260, None, "le bas de la photo"),
        (261, Some(ECRAN_SOMBRE), "la marge sous le média"),
        (274, Some(ECRAN_SOMBRE), "la marge sous le média"),
        (275, Some(TRAIT_SOMBRE), "le trait des infos"),
        (401, Some(TRAIT_SOMBRE), "le trait du pied"),
    ] {
        match encre {
            Some(couleur) => assert_eq!(juste.pixel(842, y), couleur, "{quoi} en {y}"),
            None => assert_ne!(juste.pixel(842, y), ECRAN_SOMBRE, "{quoi} en {y}"),
        }
    }
    // Rien du média ne déborde dans sa marge du bas.
    for y in 261..275 {
        for x in 694..990 {
            assert_eq!(juste.pixel(x, y), ECRAN_SOMBRE, "({x}, {y}) sous le média");
        }
    }
    // Les infos : la première ligne à 14 px sous leur trait (de 290 à 309, son encre dès 295),
    // les suivantes tous les 26 px jusqu'au pied, la cinquième coupée par lui ; rien ne déborde
    // sur le trait du pied.
    let lignes = bandes(&juste, (708, 990), (276, 401));
    assert_eq!(lignes.first().map(|l| l.0), Some(295), "{lignes:?}");
    assert_eq!(lignes.last(), Some(&(399, 401)), "{lignes:?}");
    assert_eq!(lignes.len(), 5, "{lignes:?}");
    assert!((694..990).all(|x| juste.pixel(x, 401) == TRAIT_SOMBRE));
    // Un pixel de moins, ou à 1000 × 400, l'aperçu se cache : sous l'adresse, l'image est celle
    // de l'aperçu fermé.
    let choisi = r#"{ choisir = "notes.txt" }"#;
    for hauteur in [449, 400] {
        let ouvert = image(&essai, &format!("media-{hauteur}"), (1000, hauteur), choisi);
        let ferme = image(
            &Essai::nouveau(),
            &format!("media-{hauteur}-ferme"),
            (1000, hauteur),
            choisi,
        );
        assert!(
            ouvert.bande(SOUS_L_ADRESSE, hauteur) == ferme.bande(SOUS_L_ADRESSE, hauteur),
            "1000 × {hauteur} : l'aperçu prend de la place"
        );
    }
}

#[test]
fn les_infos_d_un_autre_sujet_partent_de_leur_haut() {
    // 1000 × 450, comme ci-dessus : les infos de la photo défilent sous leur trait (275). La
    // molette les fait défiler ; une autre photo choisie, les siennes repartent de leur haut :
    // Dimensions en tête, comme pour une photo choisie sans défiler. Les deux photos sont le
    // même média d'essai : leurs infos ont les mêmes lignes.
    let essai = Essai::avec_apercu();
    let medias = [("photo.jpg", "photo.jpg"), ("plage.jpg", "photo.jpg")];
    let molette = "{ molette = [842.0, 340.0, -120.0] }";
    let rendu = |nom: &str, gestes: &str| {
        Image::lire(&rendre_les_medias(&essai, nom, (1000, 450), &medias, gestes).image)
    };
    let haut = rendu("infos-en-haut", r#"{ choisir = "plage.jpg" }"#);
    let defilees = rendu(
        "infos-defilees",
        &format!(r#"{{ choisir = "photo.jpg" }}, {molette}"#),
    );
    let autre = rendu(
        "infos-d-un-autre-sujet",
        &format!(r#"{{ choisir = "photo.jpg" }}, {molette}, {{ choisir = "plage.jpg" }}"#),
    );
    let lignes = |image: &Image| bandes(image, (708, 990), (276, 401));
    let premiere = |image: &Image| {
        (295..309)
            .flat_map(|y| (708..990).map(move |x| (x, y)))
            .map(|(x, y)| image.pixel(x, y))
            .collect::<Vec<_>>()
    };
    assert_eq!(lignes(&haut).first().map(|l| l.0), Some(295));
    assert_ne!(
        premiere(&defilees),
        premiere(&haut),
        "la molette n'a pas fait défiler les infos"
    );
    assert_eq!(lignes(&autre), lignes(&haut));
    assert!(
        premiere(&autre) == premiere(&haut),
        "la première ligne n'est pas Dimensions"
    );
}

#[test]
fn apercu_se_cache_quand_la_liste_serait_trop_etroite() {
    // 640 × 400 : à droite, la liste garderait 260 px (R263). Sous l'adresse, l'image est la
    // même ouvert, fermé par Alt+P, et fermé au départ ; seule la bascule dit s'il est ouvert.
    let choisi = r#"{ choisir = "notes.txt" }"#;
    let essai = Essai::avec_apercu();
    let cache = image(&essai, "cache", (640, 400), choisi);
    let alt_p = image(
        &essai,
        "cache-alt-p",
        (640, 400),
        &format!("{choisi}, {ALT_P}"),
    );
    let ferme = image(&Essai::nouveau(), "cache-ferme", (640, 400), choisi);
    let liste = |image: &Image| image.bande(SOUS_L_ADRESSE, 400).to_vec();
    assert!(liste(&cache) == liste(&alt_p), "Alt+P change la liste");
    assert!(
        liste(&cache) == liste(&ferme),
        "l'aperçu caché prend de la place"
    );
}

#[test]
fn apercu_en_bas_quand_la_fenetre_est_plus_haute_que_large() {
    // 1100 × 1600 : en bas, 560 px (R263). La liste va de 40 à 1024, l'aperçu de 1032 à 1592,
    // de 64 à 1092 : toute la largeur de la liste.
    let essai = Essai::avec_apercu();
    let image = image(
        &essai,
        "apercu-bas",
        (1100, 1600),
        r#"{ choisir = "notes.txt" }"#,
    );
    assert_eq!(image.pixel(600, 1023), TRAIT_SOMBRE, "le bas de la liste");
    assert_eq!(
        image.pixel(600, 1024),
        BOITIER_SOMBRE,
        "l'écart sous la liste"
    );
    assert_eq!(
        image.pixel(600, 1031),
        BOITIER_SOMBRE,
        "l'écart sous la liste"
    );
    assert_eq!(image.pixel(600, 1032), TRAIT_SOMBRE, "le haut de l'aperçu");
    assert_eq!(
        image.pixel(64, 1300),
        TRAIT_SOMBRE,
        "le bord gauche de l'aperçu"
    );
    assert_eq!(
        image.pixel(1091, 1300),
        TRAIT_SOMBRE,
        "le bord droit de l'aperçu"
    );
    assert_eq!(image.pixel(1092, 1300), BOITIER_SOMBRE, "la marge droite");
    assert_eq!(image.pixel(600, 1591), TRAIT_SOMBRE, "le bas de l'aperçu");
    // La tête : le boîtier, sur toute la largeur (le nom est à gauche).
    for y in 1036..1074 {
        for x in 700..1088 {
            assert_eq!(image.pixel(x, y), BOITIER_SOMBRE, "tête en ({x}, {y})");
        }
    }
}

#[test]
fn infos_en_bas_chacune_sur_une_ligne() {
    // 800 × 1040, la barre latérale dépliée : en bas, 400 px (R263), de 220 à 792 et de 632 à 1032.
    // Les infos gardent de quoi voir une date entière, 228 px (R330) : le trait qui les sépare du
    // média est à 220 + 1 + 341 = 562, et non à 60 % du dedans de la carte (563).
    let essai = Essai::avec_apercu();
    let image = image(
        &essai,
        "infos-en-bas",
        (800, 1040),
        &format!(r#"{DEPLIER}, {{ choisir = "notes.txt" }}"#),
    );
    assert_eq!(image.pixel(561, 800), ECRAN_SOMBRE, "le média");
    assert_eq!(
        image.pixel(562, 800),
        TRAIT_SOMBRE,
        "le trait avant les infos"
    );
    assert_eq!(image.pixel(563, 800), ECRAN_SOMBRE, "les infos");
    // Type, Taille, Modifié, Emplacement : chacune sur une ligne de texte, de 19 px tous les
    // 26 px sous la tête et la marge (632 + 47 + 14).
    let lignes = bandes(&image, (564, 790), (679, 990));
    assert_eq!(lignes.len(), 4, "{lignes:?}");
    for (i, &(haut, bas)) in lignes.iter().enumerate() {
        let ligne = 693 + 26 * i as u32;
        assert!(
            haut >= ligne && bas <= ligne + 19,
            "ligne {i} : de {haut} à {bas}"
        );
    }
    // La colonne des valeurs va de 563 + 16 + 76,7 (« Emplacement ») + 16 = 671,7 à 775 : la
    // date (103 px) y tient entière, jusqu'à 775 au plus. Elle finit par un chiffre, dessiné
    // jusque dans la moitié haute de la ligne, et non par « … », trois points posés sur la ligne
    // de base. Des infos plus étroites d'un pixel (227) la coupent ainsi : « 01/12/2026 à 11… ».
    let (haut, bas) = lignes[2];
    let date = fin_de_l_encre(&image, (564, 790), lignes[2]);
    assert!((765..=775).contains(&date), "la date finit à {date}");
    let chiffre = fin_de_l_encre(&image, (date - 2, date + 1), (haut, (haut + bas) / 2));
    assert!(
        chiffre > date - 2,
        "la date finit par « … » (de {haut} à {bas}, jusqu'à {date})"
    );
    // Le chemin du dossier d'essai, abrégé au milieu, va jusqu'au bout de la colonne.
    let chemin = fin_de_l_encre(&image, (564, 790), lignes[3]);
    assert!(chemin > 755, "le chemin finit à {chemin}");
}

#[test]
fn en_bas_l_apercu_se_cache_quand_le_media_aurait_moins_de_160_px_de_large() {
    // En bas, les infos gardent 228 px (R330) : à 640 × 820, la barre latérale dépliée, le
    // média n'aurait que 155 px de large, l'aperçu se cache, et sous l'adresse l'image est celle
    // de l'aperçu fermé. À 645 × 820, le média a 160 px : l'aperçu se voit en bas.
    let choisi = &format!(r#"{DEPLIER}, {{ choisir = "notes.txt" }}"#);
    let sous_l_adresse = |essai: Essai, nom: &str, largeur: u32| {
        image(&essai, nom, (largeur, 820), choisi)
            .bande(SOUS_L_ADRESSE, 820)
            .to_vec()
    };
    assert!(
        sous_l_adresse(Essai::avec_apercu(), "bas-640", 640)
            == sous_l_adresse(Essai::nouveau(), "bas-640-ferme", 640),
        "à 640 × 820, l'aperçu se voit"
    );
    assert!(
        sous_l_adresse(Essai::avec_apercu(), "bas-645", 645)
            != sous_l_adresse(Essai::nouveau(), "bas-645-ferme", 645),
        "à 645 × 820, l'aperçu est caché"
    );
}

#[test]
fn l_onglet_actif_ouvre_sur_la_carte_de_l_apercu() {
    // 1500 × 800, neuf onglets : la bande passe au-dessus de l'aperçu, et le dernier, actif, est
    // tout entier dessus. Il descend d'un pixel sur le trait du haut de la carte (y = 40) et le
    // couvre, au fond du boîtier ; le trait reste de part et d'autre.
    let essai = Essai::avec_apercu();
    let onglets = [r#"{ touche = "T", ctrl = true }"#; 8].join(", ");
    let image = image(&essai, "onglets", (1500, 800), &onglets);
    // Le trait de la carte de l'aperçu (de 1075 à 1492), sans ses coins arrondis.
    let (gauche, droite) = (1080, 1482);
    assert_eq!(
        image.pixel(droite, 40),
        TRAIT_SOMBRE,
        "le trait de l'aperçu"
    );
    let ouverts: Vec<u32> = (gauche..droite)
        .filter(|&x| image.pixel(x, 40) != TRAIT_SOMBRE)
        .collect();
    assert!(ouverts.len() > 80, "l'onglet couvre le trait : {ouverts:?}");
    let (debut, fin) = (ouverts[0], *ouverts.last().unwrap());
    assert_eq!(ouverts.len() as u32, fin - debut + 1, "d'un seul tenant");
    assert!((debut + 2..fin - 1).all(|x| image.pixel(x, 40) == BOITIER_SOMBRE));
}
