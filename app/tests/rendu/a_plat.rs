//! La vue à plat d'un dossier, par l'option de son menu : ce que visent les actions, ce qui s'éteint.
//! Trois fichiers y ont le même nom, dans trois dossiers.

use super::double::{F10, clic};
use super::*;

const TAILLE: (u32, u32) = (640, 400);
/// Aux deux panneaux côte à côte ; le pont est entre les deux.
const LARGE: (u32, u32) = (1920, 1030);
const FICHIERS: &str = r#"fichiers = ["note.txt:10", "Été/note.txt:20", "Été/Deux/plan.txt:30", "Hiver/note.txt:40"]
"#;
const D_ETE: &str = r"{ choisir = 'Été\note.txt' }";
const D_HIVER: &str = r"{ ajouter = 'Hiver\note.txt' }";

/// L'option, dernière ligne du menu des options, dont le bouton est au bout de la barre du bas.
fn a_plat((largeur, hauteur): (u32, u32)) -> String {
    let bouton = clic(largeur - 31, hauteur - 29);
    format!(
        r#"{bouton}, {{ touche = "Fin" }}, {{ touche = "Espace" }}, {{ touche = "Echap" }},
           {{ survol = [-1.0, -1.0] }}"#
    )
}

/// Le rendu, à `taille`, des gestes faits une fois le dossier à plat, et les lignes de son journal.
fn rendre(taille: (u32, u32), reglages: &str, gestes: &[&str]) -> (Image, String) {
    let essai = Essai::nouveau();
    let gestes = gestes.join(", ");
    let contenu = format!(
        "{FICHIERS}{reglages}gestes = [{}, {gestes}]",
        a_plat(taille)
    );
    let rendu = essai.rendre(
        &essai.scenario_de("plat", taille, &contenu),
        "plat.png",
        &[],
    );
    rendu.reussi();
    (Image::lire(&rendu.image), rendu.journal)
}

