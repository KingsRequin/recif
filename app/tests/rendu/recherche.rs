//! Les actions sur des résultats de recherche : ce que contient un dossier choisi part avec lui, et
//! « Partout » n'est aucun dossier où arriver.

use super::a_plat::{chemins, une_operation};
use super::double::{F10, clic};
use super::*;

const TAILLE: (u32, u32) = (640, 400);
const LARGE: (u32, u32) = (1920, 1030);
// La rangée de filtres descend la première ligne à y = 177.
/// « t » trouve `Été`, `note.txt`, puis ce que contient `Été`, mais pas `Hiver`.
const FICHIERS: &str = r#"everything = true
fichiers = ["Été/", "Été/note.txt:20@60", "Été/Deux/note.txt:30@30", "Hiver/", "note.txt:10"]
"#;
/// La recherche, puis le clavier à la liste.
const ICI: &str = r#"{ saisie = "t" }, { touche = "Bas" }"#;
const PARTOUT: &str = r#"{ partout = "t" }, { touche = "Bas" }"#;
/// Un dossier et ses deux fichiers, le dossier au milieu.
const TOUT_ETE: &str =
    r"{ choisir = 'Été\note.txt' }, { ajouter = 'Été' }, { ajouter = 'Été\Deux\note.txt' }";
const COPIER: &str = r#"{ touche = "c", ctrl = true }"#;
const COUPER: &str = r#"{ touche = "x", ctrl = true }"#;
const COLLER: &str = r#"{ touche = "v", ctrl = true }"#;
const SANS_ARRIVEE: &str = "Pas de dossier d'arrivée dans « Partout »";

fn rendre(taille: (u32, u32), gestes: &[&str]) -> (Image, String) {
    let essai = Essai::nouveau();
    let contenu = format!("{FICHIERS}gestes = [{}]", gestes.join(", "));
    let scenario = essai.scenario_de("plat", taille, &contenu);
    let rendu = essai.rendre(&scenario, "plat.png", &[]);
    rendu.reussi();
    (Image::lire(&rendu.image), rendu.journal)
}

fn journal(taille: (u32, u32), gestes: &[&str]) -> String {
    rendre(taille, gestes).1
}

#[test]
fn un_chemin_invente_laisse_choisir_le_resultat_par_son_vrai_chemin() {
    let essai = Essai::nouveau();
    let contenu = format!(
        r#"{FICHIERS}montre = 'D:\Voyages'
gestes = [{PARTOUT}, {TOUT_ETE}]
"#
    );
    let scenario = essai.scenario("vitrine", &contenu);
    essai.rendre(&scenario, "partout.png", &[]).reussi();
}

