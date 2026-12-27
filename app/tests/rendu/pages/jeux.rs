//! La page Jeux : ses textes se lisent, et l'infobulle d'un bouton dit ce bouton.

use super::*;
use crate::contraste::lc_du_texte;

/// À 1920 × 1030, la jaquette de la première carte commence là ; la suivante est à 209,7 px à droite.
const GAUCHE: f32 = 248.0;
const PAS: f32 = 209.7;

/// Une carte choisie, une survolée, une au repos, une introuvable et une en attente ; un jeu masqué.
const CARTES: &str = r#"
fichiers = ["t/Alpha/", "t/Bravo/", "t/Charlie/", "t/m/"]
pages = { jeux = ["t/parti/"] }
jeux_trouves = [
  { nom = "Alpha", dossier = "t/Alpha/", a_mettre_a_jour = true },
  { nom = "Bravo", dossier = "t/Bravo/", a_mettre_a_jour = true },
  { nom = "Charlie", dossier = "t/Charlie/", a_mettre_a_jour = true },
  { nom = "Masque", dossier = "t/m/", masque = true },
  { nom = "Zoulou", dossier = '\\nas\jeux\z/' },
]
session = [{ rangees = [{ onglets = [{ page = "jeux" }], actif = 0 }] }]
gestes = [{ choisir = "t/Alpha" }, { survol = [540.0, 145.0] }, { attendre = 200 }]
"#;

#[test]
fn chaque_texte_de_la_page_jeux_se_lit() {
    let essai = Essai::nouveau();
    let scenario = essai.scenario_de("cartes", LARGE, CARTES);
    for theme in ["sombre", "clair"] {
        let options = ["--theme", theme, "--echelle", "2"];
        let rendu = essai.rendre(&scenario, "cartes.png", &options);
        rendu.reussi();
        let image = Image::lire(&rendu.image);
        let mesurer = |ou: &str, (gauche, haut, droite, bas): (u32, u32, u32, u32), voulu: f64| {
            let lu = lc_du_texte(&image, (gauche * 2, haut * 2, droite * 2, bas * 2));
            assert!(lu >= voulu, "{theme}, {ou} : Lc {lu:.1} pour {voulu}");
        };
        let etats = [
            "choisie",
            "survolée",
            "au repos",
            "introuvable",
            "en attente",
        ];
        for (rang, etat) in etats.into_iter().enumerate() {
            let x = (GAUCHE + rang as f32 * PAS) as u32;
            for (quoi, haut, bas) in [("nom", 392, 409), ("magasin", 411, 425), ("note", 428, 443)]
            {
                mesurer(&format!("{etat}, {quoi}"), (x, haut, x + 160, bas), 75.0);
            }
            if rang < 2 {
                mesurer(
                    &format!("{etat}, « Lancer »"),
                    (x + 34, 356, x + 72, 374),
                    75.0,
                );
                mesurer(
                    &format!("{etat}, son pictogramme"),
                    (x + 10, 356, x + 28, 374),
                    60.0,
                );
                mesurer(
                    &format!("{etat}, le dossier"),
                    (x + 140, 356, x + 160, 374),
                    60.0,
                );
            }
        }
        for (quoi, gauche, droite) in [
            ("l'ordre en cours", 236, 281),
            ("l'autre ordre", 297, 361),
            ("les masqués", 1714, 1783),
            ("ajouter", 1822, 1895),
        ] {
            mesurer(
                &format!("l'en-tête, {quoi}"),
                (gauche, 95, droite, 112),
                75.0,
            );
        }
    }
}

/// F2 retire ses boutons à la carte pendant que l'un d'eux est tenu : son relâché se perd, et ils ne reviennent pas
/// pour autant, une fois la carte quittée.
#[test]
fn un_bouton_retire_pendant_l_appui_ne_reste_pas_tenu() {
    let essai = Essai::nouveau();
    let rendre = |tenir: &str, lacher: &str| {
        let gestes = format!(
            r#"gestes = [{{ choisir = "t/Alpha" }}, {{ survol = [290.0, 365.0] }}, {tenir}{{ touche = "F2" }},
  {lacher}{{ survol = [1000.0, 800.0] }}, {{ touche = "Echap" }}, {{ touche = "Droite" }}, {{ attendre = 900 }}]"#
        );
        let debut = CARTES.find("gestes").unwrap();
        let contenu = format!("{}{gestes}", &CARTES[..debut]);
        let scenario = essai.scenario_de("tenu", LARGE, &contenu);
        let rendu = essai.rendre(&scenario, "tenu.png", &[]);
        rendu.reussi();
        Image::lire(&rendu.image).pixels
    };
    let tenu = rendre(
        "{ appui = [290.0, 365.0] }, ",
        "{ relache = [290.0, 365.0] }, ",
    );
    assert!(tenu == rendre("", ""), "la carte se croit encore tenue");
}

/// Le même jeu, dans un dossier au nom plus ou moins long, que seule l'infobulle de sa carte écrit. Le pointeur
/// entre d'abord sur la carte : ses boutons paraissent ; puis viennent ces gestes.
fn survoler(essai: &Essai, dossier: &str, gestes: &str) -> Vec<u8> {
    let contenu = format!(
        "fichiers = [\"{dossier}/\"]\njeux_trouves = [{{ nom = \"Alpha\", dossier = \"{dossier}/\" }}]\n\
         session = [{{ rangees = [{{ onglets = [{{ page = \"jeux\" }}], actif = 0 }}] }}]\n\
         gestes = [{{ choisir = \"Alpha\" }}, {{ survol = [330.0, 190.0] }}, {gestes}, {{ attendre = 900 }}]"
    );
    let scenario = essai.scenario_de("bulle", (1920, 1030), &contenu);
    let rendu = essai.rendre(&scenario, "bulle.png", &[]);
    rendu.reussi();
    Image::lire(&rendu.image).pixels
}

#[test]
fn l_infobulle_d_un_bouton_dit_ce_bouton() {
    let essai = Essai::nouveau();
    // Sur la jaquette ; revenu sur elle après être sorti de la carte d'un coup, par un bouton ; et après que ce
    // bouton a disparu sous un pointeur immobile.
    for gestes in [
        "{ survol = [330.0, 200.0] }",
        "{ survol = [290.0, 365.0] }, { survol = [1000.0, 800.0] }, { survol = [330.0, 200.0] }",
        "{ survol = [290.0, 365.0] }, { touche = \"F2\" }, { touche = \"Echap\" }, { survol = [330.0, 200.0] }",
    ] {
        let carte = |dossier| survoler(&essai, dossier, gestes);
        assert!(
            carte("a") != carte("un nom plus long"),
            "{gestes} : elle dit encore le bouton"
        );
    }
    // « Lancer », puis le dossier du jeu.
    for ou in ["[290.0, 365.0]", "[398.0, 365.0]"] {
        let bouton = |dossier| survoler(&essai, dossier, &format!("{{ survol = {ou} }}"));
        assert!(
            bouton("a") == bouton("un nom plus long"),
            "{ou} : elle dit encore le dossier"
        );
    }
}
