//! La liste compacte, le choix de la vue et le menu du tri.
//!
//! À 640 × 400, barre latérale en rail, la vue des éléments va de 73 à 623 px, et commence à 123 px :
//! deux colonnes de 271 px, à 8 px l'une de l'autre, et des éléments de 26 px.

use super::double::{captures_a_droite, clic};
use super::*;

mod repere;

const COMPACTE: &str = r#"{ touche = "5", ctrl = true, maj = true }"#;
const DETAILS: &str = r#"{ touche = "6", ctrl = true, maj = true }"#;
const F2: &str = r#"{ touche = "F2" }"#;
pub const ATTENDRE: &str = "{ attendre = 300 }";
/// Rien sous le pointeur : la barre d'adresse.
pub const LOIN: &str = "{ survol = [400.0, 60.0] }";

const SELECTION: u32 = 0x282B31;
const FOCUS: u32 = 0xE8ECF2;
const MENU: u32 = 0x1A1C1F;
const ROUGE: u32 = 0xFFA185;

/// Le coin de l'élément de ce rang dans la liste compacte, pas défilée.
fn coin(rang: u32) -> (u32, u32) {
    (73 + 279 * (rang % 2), 123 + 26 * (rang / 2))
}

/// 60 fichiers de tailles différentes, puis `gestes`.
pub fn soixante(essai: &Essai, nom: &str, gestes: &[&str]) -> Image {
    let fichiers: Vec<String> = (0..60)
        .map(|i| format!("\"f{i:02}.txt:{}\"", 100 + i))
        .collect();
    let contenu = format!(
        "fichiers = [{}]\ngestes = [{}]",
        fichiers.join(", "),
        gestes.join(", ")
    );
    essai.image(&essai.scenario(nom, &contenu), &format!("{nom}.png"))
}

/// Les lignes de pixels, à l'abscisse `x`, au fond d'un élément choisi.
pub fn choisi(image: &Image, x: u32) -> Vec<u32> {
    (123..350)
        .filter(|&y| image.pixel(x, y) == SELECTION)
        .collect()
}

#[test]
fn les_raccourcis_et_les_boutons_changent_la_vue() {
    let essai = Essai::nouveau();
    let rendre = |nom: &str, gestes: &[&str]| soixante(&essai, nom, gestes);
    let details = rendre("vue-details", &[LOIN, ATTENDRE]);
    let compacte = rendre("vue-compacte", &[COMPACTE, LOIN, ATTENDRE]);
    assert!(
        details.sous_l_adresse() != compacte.sous_l_adresse(),
        "Ctrl+Maj+5 n'a rien changé"
    );
    // Ses boutons, au bout de la barre du bas.
    let (b_details, b_compacte) = (clic(498, 371), clic(566, 371));
    let bouton = rendre("vue-bouton", &[&b_compacte, LOIN, ATTENDRE]);
    assert!(
        bouton.sous_l_adresse() == compacte.sous_l_adresse(),
        "le bouton ne fait pas comme Ctrl+Maj+5"
    );
    for (nom, retour) in [("vue-retour", DETAILS), ("vue-retour-bouton", &b_details)] {
        let revenue = rendre(nom, &[COMPACTE, retour, LOIN, ATTENDRE]);
        assert!(
            revenue.sous_l_adresse() == details.sous_l_adresse(),
            "{nom} : les Détails ne sont pas revenus"
        );
    }
}

