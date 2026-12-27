//! Les deux panneaux (F10) : ce qui va à l'un ou à l'autre. Le journal dit, à la fin d'un rendu, le
//! dossier de chaque onglet, son côté et le panneau actif.
//!
//! À 1920 × 1030, aperçu fermé, les cartes vont de 220 à 1034 px et de 1098 à 1912 px ; dans l'une
//! et l'autre, les lignes font 30 px, la première vers y = 137.

use super::*;

mod champs;
pub(super) mod coin;
mod comparer;
mod eteint;
mod fin;
mod menus;
mod pont;
mod profonde;
mod sur_disque;

/// Trois lignes de chaque côté : `Captures/`, `Photos/`, `notes.txt`.
const FICHIERS: &str = "fichiers = [\"Captures/\", \"Captures/capture.png:812345\", \"Photos/\", \
                        \"notes.txt:2048\"]\n";
/// La taille d'une fenêtre où les deux panneaux sont côte à côte.
const LARGE: (u32, u32) = (1920, 1030);
const LIGNE_1: u32 = 137;
const LIGNE_3: u32 = 197;
/// Une abscisse dans la colonne Nom de chaque panneau.
const GAUCHE: u32 = 420;
const DROITE: u32 = 1300;

pub(super) const F10: &str = r#"{ touche = "F10" }"#;

pub(super) fn clic(x: u32, y: u32) -> String {
    format!("{{ clic = [{x}.0, {y}.0] }}")
}

/// Le second panneau ouvert, sur `Captures`, et actif.
pub(super) fn captures_a_droite() -> String {
    format!(
        r#"{F10}, {}, {{ touche = "Entree" }}"#,
        clic(DROITE, LIGNE_1)
    )
}

/// Un rendu de [`FICHIERS`] à [`LARGE`], après `gestes`.
pub(super) fn rendu(essai: &Essai, nom: &str, gestes: &[&str]) -> (Image, String) {
    rendu_de(essai, nom, LARGE, FICHIERS, gestes)
}

/// Rend `fichiers` à `taille` après `gestes` ; rend l'image et les lignes de journal de ce rendu.
fn rendu_de(
    essai: &Essai,
    nom: &str,
    taille: (u32, u32),
    fichiers: &str,
    gestes: &[&str],
) -> (Image, String) {
    let contenu = format!("{fichiers}gestes = [{}]", gestes.join(", "));
    let rendu = essai.rendre(
        &essai.scenario_de(nom, taille, &contenu),
        &format!("{nom}.png"),
        &[],
    );
    rendu.reussi();
    // Le journal de l'essai est ouvert en ajout : la fin est à ce rendu.
    let debut = rendu.journal.rfind("Rendu de ").unwrap();
    (Image::lire(&rendu.image), rendu.journal[debut..].to_owned())
}

