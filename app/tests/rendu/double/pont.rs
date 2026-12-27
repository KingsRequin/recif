//! Le pont entre les deux panneaux : F7 et F8, l'échange, et « Ouvrir dans l'autre panneau ».

use super::*;

/// Le milieu de chaque bouton du pont en colonne, à [`LARGE`].
const COPIER: (u32, u32) = (1066, 400);
const DEPLACER: (u32, u32) = (1066, 477);
const ECHANGER: (u32, u32) = (1066, 672);
/// « Échanger » entre deux panneaux empilés, à 960 × 1030.
const ECHANGER_EMPILES: (u32, u32) = (787, 511);

const TAB: &str = r#"{ touche = "Tab" }"#;
const NOTES: &str = r#"{ choisir = "notes.txt" }"#;
const F7: &str = r#"{ touche = "F7" }"#;
const F8: &str = r#"{ touche = "F8" }"#;

fn bouton((x, y): (u32, u32)) -> String {
    clic(x, y)
}

/// Vérifie que l'opération `vue` est un `genre` de `source` vers `dossier` (chemins relatifs au
/// dossier de l'essai `nom`, ce dossier lui-même s'ils sont vides).
#[track_caller]
fn verifier(vue: &str, nom: &str, genre: &str, source: &str, dossier: &str) {
    let chemin = |relatif: &str| {
        let relatif = relatif.replace('\\', r"\\");
        let barre = if relatif.is_empty() { "" } else { r"\\" };
        format!(r#"{nom}{barre}{relatif}""#)
    };
    let (avant, apres) = vue.split_once("dossier: ").expect("un dossier");
    assert!(avant.contains(genre), "{genre} attendu : {vue}");
    assert!(avant.contains(&chemin(source)), "{source} attendu : {vue}");
    assert!(apres.contains(&chemin(dossier)), "vers {dossier} : {vue}");
}

#[test]
fn f7_copie_en_face_et_f8_deplace() {
    let essai = Essai::nouveau();
    let captures = captures_a_droite();
    let (_, journal) = rendu(&essai, "envoi", &[&captures, TAB, NOTES, F7, F8]);
    attendre(&journal, &[(PREMIER_ACTIF, ""), (SECOND, "Captures")]);
    let vues = operations(&journal);
    assert_eq!(vues.len(), 2, "{vues:?}");
    verifier(vues[0], "envoi", "Copier", "notes.txt", "Captures");
    verifier(vues[1], "envoi", "Deplacer", "notes.txt", "Captures");
    // De droite à gauche, par les boutons ; l'actif ne change pas.
    let capture = r#"{ choisir = "capture.png" }"#;
    let gestes = [&captures, capture, &bouton(COPIER), &bouton(DEPLACER)];
    let (_, journal) = rendu(&essai, "envoi", &gestes);
    attendre(&journal, &[(PREMIER, ""), (SECOND_ACTIF, "Captures")]);
    let vues = operations(&journal);
    assert_eq!(vues.len(), 2, "{vues:?}");
    verifier(vues[0], "envoi", "Copier", r"Captures\capture.png", "");
    verifier(vues[1], "envoi", "Deplacer", r"Captures\capture.png", "");
}

#[test]
fn l_avis_dit_ou_l_envoi_est_arrive() {
    let essai = Essai::nouveau();
    let captures = captures_a_droite();
    let avis = |suite: &[&str]| {
        let gestes = [&[&captures[..], TAB, NOTES], suite].concat();
        let (_, journal) = rendu(&essai, "avis", &gestes);
        let avis = journal.lines().find_map(|l| l.split_once("Avis : "));
        avis.expect("un avis").1.to_owned()
    };
    // Dit par le panneau d'où il part ; puis par celui où il arrive.
    assert_eq!(avis(&[F7]), "1 élément copié dans « Captures ».");
    assert_eq!(avis(&[F8]), "1 élément déplacé dans « Captures ».");
    let tab = r#"{ touche = "Tab", aussitot = true }"#;
    assert_eq!(avis(&[F7, tab]), "1 élément copié ici.");
}

#[test]
fn l_envoi_parti_ne_suit_pas_ce_qui_change_ensuite() {
    // L'autre panneau, un échange, une fermeture ou un autre dossier, dans le même tour que F8.
    let essai = Essai::nouveau();
    let captures = captures_a_droite();
    let f8 = r#"{ touche = "F8", aussitot = true }"#;
    let ailleurs = r#"{ choisir = "Photos" }, { touche = "Entree" }"#;
    let echanger = bouton(ECHANGER);
    for ensuite in [TAB, F10, ailleurs, &echanger] {
        let (_, journal) = rendu(&essai, "fige", &[&captures, TAB, NOTES, f8, ensuite]);
        let vues = operations(&journal);
        assert_eq!(vues.len(), 1, "{ensuite} : {vues:?}");
        verifier(vues[0], "fige", "Deplacer", "notes.txt", "Captures");
    }
}

#[test]
fn le_pont_pendant_un_renommage_envoie_le_nouveau_nom() {
    // Le champ garde le clavier : c'est par le bouton que l'envoi part pendant un renommage.
    let essai = Essai::nouveau();
    let captures = captures_a_droite();
    let nommer = |nom: &str| format!(r#"{{ touche = "F2" }}, {{ saisie = "{nom}" }}"#);
    let deplacer = bouton(DEPLACER);
    let memo = nommer("mémo");
    let (_, journal) = rendu(
        &essai,
        "renomme",
        &[&captures, TAB, NOTES, &memo, &deplacer],
    );
    let vues = operations(&journal);
    assert_eq!(vues.len(), 2, "{vues:?}");
    assert!(vues[0].contains("Renommer"), "le nom d'abord : {vues:?}");
    verifier(vues[1], "renomme", "Deplacer", "mémo.txt", "Captures");
    // Un nom refusé : rien ne part.
    let refuse = nommer("a:b");
    let (_, journal) = rendu(
        &essai,
        "renomme",
        &[&captures, TAB, NOTES, &refuse, &deplacer],
    );
    assert!(operations(&journal).is_empty(), "{journal}");
}

#[test]
fn deux_f8_de_suite_partent_dans_l_ordre() {
    let essai = Essai::nouveau();
    // Un `notes.txt` de chaque côté : l'envoi du second prend le nom que change le premier.
    let fichiers = r#"fichiers = ["Captures/", "Captures/notes.txt:1", "notes.txt:2048"]
"#;
    let captures = captures_a_droite();
    let notes = r#"{ choisir = "notes.txt", aussitot = true }"#;
    let f8 = r#"{ touche = "F8", aussitot = true }"#;
    let tab = r#"{ touche = "Tab", aussitot = true }"#;
    let gestes = [&captures, TAB, NOTES, f8, tab, notes, f8];
    let (_, journal) = rendu_de(&essai, "deux", LARGE, fichiers, &gestes);
    let vues = operations(&journal);
    assert_eq!(vues.len(), 2, "{vues:?}");
    verifier(vues[0], "deux", "Deplacer", "notes.txt", "Captures");
    verifier(vues[1], "deux", "Deplacer", r"Captures\notes.txt", "");
}

#[test]
fn sans_autre_dossier_en_face_rien_ne_part() {
    let essai = Essai::nouveau();
    let boutons = [bouton(COPIER), bouton(DEPLACER)].join(", ");
    let captures = captures_a_droite();
    let sans_choix = format!("{captures}, {TAB}, {}", clic(GAUCHE, 600));
    // En simple ; le même dossier des deux côtés ; rien de choisi.
    for debut in [NOTES, &format!("{F10}, {NOTES}"), &sans_choix] {
        let (_, journal) = rendu(&essai, "rien", &[debut, F7, F8, &boutons]);
        assert!(operations(&journal).is_empty(), "{debut}\n{journal}");
    }
}

#[test]
fn en_640_par_400_f7_ne_fait_rien() {
    // Deux panneaux ouverts, un seul montré : l'envoi irait dans un dossier qu'on ne voit pas.
    let essai = Essai::nouveau();
    let gestes = [
        F10,
        r#"{ choisir = "Captures" }"#,
        r#"{ touche = "Entree" }"#,
        r#"{ choisir = "capture.png" }"#,
        F7,
        F8,
    ];
    let (_, journal) = rendu_de(&essai, "etroit", (640, 400), FICHIERS, &gestes);
    attendre(&journal, &[(PREMIER_ACTIF, "Captures"), (SECOND, "")]);
    assert!(operations(&journal).is_empty(), "{journal}");
}

#[test]
fn le_meme_dossier_par_un_lien_ne_recoit_rien() {
    let essai = Essai::nouveau();
    let entrer = |nom: &str| format!(r#"{{ choisir = "{nom}" }}, {{ touche = "Entree" }}"#);
    let lien = r#"{ jonction = ["lien", "Captures"] }"#;
    // `Captures` à gauche, le même par son lien à droite.
    let gestes = [
        lien,
        F10,
        TAB,
        &entrer("lien"),
        TAB,
        &entrer("Captures"),
        r#"{ choisir = "capture.png" }"#,
        F7,
        F8,
    ];
    let (_, journal) = rendu(&essai, "lien", &gestes);
    attendre(&journal, &[(PREMIER_ACTIF, "Captures"), (SECOND, "lien")]);
    assert!(operations(&journal).is_empty(), "{journal}");
}

#[test]
fn un_dossier_ne_va_pas_dans_lui_meme_meme_par_un_lien() {
    let essai = Essai::nouveau();
    let fichiers = r#"fichiers = ["Captures/", "Captures/Sous/", "notes.txt:2048"]
"#;
    let entrer = |nom: &str| format!(r#"{{ choisir = "{nom}" }}, {{ touche = "Entree" }}"#);
    let captures = r#"{ choisir = "Captures" }"#;
    let rendre = |par: &str| {
        let gestes = [
            r#"{ jonction = ["lien", "Captures"] }"#,
            F10,
            TAB,
            &entrer(par),
            &entrer("Sous"),
            TAB,
            captures,
            F8,
            F7,
        ];
        let (_, journal) = rendu_de(&essai, "dedans", LARGE, fichiers, &gestes);
        journal
    };
    for par in ["Captures", "lien"] {
        let journal = rendre(par);
        assert!(operations(&journal).is_empty(), "par {par}\n{journal}");
    }
}

#[test]
fn echanger_intervertit_les_panneaux_et_l_actif_suit_son_dossier() {
    let essai = Essai::nouveau();
    let captures = captures_a_droite();
    let echanger = bouton(ECHANGER);
    let loin = "{ survol = [1066.0, 300.0] }";
    let (avant, _) = rendu(&essai, "echange", &[&captures, loin]);
    let (apres, journal) = rendu(&essai, "echange", &[&captures, &echanger, loin]);
    attendre(&journal, &[(PREMIER_ACTIF, "Captures"), (SECOND, "")]);
    // Les deux cartes ont la même taille : chacune se retrouve à l'autre place, chemin replié
    // compris.
    let ([g, d], [g2, d2]) = (cartes(&avant), cartes(&apres));
    assert!(
        g == d2 && d == g2,
        "une carte a changé en changeant de place"
    );
    let (retour, _) = rendu(&essai, "echange", &[&captures, &echanger, &echanger, loin]);
    assert!(
        retour.pixels == avant.pixels,
        "deux échanges ne rendent pas tout"
    );
}

#[test]
fn echanger_garde_chaque_liste_ou_elle_est_defilee() {
    let essai = Essai::nouveau();
    // Soixante fichiers d'un côté, vingt-cinq de l'autre : les deux débordent quand les panneaux
    // sont empilés, la longue seule quand ils sont côte à côte.
    let longue = (0..60).map(|i| format!(r#""n{i:02}.txt:{}""#, i + 1));
    let courte = (0..25).map(|i| format!(r#""Captures/c{i:02}.txt:{}""#, i + 1));
    let noms: Vec<String> = longue.chain(courte).collect();
    let fichiers = format!("fichiers = [{}]\n", noms.join(", "));
    let molette = |x: u32, y: u32, pas: i32| format!("{{ molette = [{x}.0, {y}.0, -{pas}.0] }}");
    let captures = captures_a_droite();
    let loin = "{ survol = [20.0, 700.0] }";

    // Côte à côte, la longue tout en bas.
    let defiler = molette(GAUCHE, 600, 9000);
    let echanger = bouton(ECHANGER);
    let rendre = |suite: &[&str]| {
        let gestes = [&[&captures[..], &defiler], suite, &[loin]].concat();
        rendu_de(&essai, "defile", LARGE, &fichiers, &gestes).0
    };
    let ([g, d], [g2, d2]) = (cartes(&rendre(&[])), cartes(&rendre(&[&echanger])));
    assert!(g == d2, "la longue a bougé");
    assert!(d == g2, "la courte a bougé");

    // Empilés, chacune défilée de son côté : le contenu de chaque carte va dans l'autre.
    let entrer = r#"{ choisir = "Captures" }, { touche = "Entree" }"#;
    let (haut, bas) = (molette(GAUCHE, 300, 610), molette(GAUCHE, 800, 130));
    let echanger = bouton(ECHANGER_EMPILES);
    let rendre = |suite: &[&str]| {
        let debut = [F10, TAB, entrer, &haut, &bas];
        let gestes = [&debut, suite, &[loin]].concat();
        let (image, _) = rendu_de(&essai, "defile", (960, 1030), &fichiers, &gestes);
        // Les lignes de la carte du haut, et celles de la carte du bas, 533 px dessous.
        [122, 655].map(|y| image.zone(y, y + 280, 66, 950))
    };
    let ([h, b], [h2, b2]) = (rendre(&[]), rendre(&[&echanger]));
    assert!(h != b, "les deux listes se ressemblent");
    assert!(h == b2, "la longue a bougé");
    assert!(b == h2, "la courte a bougé");
}

/// Le clic droit sur la première ligne (`Captures`), puis « Ouvrir dans l'autre panneau », sa
/// troisième ligne : le menu a une abscisse `x`, et son haut est à `menu`.
fn ouvrir_en_face(x: u32, menu: u32) -> String {
    format!(
        r#"{{ clic = [{GAUCHE}.0, {LIGNE_1}.0], bouton = "droit" }}, {}"#,
        clic(x, menu + 7 + 75)
    )
}

#[test]
fn ouvrir_en_face_depuis_le_simple_ouvre_le_double() {
    let essai = Essai::nouveau();
    let ouvrir = ouvrir_en_face(GAUCHE + 60, LIGNE_1);
    let (_, journal) = rendu(&essai, "en-face", &[&ouvrir]);
    attendre(&journal, &[(PREMIER_ACTIF, ""), (SECOND, "Captures")]);
    // En double, le panneau d'en face y va, et l'actif reste.
    let photos = format!(
        r#"{F10}, {}, {{ choisir = "Photos" }}, {{ touche = "Entree" }}, {TAB}"#,
        clic(DROITE, LIGNE_1)
    );
    let (_, journal) = rendu(&essai, "en-face", &[&photos, &ouvrir]);
    attendre(&journal, &[(PREMIER_ACTIF, ""), (SECOND, "Captures")]);
    // Sans la place des deux, celui qui s'ouvre se montre (R671).
    // Le menu s'y retourne vers la gauche, et remonte jusqu'en haut.
    let ouvrir = ouvrir_en_face(GAUCHE - 60, 8);
    let (_, journal) = rendu_de(&essai, "en-face", (640, 400), FICHIERS, &[&ouvrir]);
    attendre(&journal, &[(PREMIER, ""), (SECOND_ACTIF, "Captures")]);
}

/// Une touche plus large que la colonne ne déborde pas sur le panneau d'à côté : le pont est comme sans touche (R2908).
#[test]
fn une_touche_trop_large_pour_le_pont_ne_s_y_montre_pas() {
    let essai = Essai::nouveau();
    let avec = |copier: &str| {
        let fichiers = format!(
            "{FICHIERS}reglages = '''\n[raccourcis]\nonglet_suivant = 'Ctrl+Page suiv.'\ncopier_en_face = \"{copier}\"\n'''\n"
        );
        rendu_de(&essai, "touche-large", LARGE, &fichiers, &[F10, NOTES]).0
    };
    let sans = avec("");
    assert!(avec("F6").pixels != sans.pixels);
    for large in ["Ctrl+Maj+D", "Ctrl+Maj+Page suiv."] {
        assert!(avec(large).pixels == sans.pixels, "{large}");
    }
}
