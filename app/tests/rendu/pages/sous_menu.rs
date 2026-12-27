//! Le sous-menu d'« Ajouter à une page », à la souris : il s'ouvre au survol, attend un passage en biais, et se
//! referme quand on s'en va.

use super::*;

/// Le menu du dossier « un » s'ouvre là ; sa ligne « Ajouter à une page » et la première page du sous-menu sont
/// à la même hauteur.
const DOSSIER: (f32, f32) = (600.0, 137.0);
const LIGNE: &str = "{ survol = [700.0, 541.0] }";
const COUPER: &str = "{ survol = [700.0, 260.0] }";
const JEUX: (f32, f32) = (920.0, 571.0);

/// Le menu ouvert, puis ces gestes ; les animations finissent.
fn apres(gestes: &[&str]) -> Image {
    let (x, y) = DOSSIER;
    let ouvrir = format!("{{ clic = [{x:.1}, {y:.1}], bouton = \"droit\" }}");
    let contenu = format!(
        "fichiers = [\"un/\", \"deux/\"]\ngestes = [{ouvrir}, {}]",
        gestes.join(", ")
    );
    let essai = Essai::nouveau();
    let scenario = essai.scenario_de("sous-menu", LARGE, &contenu);
    essai.image(&scenario, "sous-menu.png")
}

/// À droite du menu, là où s'ouvre le sous-menu.
fn a_droite(image: &Image) -> Vec<u8> {
    image.zone(530, 590, 880, 1000)
}

#[test]
fn il_s_ouvre_au_survol_et_se_ferme_quand_on_s_en_va() {
    let attendre = "{ attendre = 300 }";
    let ferme = apres(&[COUPER, attendre]);
    let ouvert = apres(&[LIGNE, attendre]);
    assert!(a_droite(&ouvert) != a_droite(&ferme), "il ne s'ouvre pas");
    let parti = apres(&[LIGNE, attendre, COUPER, attendre]);
    assert!(a_droite(&parti) == a_droite(&ferme), "il reste ouvert");
    // D'un clic, sans attendre.
    let clic = apres(&["{ clic = [700.0, 541.0] }"]);
    assert!(
        a_droite(&clic) == a_droite(&ouvert),
        "un clic ne l'ouvre pas"
    );
}

/// Le menu et la place du sous-menu.
fn menus(image: &Image) -> Vec<u8> {
    image.zone(130, 700, 600, 1100)
}

/// Ouvert à la souris puis suivi au clavier : une seule ligne allumée, comme sans la souris.
#[test]
fn les_fleches_partent_de_la_ligne_du_pointeur_et_l_eteignent() {
    let attendre = "{ attendre = 300 }";
    let touche = |nom: &str, fois: usize| {
        let repetitions = fois - 1;
        format!("{{ touche = \"{nom}\", repetitions = {repetitions} }}")
    };
    let (x, y) = JEUX;
    let jeux = format!("{{ survol = [{x:.1}, {y:.1}] }}");
    // La ligne qui l'ouvre est la treizième ; celles d'après dépendent des outils prêts.
    // Sur elle, ↓ passe à la suivante et le referme ; → y entre.
    let bas = apres(&[LIGNE, attendre, &touche("Bas", 1), attendre]);
    assert!(menus(&bas) == menus(&apres(&[&touche("Bas", 14), attendre])));
    let entre = |fin: &str| apres(&[&touche("Bas", 13), &touche("Droite", 1), fin, attendre]);
    let droite = apres(&[LIGNE, attendre, &touche("Droite", 1), attendre]);
    assert!(menus(&droite) == menus(&entre(&touche("Debut", 1))));
    // Dans le sous-menu, ↓ part de la page survolée.
    let suivante = apres(&[LIGNE, attendre, &jeux, &touche("Bas", 1), attendre]);
    assert!(menus(&suivante) == menus(&entre(&touche("Fin", 1))));
    // Le pointeur qui bouge reprend la main au clavier.
    let reprise = apres(&[LIGNE, attendre, &jeux, &touche("Bas", 1), &jeux, attendre]);
    assert!(menus(&reprise) == menus(&apres(&[LIGNE, attendre, &jeux, attendre])));
}

/// « Renommer », éteinte pour deux éléments, le referme comme une autre ligne.
#[test]
fn une_ligne_eteinte_survolee_le_referme() {
    let attendre = "{ attendre = 300 }";
    let deux = [
        r#"{ touche = "Echap" }"#,
        r#"{ touche = "a", ctrl = true }"#,
        r#"{ clic = [600.0, 137.0], bouton = "droit" }"#,
    ];
    let apres = |suite: &[&str]| apres(&[&deux, suite].concat());
    let (ajouter, renommer) = ("{ survol = [700.0, 440.0] }", "{ survol = [700.0, 219.0] }");
    let ferme = apres(&[renommer, attendre]);
    let ouvert = apres(&[ajouter, attendre]);
    assert!(menus(&ouvert) != menus(&ferme), "il ne s'ouvre pas");
    let parti = apres(&[ajouter, attendre, renommer, attendre]);
    assert!(menus(&parti) == menus(&ferme), "il reste ouvert");
}

#[test]
fn un_passage_en_biais_ne_le_ferme_pas_et_un_clic_y_ajoute() {
    let (x, y) = JEUX;
    let jeux = format!("{{ survol = [{x:.1}, {y:.1}] }}");
    let clic = format!("{{ clic = [{x:.1}, {y:.1}] }}");
    let (attendre, bref) = ("{ attendre = 300 }", "{ attendre = 100 }");
    let clique = apres(&[LIGNE, attendre, COUPER, bref, &jeux, attendre, &clic]);
    let echap = r#"{ touche = "Echap" }"#;
    let range = apres(&[echap, r#"{ range = ["jeux", "un/"] }"#, &jeux]);
    let barre = |image: &Image| image.zone(260, 350, 0, 212);
    assert!(barre(&clique) == barre(&range), "la page Jeux a l'élément");
    let sans = apres(&[echap, &jeux]);
    assert!(barre(&clique) != barre(&sans), "l'essai voit le nombre");
}