/// Deux panneaux : le dossier d'essai, actif, face à `Hiver`.
fn hiver_en_face() -> String {
    let (hiver, premier) = (clic(1300, 167), clic(420, 900));
    format!(r#"{F10}, {hiver}, {{ touche = "Entree" }}, {premier}"#)
}

#[test]
fn un_dossier_choisi_emporte_son_contenu_une_seule_fois() {
    let vus = |taille, gestes: &[&str], genre: &str| {
        let journal = journal(taille, gestes);
        let operation = une_operation(&journal);
        assert!(operation.contains(genre), "{genre} : {operation}");
        chemins(operation)
    };
    let hiver = hiver_en_face();
    let autre = clic(1300, 900);
    for cherche in [ICI, PARTOUT] {
        let choix = [cherche, TOUT_ETE];
        let suppr = r#"{ touche = "Suppr" }"#;
        assert_eq!(
            vus(TAILLE, &[&choix[..], &[suppr]].concat(), "Corbeille"),
            ["Été"]
        );
        let confirmee = r#"{ touche = "Suppr", maj = true }, { attendre = 500 }, { touche = "Tab" }, { touche = "Entree" }"#;
        assert_eq!(
            vus(TAILLE, &[&choix[..], &[confirmee]].concat(), "Supprimer"),
            ["Été"]
        );

        let en_face = [&hiver, cherche, TOUT_ETE];
        for (touches, genre) in [
            (r#"{ touche = "F7" }"#.to_owned(), "Copier"),
            (r#"{ touche = "F8" }"#.to_owned(), "Deplacer"),
            (format!("{COPIER}, {autre}, {COLLER}"), "Copier"),
            (format!("{COUPER}, {autre}, {COLLER}"), "Deplacer"),
        ] {
            let vus = vus(LARGE, &[&en_face[..], &[&touches]].concat(), genre);
            assert_eq!(vus, ["Été", "Hiver"], "{touches}");
        }
    }
    // Le glisser part de la première ligne, « Été ».
    let glisser = "{ appui = [120.0, 177.0] }, { survol = [120.0, 190.0] }";
    let journal = journal(TAILLE, &[ICI, TOUT_ETE, glisser]);
    let parti = (journal.lines()).find(|l| l.contains("Glisser fictif, rien ne part"));
    assert_eq!(parti.map(chemins).unwrap_or_default(), ["Été"], "{journal}");
}

/// La boîte compte ce qui se supprime : `Été` seul, comme choisi seul.
#[test]
fn la_boite_de_suppression_dit_le_dossier_seul() {
    let ouvrir = r#"{ touche = "Suppr", maj = true }"#;
    let boite = |choix| {
        rendre(TAILLE, &[ICI, choix, ouvrir])
            .0
            .zone(130, 270, 150, 490)
    };
    let deux = r"{ choisir = 'Été' }, { ajouter = 'note.txt' }";
    let seul = boite(r"{ choisir = 'Été' }");
    assert!(boite(TOUT_ETE) == seul);
    assert!(boite(deux) != seul, "la boîte n'est pas là");
}

/// Ce qui ne peut pas se faire dans « Partout » ne fait rien, et dit pourquoi.
#[test]
fn partout_refuse_avec_sa_raison() {
    let copies = r#"{ presse_papiers = ["note.txt"] }"#;
    let dit = |gestes: &[&str], raison: &str| {
        let (image, journal) = rendre(TAILLE, gestes);
        assert_eq!(operations(&journal), [""; 0], "{gestes:?}\n{journal}");
        assert!(
            !journal.contains("rien n'est lancé"),
            "{gestes:?}\n{journal}"
        );
        let avis = format!("{{ avis = \"{raison}.\" }}");
        let avant = &gestes[..gestes.len() - 1];
        let attendue = rendre(TAILLE, &[avant, &[&avis]].concat()).0;
        assert!(
            image.barre_d_etat() == attendue.barre_d_etat(),
            "{gestes:?} : {raison}"
        );
    };
    // Le clavier à la liste, sans choix : la recherche écrite dans le champ le prendrait.
    let liste = clic(300, 340);
    let un_fichier = "{ choisir = 'note.txt' }";
    dit(&[PARTOUT, &liste, copies, COLLER], SANS_ARRIVEE);
    let nouveau = r#"{ touche = "n", ctrl = true, maj = true }"#;
    dit(&[PARTOUT, &liste, nouveau], SANS_ARRIVEE);
    dit(
        &[PARTOUT, un_fichier, r#"{ touche = "F12" }"#],
        "Choisis d'abord un dossier",
    );
    let chemin = r#"{ touche = "c", ctrl = true, maj = true }"#;
    dit(&[PARTOUT, &liste, chemin], "Choisis d'abord un élément");
}

#[test]
fn un_dossier_trouve_partout_est_une_cible() {
    let sur_ete = r"{ choisir = 'Été' }";
    let journal_1 = journal(TAILLE, &[PARTOUT, sur_ete, r#"{ touche = "F12" }"#]);
    let lance = journal_1.lines().find(|l| l.contains("rien n'est lancé"));
    assert_eq!(lance.map(chemins).unwrap_or_default(), ["Été"]);
    // Du plus récent au plus ancien : ses deux fichiers, puis lui.
    let depot = |y: u32| {
        let geste = format!("{{ depot = [300.0, {y}.0] }}, {{ attendre = 300 }}");
        journal(TAILLE, &[PARTOUT, &geste])
    };
    assert_eq!(chemins(une_operation(&depot(237))), ["Été"]);
    for y in [177, 340] {
        assert_eq!(
            operations(&depot(y)),
            [""; 0],
            "ni sur un fichier ni dans le vide"
        );
    }
    // Le « Coller » du menu de Windows vise ce dossier.
    let menu = r#"{ presse_papiers = ["note.txt"] }, { menu_de_windows = "paste" },
                  { clic = [300.0, 237.0], bouton = "droit", maj = true }, { attendre = 300 }"#;
    let journal = journal(TAILLE, &[PARTOUT, menu]);
    assert_eq!(chemins(une_operation(&journal)), ["note.txt", "Été"]);
}

#[test]
fn le_fond_de_partout_n_a_pas_de_menu_de_windows() {
    let fond = r#"{ clic = [300.0, 340.0], bouton = "droit", maj = true }, { attendre = 300 }"#;
    let journal_1 = journal(TAILLE, &[PARTOUT, fond]);
    assert_eq!(menus_de_windows(&journal_1), [""; 0], "{journal_1}");
    assert_eq!(menus_de_windows(&journal(TAILLE, &[ICI, fond])).len(), 1);
}

/// F7 et F8 : rien ne va à « Partout », mais tout en part, même quand il cache le dossier d'en face.
#[test]
fn l_envoi_en_face_et_partout() {
    let f8 = r#"{ touche = "F8" }"#;
    let hiver = hiver_en_face();
    let vers_partout = [
        &hiver,
        &clic(1300, 900),
        PARTOUT,
        &clic(420, 900),
        "{ choisir = 'note.txt' }",
        f8,
    ];
    let recu = journal(LARGE, &vers_partout);
    assert_eq!(operations(&recu), [""; 0], "{recu}");
    // Les deux panneaux sur le même dossier, le premier sur « Partout ».
    let meme = [
        F10,
        &clic(420, 900),
        PARTOUT,
        r"{ choisir = 'Été\note.txt' }",
        f8,
    ];
    let journal = journal(LARGE, &meme);
    assert_eq!(chemins(une_operation(&journal)), [r"Été\note.txt", ""]);
}

/// « Partout » n'est aucun dossier à comparer : le bouton s'éteint et dit pourquoi, et ce qui était
/// marqué ne l'est plus, de quelque côté qu'il soit.
#[test]
fn partout_ne_se_compare_pas() {
    let comparer = clic(1066, 560);
    let loin = "{ survol = [-1.0, -1.0] }";
    let vu = |gestes: &[&str]| {
        let hiver = hiver_en_face();
        rendre(LARGE, &[&[hiver.as_str()], gestes].concat()).0
    };
    // Le milieu des 3 px de la barre d'une différence, dans la marge de chaque ligne du premier panneau.
    let marquee = |gestes: &[&str]| {
        let image = vu(&[gestes, &[loin]].concat());
        (0..4).any(|i| image.pixel(231, 137 + 30 * i) == 0xE8ECF2)
    };
    let (second, premier) = (clic(1300, 900), clic(420, 900));
    let en_face = format!("{second}, {PARTOUT}, {premier}");
    assert!(marquee(&[&comparer]));
    assert!(!marquee(&[&comparer, &en_face]));
    assert!(!marquee(&[&en_face, &comparer]));
    // La recherche fermée, le dossier se compare de nouveau.
    let fermer = format!(
        r#"{second}, {{ touche = "F", ctrl = true }}, {{ touche = "Echap" }}, {{ touche = "Echap" }}, {premier}"#
    );
    assert!(marquee(&[&en_face, &fermer, &comparer]));

    let bulle = |avant: &str, survol: &str| {
        let image = vu(&[avant, survol, "{ attendre = 900 }"]);
        image.zone(570, 592, 1070, 1180)
    };
    let sur_le_bouton = "{ survol = [1066.0, 560.0] }";
    let eteint = bulle(&en_face, sur_le_bouton);
    assert!(eteint != bulle(&en_face, loin), "aucune raison");
    assert!(
        eteint != bulle(&premier, sur_le_bouton),
        "l'infobulle ordinaire"
    );
}

/// Lâché dans sa liste, un résultat n'est pas rangé dans le dossier ; sur un dossier trouvé, si.
#[test]
fn un_petit_glissement_ne_deplace_rien() {
    // La ligne d'« Été\Deux\note.txt », la seconde de son étage.
    let glisser = |vers: u32| {
        let lacher = format!("{{ lache = [120.0, {vers}.0] }}");
        let geste = format!(
            "{lacher}, {{ appui = [120.0, 307.0] }}, {{ survol = [120.0, 320.0] }}, {{ attendre = 300 }}"
        );
        journal(TAILLE, &[ICI, r"{ choisir = 'Été\note.txt' }", &geste])
    };
    for vers in [277, 307, 207] {
        let journal = glisser(vers);
        assert!(journal.contains("Glisser fictif"), "{journal}");
        assert_eq!(operations(&journal), [""; 0], "lâché en {vers}");
    }
    let sur_ete = glisser(177);
    let operation = une_operation(&sur_ete);
    assert!(operation.contains("Deplacer"), "{operation}");
    assert_eq!(chemins(operation)[1], "Été");
}