/// Deux panneaux à [`LARGE`] : le dossier d'essai, actif, face à `Hiver`.
fn hiver_en_face() -> String {
    let (hiver, premier) = (clic(1300, 167), clic(420, 900));
    format!(r#"{F10}, {hiver}, {{ touche = "Entree" }}, {premier}"#)
}

/// Le premier de ces deux panneaux à plat : sa carte finit à 1034 px.
fn a_plat_a_gauche() -> String {
    a_plat((1034, LARGE.1 - 8))
}

/// Le journal de ces gestes, à deux panneaux : le premier, actif, à plat, face à `Hiver`.
fn en_deux_panneaux(gestes: &str) -> String {
    let essai = Essai::nouveau();
    let contenu = format!(
        "{FICHIERS}gestes = [{}, {}, {gestes}]",
        hiver_en_face(),
        a_plat_a_gauche()
    );
    let scenario = essai.scenario_de("plat", LARGE, &contenu);
    let rendu = essai.rendre(&scenario, "plat.png", &[]);
    rendu.reussi();
    rendu.journal
}

/// Les chemins que cite une ligne du journal, depuis le dossier d'essai.
pub(super) fn chemins(ligne: &str) -> Vec<String> {
    (ligne.split(r"recif-rendu\\plat").skip(1))
        .map(|reste| {
            let chemin = reste.split('"').next().unwrap_or_default();
            chemin.trim_start_matches('\\').replace(r"\\", r"\")
        })
        .collect()
}

#[track_caller]
pub(super) fn une_operation(journal: &str) -> &str {
    let operations = operations(journal);
    assert_eq!(operations.len(), 1, "journal :\n{journal}");
    operations[0]
}

#[test]
fn supprimer_a_plat_vise_les_vrais_chemins() {
    let suppr = r#"{ touche = "Suppr" }"#;
    let (_, journal) = rendre(TAILLE, "", &[D_ETE, D_HIVER, suppr]);
    let operation = une_operation(&journal);
    assert!(operation.contains("Corbeille"), "{operation}");
    assert_eq!(chemins(operation), [r"Été\note.txt", r"Hiver\note.txt"]);

    // Pour de bon, la boîte confirmée.
    let maj_suppr = r#"{ touche = "Suppr", maj = true }"#;
    let oui = r#"{ attendre = 500 }, { touche = "Tab" }, { touche = "Entree" }"#;
    let (_, journal) = rendre(TAILLE, "", &[D_ETE, maj_suppr, oui]);
    let operation = une_operation(&journal);
    assert!(operation.contains("Supprimer"), "{operation}");
    assert_eq!(chemins(operation), [r"Été\note.txt"]);
}

#[test]
fn la_boite_de_maj_suppr_survit_a_une_relecture_a_plat() {
    let ouvrir = r#"{ touche = "Suppr", maj = true }"#;
    // Un dossier renommé par un autre programme fait relire, 2 s après la dernière lecture au plus tôt.
    // L'arrivée, que le rendu attend, vient après ce départ.
    let relire =
        r#"{ renomme = ["Hiver", "Neige"] }, { apparait = "neuf.txt:5" }, { attendre = 2500 }"#;
    let oui = r#"{ attendre = 500 }, { touche = "Tab" }, { touche = "Entree" }"#;
    let (_, journal) = rendre(TAILLE, "", &[D_ETE, ouvrir, relire, oui]);
    let operation = une_operation(&journal);
    assert!(operation.contains("Supprimer"), "{operation}");
    assert_eq!(chemins(operation), [r"Été\note.txt"]);

    // Son fichier parti, elle se ferme : rien ne se supprime.
    let parti = r#"{ renomme = ["Été", "Ailleurs"] }, { apparait = "neuf.txt:5" }"#;
    let (_, journal) = rendre(TAILLE, "", &[D_ETE, ouvrir, parti, oui]);
    assert_eq!(operations(&journal), [""; 0], "journal :\n{journal}");
}

#[test]
fn copier_couper_et_coller_a_plat() {
    let copier = r#"{ touche = "c", ctrl = true }"#;
    let coller = r#"{ touche = "v", ctrl = true }"#;
    // Coller vise le dossier montré, pas celui du fichier choisi.
    let (_, journal) = rendre(TAILLE, "", &[D_ETE, D_HIVER, copier, coller]);
    let operation = une_operation(&journal);
    assert!(operation.contains("Copier"), "{operation}");
    assert_eq!(chemins(operation), [r"Été\note.txt", r"Hiver\note.txt", ""]);
}

#[test]
fn le_glisser_a_plat_donne_les_vrais_chemins() {
    // La deuxième ligne, « note.txt » d'Été, après l'en-tête ; elle emporte celle d'Hiver.
    let glisser = "{ appui = [120.0, 167.0] }, { survol = [120.0, 180.0] }";
    let (_, journal) = rendre(TAILLE, "", &[D_ETE, D_HIVER, glisser]);
    let partis: Vec<&str> = (journal.lines())
        .filter(|l| l.contains("Glisser fictif, rien ne part"))
        .collect();
    assert_eq!(partis.len(), 1, "journal :\n{journal}");
    assert_eq!(chemins(partis[0]), [r"Été\note.txt", r"Hiver\note.txt"]);

    // Son nom change : lui seul ne part pas (R227), un autre du même nom, si.
    let renommer = r#"{ touche = "F2" }, { saisie = "neuf" }"#;
    // Par son icône, à gauche du champ.
    let le_meme = "{ appui = [88.0, 167.0] }, { survol = [88.0, 180.0] }";
    let (_, journal) = rendre(TAILLE, "", &[D_ETE, renommer, le_meme]);
    assert!(journal.contains("Glisser laissé"), "journal :\n{journal}");
    let premiere = "{ appui = [120.0, 137.0] }, { survol = [120.0, 150.0] }";
    let (_, journal) = rendre(TAILLE, "", &[D_ETE, renommer, premiere]);
    assert!(!journal.contains("Glisser laissé"), "journal :\n{journal}");
    let parti = (journal.lines()).find(|l| l.contains("Glisser fictif, rien ne part"));
    assert_eq!(
        parti.map(chemins).unwrap_or_default(),
        ["note.txt"],
        "journal :\n{journal}"
    );
}

#[test]
fn les_programmes_a_plat_recoivent_les_vrais_chemins() {
    let lances = |touches: &str| {
        let (_, journal) = rendre(TAILLE, "", &[D_HIVER, touches]);
        let lignes = journal.lines().filter(|l| l.contains("rien n'est lancé"));
        lignes.flat_map(chemins).collect::<Vec<_>>()
    };
    assert_eq!(lances(r#"{ touche = "Entree" }"#), [r"Hiver\note.txt"]);
    // Claude Code va au dossier montré, comme pour tout fichier choisi (R61).
    assert_eq!(lances(r#"{ touche = "F12" }"#), [""]);
    assert_eq!(
        lances(r#"{ touche = "Entree", alt = true }"#),
        [r"Hiver\note.txt"]
    );
}

#[test]
fn deux_memes_noms_de_deux_dossiers_ne_se_genent_pas() {
    let reelles = "operations = \"reelles\"\n";
    // Celui d'Hiver seul change de nom, et reste dans son dossier.
    let renommer = r#"{ touche = "F2" }, { saisie = "neuf" }, { touche = "Entree" }"#;
    let (image, journal) = rendre(TAILLE, reelles, &[D_HIVER, renommer]);
    let restent: Vec<&str> = (journal.lines())
        .filter_map(|l| Some(l.split_once("Sur le disque : ")?.1))
        .collect();
    for fichier in [
        "note.txt (10)",
        r"Hiver\neuf.txt (40)",
        r"Été\note.txt (20)",
        r"Été\Deux\plan.txt (30)",
    ] {
        assert!(restent.contains(&fichier), "{fichier} manque : {restent:?}");
    }
    assert_eq!(restent.len(), 4, "{restent:?}");
    // Il reste choisi : la barre dit un choix, comme avant le renommage.
    let (choisi, _) = rendre(TAILLE, "", &[D_HIVER]);
    let etat = |image: &Image| image.zone(360, 376, 300, 470);
    assert!(
        etat(&image) == etat(&choisi),
        "le renommé n'est plus choisi"
    );
}

#[test]
fn copier_en_face_deux_memes_noms_vise_le_dossier_montre() {
    // En face, le dossier Hiver ; ici, à plat, les notes de la racine et d'Été.
    let vers = en_deux_panneaux(
        r#"{ choisir = "note.txt" }, { ajouter = 'Été\note.txt' }, { touche = "F7" }"#,
    );
    assert_eq!(
        chemins(une_operation(&vers)),
        ["note.txt", r"Été\note.txt", "Hiver"]
    );
    // De l'autre côté, F8 vers le panneau à plat : son dossier montré.
    let vers = en_deux_panneaux(&format!(
        r#"{}, {{ choisir = "note.txt" }}, {{ touche = "F8" }}"#,
        clic(1300, 900)
    ));
    assert_eq!(chemins(une_operation(&vers)), [r"Hiver\note.txt", ""]);
}

#[test]
fn nouveau_dossier_et_comparer_s_eteignent() {
    let nouveau = r#"{ touche = "n", ctrl = true, maj = true }"#;
    let (_, journal) = rendre(TAILLE, "", &[nouveau]);
    assert!(operations(&journal).is_empty(), "journal :\n{journal}");
    // Son bouton dit pourquoi, au-dessus de lui ; un clic n'y fait rien.
    let au_dessus = |survol: &str| {
        let (image, _) = rendre(TAILLE, "", &[survol, "{ attendre = 600 }"]);
        image.zone(322, 349, 70, 200)
    };
    assert!(
        au_dessus("{ survol = [84.0, 371.0] }") != au_dessus("{ survol = [-1.0, -1.0] }"),
        "le bouton éteint ne dit pas pourquoi"
    );
    let (_, journal) = rendre(TAILLE, "", &[&clic(84, 371)]);
    assert!(operations(&journal).is_empty(), "journal :\n{journal}");

    // Comparés face à Hiver : « note.txt » y diffère. À plat, plus de marque, et le bouton est éteint.
    let essai = Essai::nouveau();
    let comparer = clic(1066, 560);
    let marquee = |nom: &str, gestes: &[&str]| {
        let contenu = format!(
            "{FICHIERS}gestes = [{}, {}, {{ survol = [-1.0, -1.0] }}]",
            hiver_en_face(),
            gestes.join(", ")
        );
        let image = essai.image(&essai.scenario_de(nom, LARGE, &contenu), "comparer.png");
        // Le milieu des 3 px de la barre de chaque ligne, dans sa marge.
        (0..4).any(|i| image.pixel(231, 137 + 30 * i) == 0xE8ECF2)
    };
    let plat = a_plat_a_gauche();
    assert!(marquee("compares", &[&comparer]));
    assert!(!marquee("compares-puis-plat", &[&comparer, &plat]));
    assert!(!marquee("plat-puis-compares", &[&plat, &comparer]));
    // Sorti de la vue à plat, il se compare de nouveau.
    assert!(marquee("plus-a-plat", &[&plat, &plat, &comparer]));
}

/// Le glisser de la ligne de `Été\note.txt`, lâché sur cette ligne avec `touches`.
fn lache_sur_place(touches: &str) -> String {
    format!(
        "{{ lache = [120.0, 180.0]{touches} }}, {{ appui = [120.0, 167.0] }}, \
         {{ survol = [120.0, 180.0] }}, {{ attendre = 300 }}"
    )
}

#[test]
fn lacher_un_fichier_dans_sa_propre_liste_a_plat_ne_le_deplace_pas() {
    let (_, journal) = rendre(TAILLE, "", &[D_ETE, &lache_sur_place("")]);
    assert!(journal.contains("rien de déposé"), "journal :\n{journal}");
    assert!(operations(&journal).is_empty(), "journal :\n{journal}");
    // Avec un fichier du dossier montré, choisi aussi : rien non plus.
    let racine = r"{ ajouter = 'note.txt' }";
    let (_, journal) = rendre(TAILLE, "", &[D_ETE, racine, &lache_sur_place("")]);
    assert!(journal.contains("rien de déposé"), "journal :\n{journal}");
    assert!(operations(&journal).is_empty(), "journal :\n{journal}");

    // Exprès : Ctrl copie, Maj déplace, dans le dossier montré.
    for (touche, genre) in [(", ctrl = true", "Copier"), (", maj = true", "Deplacer")] {
        let (_, journal) = rendre(TAILLE, "", &[D_ETE, &lache_sur_place(touche)]);
        let operation = une_operation(&journal);
        assert!(operation.contains(genre), "{operation}");
        assert_eq!(chemins(operation), [r"Été\note.txt", ""]);
    }
}

#[test]
fn d_un_autre_panneau_le_depot_a_plat_deplace_toujours() {
    // `Hiver\note.txt` glissé du panneau qui montre `Hiver`, vers la vue à plat qui le contient.
    let glisser = "{ lache = [420.0, 167.0] }, { appui = [1140.0, 137.0] }, \
                   { survol = [1140.0, 150.0] }, { attendre = 300 }";
    let journal = en_deux_panneaux(glisser);
    let operation = une_operation(&journal);
    assert!(operation.contains("Deplacer"), "{operation}");
    assert_eq!(chemins(operation), [r"Hiver\note.txt", ""]);
}

#[test]
fn un_panneau_a_plat_rouvert_revient_ou_il_etait() {
    let fichiers: Vec<String> = (10..99)
        .map(|i| format!(r#""Lot {}/fichier {i}.txt:{i}""#, i % 7))
        .collect();
    let essai = Essai::nouveau();
    // Le second panneau, à plat, défilé jusqu'à son dernier fichier, choisi.
    let plat = a_plat((1916, LARGE.1 - 8));
    let gestes = format!(
        r#"{F10}, {}, {plat}, {{ touche = "Fin" }}, {{ attendre = 600 }}"#,
        clic(1300, 900)
    );
    let rendre = |nom: &str, suite: &str| {
        let contenu = format!(
            "fichiers = [{}]\ngestes = [{gestes}{suite}]",
            fichiers.join(", ")
        );
        let image = essai.image(&essai.scenario_de("rouvert", LARGE, &contenu), nom);
        image.zone(130, 960, 1100, 1880)
    };
    let avant = rendre("avant.png", "");
    let en_haut = rendre(
        "en-haut.png",
        r#", { touche = "Debut" }, { attendre = 600 }"#,
    );
    let rouvert = rendre(
        "rouvert.png",
        &format!(
            r#", {F10}, {F10}, {{ touche = "Tab" }}, {{ survol = [-1.0, -1.0] }}, {{ attendre = 600 }}"#
        ),
    );
    assert!(
        avant != en_haut,
        "la liste ne défile pas : rien ne serait prouvé"
    );
    assert!(rouvert == avant, "le choix ou le défilement s'est perdu");
}
