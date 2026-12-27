//! Ce qui s'écrit se lit aussi une fois dessiné, dans les deux thèmes : une ligne, un lieu, un menu, une boîte et un avis.

use super::lc_du_texte;
use crate::{Essai, Image};

type Zone = (u32, u32, u32, u32);

const TAILLE: (u32, u32) = (1280, 720);
const FICHIERS: &str = r#"
fichiers = ["Photos/", "notes.txt:2048", "Photos de vacances.7z:73400320", "Projet.zip:5242880"]
"#;

/// Chaque texte à son seuil au moins, à deux pixels pour un : l'encre pleine d'un trait fin s'y voit.
fn chacun_se_lit(nom: &str, gestes: &str, textes: &[(&str, Zone, f64)]) {
    chacun_se_lit_dans(
        nom,
        TAILLE,
        &format!("{FICHIERS}gestes = [{gestes}]"),
        textes,
    );
}

fn chacun_se_lit_dans(nom: &str, taille: (u32, u32), scenario: &str, textes: &[(&str, Zone, f64)]) {
    let essai = Essai::nouveau();
    let scenario = essai.scenario_de(nom, taille, scenario);
    for theme in ["sombre", "clair"] {
        let options = ["--theme", theme, "--echelle", "2"];
        let rendu = essai.rendre(&scenario, &format!("{nom}-{theme}.png"), &options);
        rendu.reussi();
        let image = Image::lire(&rendu.image);
        for &(ou, (gauche, haut, droite, bas), voulu) in textes {
            let lu = lc_du_texte(&image, (gauche * 2, haut * 2, droite * 2, bas * 2));
            assert!(lu >= voulu, "{theme}, {ou} : Lc {lu:.1} pour {voulu}");
        }
    }
}

#[test]
fn une_ligne_se_lit() {
    let gestes = r#"{ choisir = "Projet.zip" }, { survol = [300.0, 168.0] }, { attendre = 300 }"#;
    let textes = [
        ("en-tête", (690, 93, 740, 111), 75.0),
        ("nom au repos", (109, 129, 160, 147), 75.0),
        ("date au repos", (690, 129, 760, 147), 75.0),
        ("nom survolé", (109, 159, 170, 177), 75.0),
        ("date survolée", (690, 159, 760, 177), 75.0),
        ("pictogramme survolé", (82, 159, 98, 177), 60.0),
        ("nom choisi", (109, 219, 170, 237), 75.0),
        ("type choisi", (796, 219, 870, 237), 75.0),
        ("pictogramme choisi", (82, 219, 98, 237), 60.0),
        ("Couper", (251, 682, 296, 702), 75.0),
        ("Coller, éteint", (394, 682, 440, 702), 60.0),
        ("la place libre", (1034, 682, 1112, 702), 75.0),
    ];
    chacun_se_lit("ligne", gestes, &textes);
}

/// Le survol fonce le boîtier, déjà plus foncé que la liste : c'est là qu'une famille se perd d'abord.
#[test]
fn un_lieu_survole_se_voit() {
    for (nom, y) in [
        ("documents", 136),
        ("images", 172),
        ("sons", 208),
        ("projets", 244),
    ] {
        let gestes = format!("{{ survol = [28.0, {y}.0] }}, {{ attendre = 300 }}");
        chacun_se_lit(nom, &gestes, &[(nom, (18, y - 10, 38, y + 10), 60.0)]);
    }
}

#[test]
fn un_menu_se_lit() {
    let gestes =
        r#"{ clic = [300.0, 168.0], bouton = "droit" }, { attendre = 300 }, { touche = "Bas" }"#;
    let textes = [
        ("la ligne sous la main", (341, 180, 381, 200), 75.0),
        ("sa touche", (493, 184, 531, 196), 75.0),
        ("une ligne au repos", (341, 251, 390, 271), 75.0),
        ("sa touche au repos", (497, 255, 531, 267), 75.0),
        ("Supprimer", (341, 341, 405, 361), 75.0),
        ("son pictogramme", (317, 342, 334, 360), 60.0),
    ];
    chacun_se_lit("menu", gestes, &textes);
}

#[test]
fn une_boite_se_lit() {
    let gestes =
        r#"{ choisir = "notes.txt" }, { touche = "Suppr", maj = true }, { attendre = 300 }"#;
    let textes = [
        ("le titre", (506, 328, 776, 348), 75.0),
        ("son pictogramme", (478, 328, 498, 348), 60.0),
        ("la phrase", (476, 361, 830, 381), 75.0),
        ("Annuler", (680, 400, 728, 418), 75.0),
        ("Supprimer", (783, 400, 846, 418), 75.0),
    ];
    chacun_se_lit("boite", gestes, &textes);
}

