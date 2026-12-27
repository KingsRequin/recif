//! Les miniatures : leurs tuiles, leur taille, et ce qu'elles demandent.
//!
//! À 640 × 400, barre latérale en rail, la vue des éléments va de 73 à 623 px, et commence à 123 px :
//! à 132 px, quatre colonnes de 133 px, à 6 px l'une de l'autre, et des rangées de 170 px. L'image tient
//! dans une case de 120 px, à 6 px du haut.

use super::double::{captures_a_droite, clic};
use super::*;

const MINIATURES: &str = r#"{ touche = "2", ctrl = true, maj = true }"#;
const DETAILS: &str = r#"{ touche = "6", ctrl = true, maj = true }"#;
const F2: &str = r#"{ touche = "F2" }"#;
const ATTENDRE: &str = "{ attendre = 300 }";
/// Rien sous le pointeur : la barre d'adresse.
const LOIN: &str = "{ survol = [400.0, 60.0] }";

const SELECTION: u32 = 0x282B31;
const FOCUS: u32 = 0xE8ECF2;
const TRAIT: u32 = 0x26292E;
const MENU: u32 = 0x1A1C1F;

/// Le coin de l'élément de ce rang, pas défilé, à 132 px.
fn coin(rang: u32) -> (u32, u32) {
    (73 + 139 * (rang % 4), 123 + 176 * (rang / 4))
}

/// Ctrl+molette au milieu de la liste, de `pas` pixels.
fn ctrl_molette(pas: i32) -> String {
    format!("{{ molette = [400.0, 250.0, {pas}.0], ctrl = true }}")
}

/// Une vraie image du dépôt, sous ce nom.
fn media(nom: &str, source: &str) -> String {
    let medias = concat!(env!("CARGO_MANIFEST_DIR"), "/../outils/rendus/medias");
    format!("{{ nom = \"{nom}\", source = '{medias}/{source}' }}")
}

/// 60 fichiers, puis `gestes`.
fn soixante(essai: &Essai, nom: &str, gestes: &[&str]) -> Image {
    soixante_avec(essai, nom, "", gestes)
}

/// [`soixante`], avec `reglages` (TOML) avant les fichiers.
fn soixante_avec(essai: &Essai, nom: &str, reglages: &str, gestes: &[&str]) -> Image {
    let fichiers: Vec<String> = (0..60).map(|i| format!("\"f{i:02}.txt\"")).collect();
    let contenu = format!(
        "{reglages}fichiers = [{}]\ngestes = [{}]",
        fichiers.join(", "),
        gestes.join(", ")
    );
    essai.image(&essai.scenario(nom, &contenu), &format!("{nom}.png"))
}

/// La fenêtre naît à l'échelle 1, puis apprend celle de son écran : rien ne se demande avant.
#[test]
fn les_images_attendent_la_vraie_echelle() {
    for echelle in ["1", "1.5"] {
        for gestes in [&[][..], &[MINIATURES]] {
            // Un journal par rendu.
            let essai = Essai::nouveau().detaille();
            let options = ["--echelle", echelle];
            let rendu = huit_images(&essai, "naissance", gestes, &options);
            let demandes = (rendu.journal.lines())
                .filter(|l| l.contains("La liste demande 8 images"))
                .count();
            assert_eq!(demandes, 1 + gestes.len(), "{echelle}\n{}", rendu.journal);
        }
    }
}

/// Huit images, puis `gestes` : le rendu.
fn huit_images(essai: &Essai, nom: &str, gestes: &[&str], options: &[&str]) -> Rendu {
    let medias: Vec<String> = (0..8)
        .map(|i| media(&format!("p{i}.jpg"), "photo.jpg"))
        .collect();
    let contenu = format!(
        "medias = [{}]\ngestes = [{}]",
        medias.join(", "),
        gestes.join(", ")
    );
    let rendu = essai.rendre(
        &essai.scenario(nom, &contenu),
        &format!("{nom}.png"),
        options,
    );
    rendu.reussi();
    rendu
}