#[test]
fn changer_de_vue_valide_le_nom() {
    // Le raccourci reste au champ, où « ( » et « - » sont du texte : c'est le bouton.
    let bouton = clic(566, 371);
    const LIBRE: &str = r#"{ choisir = "Photos" }, { touche = "F2" }, { saisie = "Albums" }"#;
    let (libre, journal) = rendu_seul("vue-nom", &format!("{LIBRE}, {bouton}, {LOIN}, {ATTENDRE}"));
    let faites = operations(&journal);
    assert_eq!(faites.len(), 1, "journal :\n{journal}");
    assert!(faites[0].contains("Albums"), "{faites:?}");

    // La vue déjà montrée : rien à changer, le nom reste en cours.
    let (_, journal) = rendu_seul(
        "vue-nom",
        &format!("{LIBRE}, {}, {LOIN}, {ATTENDRE}", clic(502, 371)),
    );
    assert!(operations(&journal).is_empty(), "journal :\n{journal}");

    // Refusé, le nom reste à corriger, et rien ne change : ni la vue, ni le tri.
    let essai = Essai::nouveau();
    const PRIS: &str = r#"{ choisir = "Photos" }, { touche = "F2" }, { saisie = "NOTES.TXT" }"#;
    let entree = essai.apres(
        "vue-nom",
        &format!(r#"{PRIS}, {{ touche = "Entree" }}, {LOIN}, {ATTENDRE}"#),
    );
    // L'en-tête de la compacte, une fois le nom permis.
    assert!(libre.bande(92, 118) != entree.bande(92, 118));
    for (quoi, geste) in [("la vue", &bouton), ("le tri", &clic(90, 104))] {
        let refuse = essai.apres("vue-nom", &format!("{PRIS}, {geste}, {LOIN}, {ATTENDRE}"));
        assert!(
            refuse.pixels == entree.pixels,
            "{quoi} a changé malgré le nom refusé"
        );
    }
}

/// Trois dossiers et un fichier : `Captures/`, `Musique/`, `Photos/`, `notes.txt`.
const QUATRE: &str = "fichiers = [\"Captures/\", \"Musique/\", \"Photos/\", \"notes.txt:2048\"]\n";

#[test]
fn le_depot_vise_la_bonne_cellule_en_compacte() {
    let essai = Essai::nouveau();
    // Les dossiers qui portent le cadre d'une cible, quand un glissé passe à (x, y).
    let cibles = |x: u32, y: u32| -> Vec<u32> {
        let contenu = format!(
            "{QUATRE}gestes = [{COMPACTE}, {{ cible_depot = [{x}.0, {y}.0] }}, {ATTENDRE}]"
        );
        let image = essai.image(&essai.scenario("cible", &contenu), "cible.png");
        (0..4)
            .filter(|&rang| {
                let (x, y) = coin(rang);
                image.pixel(x + 100, y) == FOCUS && image.pixel(x + 100, y + 1) == FOCUS
            })
            .collect()
    };
    for rang in 0..3 {
        let (x, y) = coin(rang);
        assert_eq!(cibles(x + 5, y + 2), [rang]);
        assert_eq!(cibles(x + 265, y + 24), [rang]);
    }
    // Un fichier, l'écart entre deux colonnes, le vide dessous : le dossier montré.
    let fichier = coin(3);
    for (x, y) in [(fichier.0 + 5, fichier.1 + 5), (348, 131), (200, 250)] {
        assert_eq!(cibles(x, y), [0u32; 0], "{x}, {y}");
    }
}

#[test]
fn les_fleches_suivent_les_rangees() {
    // f00, puis à droite, en bas : f03 ; Page bas garde la colonne ; à gauche, l'autre.
    let essai = Essai::nouveau();
    let etat = |nom: &str, gestes: &[&str]| soixante(&essai, nom, gestes).zone(361, 390, 73, 520);
    let touche = |t: &str| format!(r#"{{ touche = "{t}" }}"#);
    let (droite, bas, gauche) = (touche("Droite"), touche("Bas"), touche("Gauche"));
    let page = touche("PageSuiv");
    let marche = etat(
        "fleches",
        &[COMPACTE, r#"{ choisir = "f00.txt" }"#, &droite, &bas, &page],
    );
    // La vue fait 8 rangées entières : une page en passe 7.
    let attendu = etat("fleches-page", &[COMPACTE, r#"{ choisir = "f17.txt" }"#]);
    assert!(marche == attendu, "le curseur n'est pas sur f17");
    let retour = etat(
        "fleches-gauche",
        &[COMPACTE, r#"{ choisir = "f17.txt" }"#, &gauche],
    );
    let attendu = etat("fleches-attendu", &[COMPACTE, r#"{ choisir = "f16.txt" }"#]);
    assert!(retour == attendu, "le curseur n'est pas sur f16");
}

#[test]
fn un_element_coupe_s_eteint_en_compacte() {
    let essai = Essai::nouveau();
    let rendre = |nom: &str, suite: &str| {
        let gestes = format!(r#"{COMPACTE}, {{ choisir = "notes.txt" }}{suite}, {LOIN}"#);
        essai.apres(nom, &gestes)
    };
    let choisi = rendre("compacte-choisi", "");
    let coupe = rendre("compacte-coupe", r#", { touche = "x", ctrl = true }"#);
    // Le pictogramme de notes.txt, puis tout Photos.
    let (x, y) = coin(1);
    let picto = |image: &Image| image.zone(y + 4, y + 22, x + 4, x + 22);
    assert!(
        picto(&choisi) != picto(&coupe),
        "rien ne dit qu'il est coupé"
    );
    let photos = |image: &Image| image.zone(y, y + 26, coin(0).0, coin(0).0 + 271);
    assert!(photos(&choisi) == photos(&coupe));
}

#[test]
fn le_menu_au_clavier_s_ouvre_sous_sa_cellule() {
    let essai = Essai::nouveau();
    let contenu = format!(
        r#"{PHOTOS_ET_NOTES}gestes = [{COMPACTE}, {{ choisir = "notes.txt" }}, {{ touche = "Menu" }},
           {LOIN}, {ATTENDRE}]"#
    );
    // Assez grande pour que le menu tienne dessous et à droite.
    let scenario = essai.scenario_de("compacte-menu", (660, 720), &contenu);
    let image = essai.image(&scenario, "compacte-menu.png");
    // Sous l'élément, du début de son nom : à 30 px de son bord. Les colonnes y font 281 px.
    let (x, y) = (73 + 289, 123);
    let (gauche, haut) = (x + 30, y + 26);
    assert_eq!(image.pixel(gauche + 3, haut + 20), MENU);
    assert_ne!(image.pixel(gauche - 3, haut + 20), MENU);
    // L'élément se voit entier, au-dessus.
    assert_ne!(image.pixel(gauche + 200, y + 13), MENU);
}

#[test]
fn en_grand_suit_l_ordre_de_la_liste_compacte() {
    // Espace, puis → : l'élément suivant, le même que depuis les Détails.
    let essai = Essai::nouveau();
    const GRAND: &str = r#"{ choisir = "f03.txt" }, { touche = "Espace" }, { touche = "Droite" },
                           { attendre = 500 }"#;
    let details = soixante(&essai, "grand", &[GRAND]);
    let compacte = soixante(&essai, "grand", &[COMPACTE, GRAND]);
    assert!(compacte.pixels == details.pixels, "un autre élément");
    // Fermée, le curseur est sur lui.
    const ECHAP: &str = r#"{ touche = "Echap" }, { attendre = 500 }"#;
    let fermee = soixante(&essai, "grand-ferme", &[COMPACTE, GRAND, ECHAP]);
    let attendue = soixante(
        &essai,
        "grand-attendu",
        &[COMPACTE, r#"{ choisir = "f04.txt" }"#],
    );
    assert!(fermee.zone(361, 390, 73, 520) == attendue.zone(361, 390, 73, 520));
    // C'est bien la compacte : son en-tête, et non celui des Détails.
    let en_details = soixante(&essai, "grand-ferme", &[GRAND, ECHAP]);
    assert!(fermee.bande(92, 118) != en_details.bande(92, 118));
}

#[test]
fn la_comparaison_se_marque_en_compacte() {
    // Le panneau de gauche en liste compacte, celui de droite en Détails.
    const FICHIERS: &str = r#"fichiers = ["Captures/", "Photos/", "date.txt:10", "notes.txt:2048",
      "taille.txt:10", "Captures/date.txt:10@90000", "Captures/notes.txt:2048@2",
      "Captures/seul.txt:5", "Captures/taille.txt:20"]
    "#;
    let essai = Essai::nouveau();
    let gestes = [
        &captures_a_droite(),
        r#"{ touche = "Tab" }"#,
        COMPACTE,
        &clic(1066, 560),
        "{ survol = [1066.0, 300.0] }",
        ATTENDRE,
    ]
    .join(", ");
    let contenu = format!("{FICHIERS}gestes = [{gestes}]");
    let image = essai.image(
        &essai.scenario_de("compacte-comparer", (1920, 1030), &contenu),
        "compacte-comparer.png",
    );
    // La vue de gauche va de 229 à 1025 px : trois colonnes de 260 px, à 8 px l'une de l'autre.
    let barre = |rang: u32| {
        let (x, y) = (229 + 268 * (rang % 3), 123 + 26 * (rang / 3));
        image.pixel(x + 3, y + 13) == FOCUS
    };
    let marques: Vec<bool> = (0..5).map(barre).collect();
    // Tout, sauf notes.txt.
    assert_eq!(marques, [true, true, true, false, true]);
    // De 5 px en haut à 5 px en bas.
    assert_ne!(image.pixel(232, 123 + 3), FOCUS);
    assert_ne!(image.pixel(232, 123 + 22), FOCUS);
}

#[test]
fn le_champ_du_nom_va_au_bout_de_sa_cellule() {
    let essai = Essai::nouveau();
    let gestes = format!(r#"{COMPACTE}, {{ choisir = "notes.txt" }}, {F2}, {LOIN}, {ATTENDRE}"#);
    let image = essai.apres("compacte-champ", &gestes);
    // Le cadre du champ : de 25 px au bord droit de l'élément, 24 px de haut.
    let (x, y) = coin(1);
    let trait_du_haut: Vec<u32> = (x..x + 280)
        .filter(|&x| image.pixel(x, y + 1) == FOCUS)
        .collect();
    let (debut, fin) = (trait_du_haut[0], *trait_du_haut.last().unwrap());
    assert!((x + 25..x + 30).contains(&debut), "{debut}");
    assert!((x + 266..x + 271).contains(&fin), "{fin}");
    assert_eq!(image.pixel(x + 100, y + 24), FOCUS);
}

#[test]
fn la_bulle_reste_dans_la_carte_a_la_derniere_colonne() {
    // Trois colonnes de 231 px, moins larges que la bulle ; la carte s'arrête 8 px après la dernière.
    let essai = Essai::nouveau();
    let bulle = |dossier: &str| {
        let contenu = format!(
            r#"{QUATRE}gestes = [{COMPACTE}, {{ choisir = "{dossier}" }}, {F2},
               {{ saisie = "a?b" }}, {{ touche = "Entree" }}, {ATTENDRE}]"#
        );
        let scenario = essai.scenario_de("compacte-bulle", (800, 400), &contenu);
        let image = essai.image(&scenario, "compacte-bulle.png");
        // Ses deux bords, à mi-hauteur : 4 px sous la première rangée, haute de 26 px.
        let bords: Vec<u32> = (64..800)
            .filter(|&x| image.pixel(x, 123 + 26 + 4 + 5) == ROUGE)
            .collect();
        (bords[0], *bords.last().unwrap())
    };
    let (premiere, derniere) = (bulle("Captures"), bulle("Photos"));
    assert_eq!(premiere.0, 73 + 5, "sous le pictogramme");
    assert_eq!(derniere.1, 782);
    assert_eq!(derniere.1 - derniere.0, premiere.1 - premiere.0, "entière");
}

#[test]
fn le_menu_du_tri_trie_et_inverse() {
    let essai = Essai::nouveau();
    // « Trier par nom », dans l'en-tête.
    let ouvrir = clic(110, 104);
    let rendre = |nom: &str, gestes: &[&str]| soixante(&essai, nom, gestes);
    let ouvert = rendre("tri-ouvert", &[COMPACTE, &ouvrir, LOIN, ATTENDRE]);
    let ferme = rendre("tri-ferme", &[COMPACTE, LOIN, ATTENDRE]);
    // Sous l'en-tête : le fond du menu, large de 240 px.
    assert_eq!(ouvert.pixel(79 + 200, 126), MENU);
    // Trié par nom, déjà : le même choix inverse le sens. Au clavier : Début, Entrée.
    let inverse = rendre(
        "tri-inverse",
        &[
            COMPACTE,
            &ouvrir,
            r#"{ touche = "Debut" }, { touche = "Entree" }"#,
            LOIN,
            ATTENDRE,
        ],
    );
    let en_details = rendre("tri-des-details", &[&ouvrir, LOIN, COMPACTE, ATTENDRE]);
    assert!(inverse.sous_l_adresse() != ferme.sous_l_adresse());
    assert!(
        inverse.sous_l_adresse() == en_details.sous_l_adresse(),
        "le menu ne trie pas comme l'en-tête des Détails"
    );
    // À la souris, « Taille », la quatrième ligne ; le menu se ferme.
    let taille = rendre(
        "tri-taille",
        &[COMPACTE, &ouvrir, &clic(200, 124 + 7 + 105), LOIN, ATTENDRE],
    );
    assert!(
        taille.bande(122, 350) == ferme.bande(122, 350),
        "le menu est resté, ou le tri est faux"
    );
    assert!(
        taille.bande(92, 120) != ferme.bande(92, 120),
        "l'en-tête ne dit pas « par taille »"
    );
    // Échap et un clic ailleurs ferment sans rien changer.
    for (nom, geste) in [
        ("tri-echap", r#"{ touche = "Echap" }"#),
        ("tri-ailleurs", &clic(500, 300)),
    ] {
        let image = rendre(nom, &[COMPACTE, &ouvrir, geste, LOIN, ATTENDRE]);
        assert!(image.sous_l_adresse() == ferme.sous_l_adresse(), "{nom}");
    }
}

#[test]
fn l_apercu_dit_le_type_en_compacte() {
    // Le type d'une extension que la table ne connaît pas se demande à Windows : hors des Détails,
    // pour le seul élément choisi.
    let essai = Essai::avec_apercu();
    let apercu = |gestes: &str| {
        let contenu = format!(
            r#"fichiers = ["Photos/"]
               gestes = [{gestes}{{ apparait = "essai.recif-inconnu:10" }}, {{ choisir = "essai.recif-inconnu" }}, {{ attendre = 500 }}]"#
        );
        let scenario = essai.scenario_de("compacte-type", (1280, 720), &contenu);
        essai
            .image(&scenario, "compacte-type.png")
            .zone(41, 710, 917, 1270)
    };
    assert!(
        apercu(&format!("{COMPACTE}, ")) == apercu(""),
        "la fiche de l'aperçu n'est pas la même"
    );
}