#[test]
fn un_avis_se_lit() {
    let gestes = r#"{ archive = "liens" }, { choisir = "Photos de vacances.7z" }, { action = "extraire" },
  { attendre = 300 }"#;
    let textes = [
        ("l'avis", (755, 676, 1030, 707), 75.0),
        ("Annuler", (1060, 683, 1104, 701), 75.0),
    ];
    chacun_se_lit("avis", gestes, &textes);
}

/// Une page, sa deuxième fiche choisie.
const FICHES: &str = r#"
assistants = ["claude_code"]
fichiers = ["t/un/Cargo.toml:9", "t/deux/go.mod:9"]
pages = { projets = ["t/un/", "t/deux/"] }
session = [{ rangees = [{ onglets = [{ page = "projets" }] }] }]
"#;

/// Le bouton d'une fiche survolée prend le voile à sa place : deux voiles effaceraient son pictogramme.
#[test]
fn le_bouton_d_une_fiche_se_voit() {
    for (nom, x, presse) in [
        ("survole", 464, false),
        ("presse", 464, true),
        ("choisie", 802, true),
    ] {
        let appui = match presse {
            true => format!("{{ appui = [{x}.0, 173.0] }}, "),
            false => String::new(),
        };
        let gestes = format!(
            "gestes = [{{ choisir = \"t/deux\" }}, {{ survol = [{x}.0, 173.0] }}, {appui}{{ attendre = 300 }}]"
        );
        let zones = [(nom, (x - 8, 165, x + 8, 181), 60.0)];
        chacun_se_lit_dans(nom, (1920, 1030), &format!("{FICHES}{gestes}"), &zones);
    }
}

/// Éteint, il ne prend aucun voile : la fiche garde le sien.
#[test]
fn un_bouton_eteint_laisse_son_voile_a_la_fiche() {
    let essai = Essai::nouveau();
    let fond = |nom: &str, x: u32| {
        let scenario = format!(
            r#"
assistants = ["claude_code"]
fichiers = ["t/un/Cargo.toml:9"]
pages = {{ projets = ["t/un/", "\\\\nas\\partage\\Archives/"] }}
session = [{{ rangees = [{{ onglets = [{{ page = "projets" }}] }}] }}]
gestes = [{{ survol = [{x}.0, 173.0] }}, {{ attendre = 300 }}]
"#
        );
        let scenario = essai.scenario_de(nom, (1920, 1030), &scenario);
        essai
            .image(&scenario, &format!("{nom}.png"))
            .pixel(840, 110)
    };
    let survolee = fond("fiche", 700);
    assert_ne!(survolee, fond("ailleurs", 1200));
    assert_eq!(survolee, fond("bouton", 830));
}

/// Deux panneaux comparés, celui de gauche actif : chaque `seul.*` n'est que d'un côté.
#[test]
fn un_element_different_et_survole_se_lit() {
    let scenario = r#"
fichiers = ["Copie/a.txt:9", "Jeu/a.txt:9", "Jeu/seul.json:20", "Jeu/seul.godot:20", "Copie/seul.txt:20"]
gestes = [{ touche = "F10" }, { touche = "Tab" }, { choisir = "Copie" }, { touche = "Entree" }, { touche = "Tab" },
  { choisir = "Jeu" }, { touche = "Entree" }, { clic = [1066.0, 550.0] }, { attendre = 300 }, { survol = [X.0, Y.0] },
  { attendre = 300 }]
"#;
    // Le dernier dans le panneau inactif, au pictogramme éteint.
    for (nom, x, y) in [
        ("godot", 237, 168),
        ("json", 237, 198),
        ("inactif", 1115, 168),
    ] {
        let zones = [
            ("son pictogramme", (x, y - 8, x + 18, y + 8), 60.0),
            ("son nom", (x + 31, y - 9, x + 78, y + 9), 75.0),
        ];
        let scenario =
            (scenario.replace("X.0", &format!("{}.0", x + 260))).replace("Y.0", &format!("{y}.0"));
        chacun_se_lit_dans(nom, (1920, 1030), &scenario, &zones);
    }
}