#[test]
fn le_raccourci_et_le_bouton_montrent_les_miniatures() {
    let essai = Essai::nouveau();
    let rendre = |nom: &str, gestes: &[&str]| soixante(&essai, nom, gestes);
    let touche = rendre("mini-touche", &[MINIATURES, LOIN, ATTENDRE]);
    let bouton = rendre("mini-bouton", &[&clic(532, 371), LOIN, ATTENDRE]);
    assert!(touche.sous_l_adresse() == bouton.sous_l_adresse());
    // Quatre cases sur la première rangée, à 7 px du bord de leur tuile.
    let cases: Vec<u32> = (73..623)
        .filter(|&x| touche.pixel(x, 200) == TRAIT)
        .collect();
    let bords = |rang: u32| [coin(rang).0 + 7, coin(rang).0 + 7 + 119];
    let attendues: Vec<u32> = (0..4).flat_map(bords).collect();
    assert_eq!(cases, attendues);
    let details = rendre("mini-retour", &[MINIATURES, DETAILS, LOIN, ATTENDRE]);
    let jamais = rendre("mini-jamais", &[LOIN, ATTENDRE]);
    assert!(details.sous_l_adresse() == jamais.sous_l_adresse());
}

#[test]
fn ctrl_molette_et_le_curseur_changent_la_taille() {
    let essai = Essai::nouveau();
    let rendre = |nom: &str, gestes: &[&str]| {
        soixante(
            &essai,
            nom,
            &[&[MINIATURES], gestes, &[LOIN, ATTENDRE]].concat(),
        )
    };
    let depart = rendre("taille-depart", &[]);
    // La largeur d'une case, au milieu de la première rangée.
    let case = |image: &Image| {
        let bords: Vec<u32> = (73..623)
            .filter(|&x| image.pixel(x, 160) == TRAIT)
            .collect();
        bords[1] - bords[0] + 1
    };
    assert_eq!(case(&depart), 120);
    let grande = rendre("taille-cran", &[&ctrl_molette(60)]);
    assert_eq!(case(&grande), 132, "un cran");
    // Quatre petits pas d'un pavé tactile en font un.
    let pas = ctrl_molette(15);
    let pave = rendre("taille-pave", &[&pas, &pas, &pas, &pas]);
    assert!(pave.sous_l_adresse() == grande.sous_l_adresse());
    let trop_peu = rendre("taille-trois-pas", &[&pas, &pas, &pas]);
    assert!(trop_peu.sous_l_adresse() == depart.sous_l_adresse());
    // Les bornes, par la molette et par le curseur, mené au-delà du bout de sa piste.
    let (petite, large) = (ctrl_molette(-600), ctrl_molette(1200));
    assert_eq!(case(&rendre("taille-min", &[&petite])), 84);
    let au_plus = rendre("taille-max", &[&large]);
    assert_eq!(case(&au_plus), 248);
    let mener = [
        "{ appui = [520.0, 104.0] }",
        "{ survol = [600.0, 104.0] }",
        "{ relache = [600.0, 104.0] }",
    ];
    let menee = rendre("taille-curseur", &mener);
    assert!(menee.sous_l_adresse() == au_plus.sous_l_adresse());
    // Dans les Détails, elle ne fait rien, pas même défiler.
    let details = soixante(&essai, "taille-details", &[&ctrl_molette(-600), LOIN]);
    let jamais = soixante(&essai, "taille-jamais", &[LOIN]);
    assert!(details.sous_l_adresse() == jamais.sous_l_adresse());
}

#[test]
fn seul_le_bouton_gauche_mene_le_curseur() {
    let essai = Essai::nouveau();
    let rendre = |nom: &str, gestes: &[&str]| soixante(&essai, nom, gestes);
    let depart = rendre("curseur-depart", &[MINIATURES, LOIN, ATTENDRE]);
    for bouton in ["droit", "milieu"] {
        let appui = format!("{{ appui = [520.0, 104.0], bouton = \"{bouton}\" }}");
        let relache = format!("{{ relache = [600.0, 104.0], bouton = \"{bouton}\" }}");
        let glisser = [appui.as_str(), "{ survol = [600.0, 104.0] }", &relache];
        let gestes = [&[MINIATURES], &glisser[..], &[LOIN, ATTENDRE]].concat();
        let mene = rendre("curseur-mene", &gestes);
        assert!(
            mene.sous_l_adresse() == depart.sous_l_adresse(),
            "le bouton du {bouton} mène le curseur"
        );
    }
}