/// Chaque onglet à la fin du rendu : ce qui le situe, puis le nom de son dossier (vide pour le
/// dossier d'essai).
fn onglets(journal: &str) -> Vec<(String, String)> {
    let essai = |chemin: &str| {
        let reste = chemin.rsplit_once(r"recif-rendu\").unwrap().1;
        let dossier = reste.split_once('\\').map_or("", |(_, dossier)| dossier);
        dossier.to_owned()
    };
    journal
        .lines()
        .filter_map(|l| l.split_once("Onglet ")?.1.split_once(" : "))
        .map(|(ou, chemin)| (ou.to_owned(), essai(chemin)))
        .collect()
}

/// Vérifie les onglets à la fin du rendu.
#[track_caller]
pub(super) fn attendre(journal: &str, attendus: &[(&str, &str)]) {
    let vus = onglets(journal);
    let vus: Vec<(&str, &str)> = vus.iter().map(|(o, d)| (&o[..], &d[..])).collect();
    assert_eq!(vus, attendus, "journal :\n{journal}");
}

const PREMIER: &str = "1 (montré) du premier panneau";
const PREMIER_ACTIF: &str = "1 (montré) du premier panneau (actif)";
const SECOND: &str = "1 (montré) du second panneau";
const SECOND_ACTIF: &str = "1 (montré) du second panneau (actif)";

/// La carte de gauche, puis celle de droite, sous leur barre d'adresse.
fn cartes(image: &Image) -> [Vec<u8>; 2] {
    [(221, 1033), (1099, 1911)].map(|(gauche, droite)| image.zone(90, 1020, gauche, droite))
}

#[test]
fn f10_ouvre_puis_referme_le_second_panneau() {
    let essai = Essai::nouveau();
    let (simple, journal) = rendu(&essai, "f10", &[r#"{ attendre = 0 }"#]);
    attendre(&journal, &[("1 (montré)", "")]);
    let (ouvert, journal) = rendu(&essai, "f10", &[F10]);
    attendre(&journal, &[(PREMIER_ACTIF, ""), (SECOND, "")]);
    let [gauche, droite] = cartes(&ouvert);
    assert!(
        gauche != cartes(&simple)[0],
        "la carte n'a pas laissé de place"
    );
    // Entre les deux cartes, le fond de la fenêtre.
    assert_eq!(ouvert.pixel(1066, 300), BOITIER_SOMBRE);
    assert!(droite.iter().any(|&o| o > 0x80), "rien à droite");
    let (referme, journal) = rendu(&essai, "f10", &[F10, F10]);
    attendre(&journal, &[("1 (montré)", "")]);
    assert!(
        referme.pixels == simple.pixels,
        "refermé, tout n'est pas revenu"
    );
}

#[test]
fn un_clic_dans_l_autre_panneau_l_active_et_choisit() {
    let essai = Essai::nouveau();
    let captures = captures_a_droite();
    let suppr = r#"{ touche = "Suppr" }"#;
    // Du second au premier, puis l'inverse : un seul clic choisit, et Suppr vise ce choix.
    let (_, journal) = rendu(
        &essai,
        "clic-en-face",
        &[&captures, &clic(GAUCHE, LIGNE_3), suppr],
    );
    attendre(&journal, &[(PREMIER_ACTIF, ""), (SECOND, "Captures")]);
    let vues = operations(&journal);
    assert!(
        vues.len() == 1 && vues[0].contains(r"clic-en-face\\notes.txt"),
        "{vues:?}"
    );
    let (_, journal) = rendu(
        &essai,
        "clic-en-face",
        &[
            &captures,
            &clic(GAUCHE, LIGNE_3),
            &clic(DROITE, LIGNE_1),
            suppr,
        ],
    );
    attendre(&journal, &[(PREMIER, ""), (SECOND_ACTIF, "Captures")]);
    let vues = operations(&journal);
    assert!(
        vues.len() == 1 && vues[0].contains(r"Captures\\capture.png"),
        "{vues:?}"
    );
}

#[test]
fn tout_appui_dans_un_panneau_l_active() {
    let essai = Essai::nouveau();
    let points = [
        ("le vide de sa liste", 1300, 600),
        ("le vide de sa barre du bas", 1500, 1002),
        ("un bouton éteint de son adresse", 1123, 64),
        ("son onglet", 1130, 22),
        ("l'en-tête d'une colonne", 1140, 101),
    ];
    for (quoi, x, y) in points {
        let (_, journal) = rendu(&essai, "appuis", &[F10, &clic(x, y)]);
        assert_eq!(
            onglets(&journal)[1].0,
            SECOND_ACTIF,
            "{quoi} ({x}, {y})\n{journal}"
        );
    }
    // Le clic droit aussi : son menu agit dans ce panneau.
    let droit = format!(r#"{{ clic = [{DROITE}.0, 600.0], bouton = "droit" }}"#);
    let (_, journal) = rendu(&essai, "appuis", &[F10, &droit]);
    assert_eq!(onglets(&journal)[1].0, SECOND_ACTIF, "{journal}");
    // Le survol et la molette, non.
    let molette = format!("{{ molette = [{DROITE}.0, 600.0, -60.0] }}");
    let (_, journal) = rendu(&essai, "appuis", &[F10, &molette]);
    assert_eq!(onglets(&journal)[0].0, PREMIER_ACTIF, "{journal}");
}

#[test]
fn la_molette_defile_l_autre_panneau_sans_l_activer() {
    let essai = Essai::nouveau();
    let noms: Vec<String> = (0..80)
        .map(|i| format!("\"f{i:02}.txt:{}\"", 100 + i))
        .collect();
    let fichiers = format!("fichiers = [{}]\n", noms.join(", "));
    let molette = format!("{{ molette = [{DROITE}.0, 600.0, -300.0] }}");
    let survol = format!("{{ survol = [{DROITE}.0, 600.0] }}");
    let rendre = |gestes: &[&str]| rendu_de(&essai, "molette-en-face", LARGE, &fichiers, gestes);
    let (avant, _) = rendre(&[F10, &survol]);
    let (apres, journal) = rendre(&[F10, &molette]);
    attendre(&journal, &[(PREMIER_ACTIF, ""), (SECOND, "")]);
    assert!(
        cartes(&apres)[0] == cartes(&avant)[0],
        "l'actif a changé d'aspect"
    );
    assert!(cartes(&apres)[1] != cartes(&avant)[1], "rien n'a défilé");
    // La place où l'on était reste à chacun en passant de l'un à l'autre.
    let tab = r#"{ touche = "Tab" }"#;
    let (retour, journal) = rendre(&[F10, &molette, tab, tab]);
    attendre(&journal, &[(PREMIER_ACTIF, ""), (SECOND, "")]);
    assert!(
        cartes(&retour) == cartes(&apres),
        "Tab a déplacé une des listes"
    );
}

#[test]
fn coller_et_nouveau_dossier_vont_a_l_actif() {
    let essai = Essai::nouveau();
    let captures = captures_a_droite();
    let agir = [
        r#"{ presse_papiers = ["notes.txt"] }"#,
        r#"{ touche = "V", ctrl = true }"#,
        r#"{ touche = "N", ctrl = true, maj = true }"#,
    ];
    for (retour, dans_captures) in [("", true), (r#"{ touche = "Tab" }, "#, false)] {
        let debut = format!("{captures}, {retour}{}", agir[0]);
        let (_, journal) = rendu(&essai, "vers-l-actif", &[&debut, agir[1], agir[2]]);
        let vues = operations(&journal);
        assert_eq!(vues.len(), 2, "coller et créer : {vues:?}");
        for vue in vues {
            assert_eq!(vue.contains("Captures"), dans_captures, "{vue}");
        }
    }
}

#[test]
fn un_depot_en_face_n_active_pas() {
    let essai = Essai::nouveau();
    let captures = captures_a_droite();
    let (_, journal) = rendu(
        &essai,
        "depot-en-face",
        &[
            &captures,
            r#"{ touche = "Tab" }"#,
            r#"{ depot = [1300.0, 500.0] }"#,
        ],
    );
    attendre(&journal, &[(PREMIER_ACTIF, ""), (SECOND, "Captures")]);
    let vues = operations(&journal);
    assert!(
        vues.len() == 1 && vues[0].contains(r"depot-en-face\\Captures"),
        "{vues:?}"
    );
}

#[test]
fn l_apercu_suit_le_panneau_actif() {
    let essai = Essai::avec_apercu();
    let choisir = format!(r#"{F10}, {{ choisir = "notes.txt" }}"#);
    // L'aperçu ouvert, la seconde carte est entre 866 et 1444 px, lui à sa droite.
    let en_face = clic(1000, LIGNE_1);
    let apercu = |gestes: &[&str]| {
        let (image, _) = rendu(&essai, "apercu-en-face", gestes);
        image.zone(45, 1020, 1456, 1910)
    };
    let premier = apercu(&[&choisir]);
    assert!(
        apercu(&[&choisir, &en_face]) != premier,
        "l'aperçu n'a pas suivi"
    );
    assert!(
        apercu(&[&choisir, &en_face, r#"{ touche = "Tab" }"#]) == premier,
        "l'aperçu n'est pas revenu au premier"
    );
}

#[test]
fn ce_qui_arrive_se_choisit_dans_un_seul_panneau() {
    let essai = Essai::nouveau();
    let depot = "{ depot = [1300.0, 600.0] }";
    let arrive = r#"{ apparait = "photo.jpg:1000" }"#;
    let (tab, suppr) = (r#"{ touche = "Tab" }"#, r#"{ touche = "Suppr" }"#);
    // L'actif est ailleurs : le panneau d'en face, qui montre le dossier du dépôt, choisit.
    let ailleurs = r#"{ choisir = "Captures" }, { touche = "Entree" }"#;
    let (_, journal) = rendu(
        &essai,
        "arrivee",
        &[F10, ailleurs, depot, tab, arrive, suppr],
    );
    let vues = operations(&journal);
    assert!(
        vues.len() == 2 && vues[1].contains(r"arrivee\\photo.jpg"),
        "{vues:?}"
    );
    // Les deux montrent le dossier : l'actif seul choisit, même si le dépôt visait l'autre.
    let (_, journal) = rendu(&essai, "arrivee", &[F10, depot, arrive, suppr]);
    assert_eq!(operations(&journal).len(), 2, "{journal}");
    let (_, journal) = rendu(&essai, "arrivee", &[F10, depot, arrive, tab, suppr]);
    assert_eq!(operations(&journal).len(), 1, "{journal}");
}

#[test]
fn le_bouton_precedent_de_la_souris_vise_le_panneau_survole() {
    let essai = Essai::nouveau();
    let captures = captures_a_droite();
    let precedent = r#"{ souris = "precedent" }"#;
    let survol = |x: u32| format!("{{ survol = [{x}.0, 600.0] }}");
    let tab = r#"{ touche = "Tab" }"#;
    // Le premier est actif ; le pointeur est à droite : le second recule et devient l'actif.
    let (_, journal) = rendu(
        &essai,
        "souris-en-face",
        &[&captures, tab, &survol(DROITE), precedent],
    );
    attendre(&journal, &[(PREMIER, ""), (SECOND_ACTIF, "")]);
    // Le pointeur à gauche : le second ne bouge pas.
    let (_, journal) = rendu(
        &essai,
        "souris-en-face",
        &[&captures, &survol(GAUCHE), precedent],
    );
    attendre(&journal, &[(PREMIER_ACTIF, ""), (SECOND, "Captures")]);
}

/// Le champ de recherche du second panneau : son bord et son texte.
fn champ_du_second(image: &Image) -> Vec<u8> {
    image.zone(46, 82, 1215, 1780)
}

#[test]
fn la_recherche_d_un_panneau_rouvert_n_a_pas_le_clavier() {
    let essai = Essai::nouveau();
    let (au_second, tab) = (clic(1300, 900), r#"{ touche = "Tab" }"#);
    let recherche = [F10, &au_second, r#"{ saisie = "note" }"#];
    let suite = |gestes: &[&str]| rendu(&essai, "recherche", &[&recherche[..], gestes].concat());
    let (tenu, _) = suite(&[]);
    let (rouvert, _) = suite(&[F10, F10]);
    // Le clavier tapé là va au premier, l'actif : le champ d'en face ne bouge pas.
    let (tape, _) = suite(&[F10, F10, r#"{ saisie = "n" }"#]);
    assert!(champ_du_second(&tape) == champ_du_second(&rouvert));
    let premier = |image: &Image| image.zone(46, 1020, 221, 1033);
    assert!(
        premier(&tape) != premier(&rouvert),
        "le premier n'a rien reçu"
    );
    // Ni curseur de texte, ni bord allumé : comme le champ quitté par un clic en face.
    let (quitte, _) = suite(&[&clic(600, 900)]);
    assert!(
        champ_du_second(&rouvert) == champ_du_second(&quitte),
        "curseur resté"
    );
    let bord = |image: &Image| image.pixel(1500, 47);
    let (ferme, _) = rendu(&essai, "recherche", &[F10]);
    assert_ne!(bord(&tenu), bord(&ferme));
    assert_eq!(bord(&rouvert), bord(&ferme), "bord allumé");
    // Le panneau redevenu actif : son bord le dit de nouveau.
    let (repris, _) = suite(&[F10, F10, tab]);
    assert_eq!(bord(&repris), bord(&tenu));
}