/// Dans une rangée de choix, le pris a le trait de la sélection ; celui que le pointeur survole, non.
#[test]
fn le_choix_pris_ne_ressemble_pas_au_survole() {
    let recherche = |x: f32, y: f32| {
        format!(
            "fichiers = [\"voyage.txt:20\"]\ngestes = [{{ touche = \"f\", ctrl = true }}, {{ saisie = \"voyage\" }}, \
             {{ attendre = 300 }}, {{ survol = [{x}, {y}] }}, {{ attendre = 300 }}]"
        )
    };
    let jeux = r#"
fichiers = ["t/un/a.exe:9"]
pages = { jeux = ["t/un/"] }
session = [{ rangees = [{ onglets = [{ page = "jeux" }] }] }]
gestes = [{ survol = [170.0, 102.0] }, { attendre = 300 }]
"#;
    let rubrique = r#"
fichiers = ["a.txt:9"]
gestes = [{ touche = ",", ctrl = true }, { survol = [400.0, 206.0] }, { attendre = 300 }]
"#;
    let essai = Essai::nouveau();
    for (nom, scenario, pris, survole) in [
        ("vue", recherche(1175.0, 692.0), (1142, 680), (1176, 680)),
        ("portee", recherche(972.0, 64.0), (922, 52), (972, 52)),
        ("ordre", jeux.to_owned(), (100, 91), (150, 91)),
        ("rubrique", rubrique.to_owned(), (400, 153), (400, 189)),
    ] {
        let scenario = essai.scenario_de(nom, TAILLE, &scenario);
        for (theme, trait_) in [("sombre", 0xC6CCD4), ("clair", 0x5A616B)] {
            let rendu = essai.rendre(
                &scenario,
                &format!("{nom}-{theme}.png"),
                &["--theme", theme],
            );
            rendu.reussi();
            let image = Image::lire(&rendu.image);
            let vus = [pris, survole].map(|(x, y)| image.pixel(x, y) == trait_);
            assert_eq!(vus, [true, false], "{nom}, {theme}");
        }
    }
}

/// Une version est prête, et une opération la retient : tout ce qui se dit d'elle, bouton éteint compris.
const PRETE: &str = r#"
fichiers = ["notes.txt:2048"]
mise_a_jour = { etat = "prete", minutes = 12 }
licences = "Texte des licences"
operations = "retenues"
"#;
const RETENUE: &str = r#"{ choisir = "notes.txt" }, { touche = "Suppr" }"#;
const LOIN: &str = "{ survol = [5.0, 5.0] }, { attendre = 300 }";

#[test]
fn a_propos_se_lit() {
    let reglages = "{ touche = \",\", ctrl = true }, { clic = [382.0, 386.0] }";
    let scenario = format!("{PRETE}gestes = [{RETENUE}, {reglages}, {LOIN}]");
    let textes = [
        ("la version", (537, 163, 597, 183), 75.0),
        ("où elle en est", (537, 185, 825, 201), 75.0),
        ("pourquoi pas maintenant", (537, 222, 675, 239), 75.0),
        ("Redémarrer Récif, éteint", (883, 194, 981, 210), 75.0),
        ("son pictogramme", (506, 193, 524, 211), 60.0),
        ("la dernière recherche", (537, 277, 742, 294), 75.0),
        ("Chercher maintenant", (861, 268, 981, 284), 75.0),
        ("la version de Slint", (555, 477, 625, 503), 75.0),
        ("l'adresse du code", (537, 546, 692, 563), 75.0),
        ("les licences", (537, 601, 722, 618), 75.0),
    ];
    chacun_se_lit_dans("a-propos", TAILLE, &scenario, &textes);
}

#[test]
fn une_version_prete_se_lit() {
    let textes = [
        ("la version", (15, 774, 118, 792), 75.0),
        ("pourquoi pas maintenant", (15, 793, 153, 808), 75.0),
        ("Redémarrer Récif, éteint", (23, 819, 114, 834), 75.0),
    ];
    let scenario = format!("{PRETE}gestes = [{RETENUE}, {LOIN}]");
    chacun_se_lit_dans("retenue", (1440, 900), &scenario, &textes);

    let prete = PRETE.replace("operations = \"retenues\"\n", "");
    let allume = [("Redémarrer Récif", (23, 819, 114, 834), 75.0)];
    chacun_se_lit_dans(
        "prete",
        (1440, 900),
        &format!("{prete}gestes = [{LOIN}]"),
        &allume,
    );
    // Sous le pointeur, et sans la place de la ligne.
    let survol = "gestes = [{ survol = [28.0, 726.0] }, { attendre = 300 }]";
    let rail = [
        ("son pictogramme", (19, 717, 37, 735), 60.0),
        ("son infobulle", (63, 718, 252, 735), 75.0),
    ];
    chacun_se_lit_dans("rail", (1280, 800), &format!("{prete}{survol}"), &rail);
    // Retenu, il porte la raison : il se voit aussi bien.
    let retenu =
        format!("{PRETE}gestes = [{RETENUE}, {{ survol = [28.0, 726.0] }}, {{ attendre = 300 }}]");
    chacun_se_lit_dans("rail-retenu", (1280, 800), &retenu, &rail);
}

#[test]
fn les_licences_se_lisent() {
    let gestes = r#"{ touche = ",", ctrl = true }, { clic = [382.0, 386.0] }, { touche = "Tab" }, { touche = "Fin" },
  { touche = "Entree" }"#;
    let scenario = format!("{PRETE}gestes = [{gestes}, {LOIN}]");
    let textes = [
        ("le titre", (365, 97, 423, 115), 75.0),
        ("le texte", (376, 134, 510, 152), 75.0),
    ];
    chacun_se_lit_dans("licences", TAILLE, &scenario, &textes);
}