#[test]
fn la_molette_entre_deux_tuiles_ne_fait_rien_pendant_un_renommage() {
    let essai = Essai::nouveau();
    let edite = |nom: &str, molette: &str| {
        // Sur la deuxième rangée : défilée de peu, elle se voit encore entière, et rien ne la ramène.
        const CHOISIR: &str = r#"{ choisir = "f06.txt" }"#;
        const SAISIR: &str = r#"{ saisie = "autre" }"#;
        let gestes = [MINIATURES, CHOISIR, F2, SAISIR, molette, LOIN, ATTENDRE];
        soixante(&essai, nom, &gestes)
    };
    let jamais = edite("entre-jamais", ATTENDRE);
    // Les 6 px entre la première tuile et la deuxième.
    let entre = coin(1).0 - 3;
    let mut fautives = vec![
        ("entre-ctrl", "60.0], ctrl = true"),
        ("entre-seule", "-20.0]"),
    ];
    fautives.retain(|(nom, pas)| {
        let apres = edite(nom, &format!("{{ molette = [{entre}.0, 200.0, {pas} }}"));
        apres.sous_l_adresse() != jamais.sous_l_adresse()
    });
    assert!(
        fautives.is_empty(),
        "le nom est validé, ou la liste a bougé : {fautives:?}"
    );
}

#[test]
fn un_cran_garde_le_repere() {
    // f32 choisi et visible : il reste à sa hauteur. La liste vient de défiler : Ctrl+molette ne la fait
    // pas défiler encore.
    let essai = Essai::nouveau();
    const CHOISIR: &str = r#"{ choisir = "f32.txt" }"#;
    const DEFILER: &str = "{ molette = [400.0, 250.0, -1350.0] }";
    let haut = |nom: &str, crans: &str| {
        let gestes = [MINIATURES, CHOISIR, DEFILER, crans, LOIN, ATTENDRE];
        let image = soixante(&essai, nom, &gestes);
        let choisi = |&y: &u32| (73..623).any(|x| image.pixel(x, y) == SELECTION);
        (123..350).find(choisi).expect("f32 ne se voit plus")
    };
    assert_eq!(
        haut("cran-avant", ATTENDRE),
        haut("cran-apres", &ctrl_molette(-120))
    );
}

/// Les images, comptes et types demandés à chaque ligne du journal qui le dit.
fn demandes(journal: &str) -> Vec<[u32; 3]> {
    (journal.lines())
        .filter_map(|ligne| ligne.split_once("La liste demande "))
        .map(|(_, reste)| {
            let nombres = reste.split(", ").map(|bout| {
                let nombre = bout.split(' ').next().unwrap();
                nombre.parse().unwrap()
            });
            nombres.collect::<Vec<u32>>().try_into().unwrap()
        })
        .collect()
}

#[test]
fn dix_crans_ne_font_qu_une_demande() {
    let journal = |nom: &str, gestes: &[&str]| {
        let essai = Essai::nouveau().detaille();
        huit_images(&essai, nom, gestes, &[]).journal
    };
    let cran = ctrl_molette(12 * 5);
    let crans = [cran.as_str(); 10];
    let sans = demandes(&journal("crans-sans", &[MINIATURES, ATTENDRE]));
    let avec = [&[MINIATURES, ATTENDRE], &crans[..], &[ATTENDRE]].concat();
    let avec = demandes(&journal("crans-avec", &avec));
    assert_eq!(avec[..sans.len()], sans[..]);
    assert_eq!(avec.len(), sans.len() + 1, "{avec:?}");
}

#[test]
fn les_miniatures_ne_comptent_pas_les_dossiers() {
    // Un dossier et un type que la table ne connaît pas arrivent, après le changement de vue.
    let demandes = |vue: &str| {
        let essai = Essai::nouveau().detaille();
        let gestes = format!(
            r#"{PHOTOS_ET_NOTES}gestes = [{vue}, {ATTENDRE}, {{ apparait = "Nouveau/" }},
               {{ apparait = "essai.recif-inconnu:10" }}, {ATTENDRE}]"#
        );
        let rendu = essai.rendre(&essai.scenario("comptes", &gestes), "comptes.png", &[]);
        rendu.reussi();
        let (_, apres) = rendu.journal.split_once("Attendu : 300 ms").unwrap();
        demandes(apres)
    };
    let details = demandes(DETAILS);
    let des = |i: usize| details.iter().any(|demande| demande[i] == 1);
    assert!(des(1) && des(2), "{details:?}");
    assert_eq!(demandes(MINIATURES), [] as [[u32; 3]; 0]);
}

#[test]
fn chaque_image_garde_ses_pixels_a_150_pour_cent() {
    // La même image dans chaque colonne, dont les bords ne tombent pas sur des pixels entiers, la liste
    // défilée ou non : partout les mêmes pixels.
    let essai = Essai::nouveau();
    let lue = |nom: &str, geste: &str| {
        let gestes = [MINIATURES, geste, LOIN, ATTENDRE];
        Image::lire(&huit_images(&essai, nom, &gestes, &["--echelle", "1.5"]).image)
    };
    let images = [
        lue("net", ATTENDRE),
        lue("net-defile", "{ molette = [400.0, 250.0, -31.0] }"),
    ];
    let mut vues = Vec::new();
    for image in &images {
        // La case se trouve à son trait du haut, sous le nom de la première rangée : la seconde rangée.
        let ligne = |y: u32| (110..935).filter(|&x| image.pixel(x, y) == TRAIT).count();
        let haut = (380..520).find(|&y| ligne(y) > 4 * 160).expect("les cases");
        let milieu = haut + 5;
        let bords: Vec<u32> = (110..935)
            .filter(|&x| image.pixel(x, milieu) == TRAIT)
            .collect();
        assert_eq!(bords.len(), 8, "{bords:?}");
        for case in bords.chunks(2) {
            assert_eq!(case[1] - case[0], 179, "une case de 180 pixels");
            vues.push(image.zone(haut, (haut + 100).min(525), case[0], case[1]));
        }
    }
    let taille = vues.iter().map(Vec::len).min().unwrap();
    assert!(
        vues.iter().all(|vue| vue[..taille] == vues[0][..taille]),
        "une image est rééchantillonnée"
    );
}

#[test]
fn l_infobulle_dit_le_nom_entier() {
    let essai = Essai::nouveau().detaille();
    let survol = |rang| {
        let (x, y) = coin(rang);
        format!("{{ survol = [{}.0, {}.0] }}", x + 60, y + 60)
    };
    let (un, deux) = (survol(1), survol(2));
    let (vite, lent) = ("{ attendre = 100 }", "{ attendre = 600 }");
    // 20 px sous le pointeur : le fond des menus.
    let bulle = |image: &Image, rang| {
        let (x, y) = coin(rang);
        image.pixel(x + 60 + 4, y + 60 + 20 + 3) == MENU
    };
    // Sans animation, l'image se prend sans faire avancer l'horloge.
    let rendre = |gestes: &[&str]| soixante_avec(&essai, "bulle", "animations = false\n", gestes);
    assert!(!bulle(&rendre(&[MINIATURES, &un, vite]), 1));
    let montree = rendre(&[MINIATURES, &un, lent]);
    assert!(bulle(&montree, 1));
    // Sur le suivant, le délai repart ; il n'y en a qu'une.
    let passee = rendre(&[MINIATURES, &un, lent, &deux, vite]);
    assert!(!bulle(&passee, 1) && !bulle(&passee, 2));
    let suivante = rendre(&[MINIATURES, &un, lent, &deux, lent]);
    assert!(!bulle(&suivante, 1) && bulle(&suivante, 2));
    // Jamais pendant un appui ou un renommage, ni en Détails, où le nom a sa colonne.
    let (x, y) = coin(1);
    let appui = format!("{{ appui = [{}.0, {}.0] }}", x + 60, y + 60);
    assert!(!bulle(&rendre(&[MINIATURES, &appui, lent]), 1));
    let renommer = [MINIATURES, r#"{ choisir = "f03.txt" }"#, F2, &un, lent];
    assert!(!bulle(&rendre(&renommer), 1));
    assert!(!bulle(&rendre(&[&un, lent]), 1));
}

#[test]
fn aucun_minuteur_ne_reste_arme_en_miniatures() {
    let essai = Essai::nouveau();
    let au_repos = |gestes: &[&str]| {
        let gestes = [&[MINIATURES], gestes].concat();
        let journal = huit_images(&essai, "repos", &gestes, &[]).journal;
        assert!(
            !journal.contains("un minuteur reste armé"),
            "{gestes:?} :\n{journal}"
        );
    };
    let cran = ctrl_molette(60);
    au_repos(&["{ survol = [150.0, 200.0] }", "{ attendre = 600 }", LOIN]);
    au_repos(&["{ survol = [150.0, 200.0] }", "{ attendre = 600 }"]);
    au_repos(&[&cran, &cran, LOIN, ATTENDRE]);
    // La vue change avant que la taille ne se pose.
    au_repos(&[&cran, DETAILS, LOIN]);
}

#[test]
fn le_champ_du_nom_se_pose_sur_sa_premiere_ligne() {
    let essai = Essai::nouveau();
    let champ = |rang: u32| {
        let choisir = format!(r#"{{ choisir = "f{rang:02}.txt" }}"#);
        let image = soixante(
            &essai,
            "mini-champ",
            &[MINIATURES, &choisir, F2, LOIN, ATTENDRE],
        );
        let y = coin(rang).1 + 6 + 120 + 6 - 4;
        let haut: Vec<u32> = (73..631).filter(|&x| image.pixel(x, y) == FOCUS).collect();
        assert_eq!(image.pixel(haut[0] + 80, y + 23), FOCUS, "24 px de haut");
        (haut[0], *haut.last().unwrap())
    };
    // 160 px, centrés sur la tuile de 133 px ; au bord de la vue, sans en sortir. Ses coins sont
    // arrondis.
    let (gauche, droite) = champ(1);
    let milieu = coin(1).0 + 66;
    assert!(
        (gauche + droite).abs_diff(2 * milieu) <= 2,
        "{gauche} {droite}"
    );
    assert!((150..=160).contains(&(droite + 1 - gauche)));
    assert!((73..80).contains(&champ(0).0));
    assert!((616..623).contains(&champ(3).1));
}

#[test]
fn la_comparaison_se_marque_en_haut_de_la_tuile() {
    const FICHIERS: &str = r#"fichiers = ["Captures/", "Photos/", "date.txt:10", "notes.txt:2048",
      "Captures/date.txt:10@90000", "Captures/notes.txt:2048@2"]
    "#;
    let essai = Essai::nouveau();
    let gestes = [
        &captures_a_droite(),
        r#"{ touche = "Tab" }"#,
        MINIATURES,
        &clic(1066, 560),
        "{ survol = [1066.0, 300.0] }",
        ATTENDRE,
    ]
    .join(", ");
    let contenu = format!("{FICHIERS}gestes = [{gestes}]");
    let image = essai.image(
        &essai.scenario_de("mini-comparer", (1920, 1030), &contenu),
        "mini-comparer.png",
    );
    // La vue de gauche va de 229 à 1025 px : cinq colonnes de 154,4 px. La barre, 2 px sous le haut,
    // fait 28 × 3 px, au milieu.
    let marque = |rang: u32| {
        let milieu = 229 + (160.4 * rang as f32 + 77.2) as u32;
        let barre = |x: u32| image.pixel(x, 123 + 3) == FOCUS;
        assert!(!barre(milieu - 17) && !barre(milieu + 17));
        barre(milieu - 11) && barre(milieu + 11)
    };
    let marques: Vec<bool> = (0..4).map(marque).collect();
    assert_eq!(marques, [true, true, true, false]);
}

#[test]
fn le_curseur_part_d_un_panneau_etroit() {
    // La carte fait la fenêtre moins 72 px : 419 px, puis 420.
    let essai = Essai::nouveau();
    let piste = |largeur: u32| {
        let taille = format!("{{ taille = [{largeur}, 400] }}");
        let gestes = format!(r#"{MINIATURES}, {taille}, {LOIN}, {ATTENDRE}"#);
        let image = essai.apres("mini-etroit", &gestes);
        (200..largeur).any(|x| image.pixel(x, 102) == 0x7E8691)
    };
    assert!(piste(492) && !piste(491));
}
