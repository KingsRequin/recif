//! Ce que la vue montrait reste en place quand les éléments en changent : une autre vue, une autre
//! largeur, un onglet qui revient.

use super::*;

const CHOISIR: &str = r#"{ choisir = "f30.txt" }"#;
const LARGE: &str = "{ taille = [900, 400] }";
const ETROITE: &str = "{ taille = [640, 400] }";

#[test]
fn changer_de_vue_garde_la_selection_et_le_repere() {
    let essai = Essai::nouveau();
    // La liste défilée, f30 à 100 px du haut de la vue.
    const DEFILER: &str = "{ molette = [400.0, 250.0, -800.0] }";
    let details = soixante(&essai, "repere-details", &[CHOISIR, DEFILER, LOIN]);
    let compacte = soixante(&essai, "repere", &[CHOISIR, DEFILER, COMPACTE, LOIN]);
    // f30 est le premier de sa rangée. Son fond commence après son cadre de 1 px ; après une touche,
    // après l'anneau du clavier, de 2 px.
    let (avant, apres) = (choisi(&details, 300), choisi(&compacte, 300));
    assert_eq!((avant[0], avant.len()), (123 + 100 + 1, 28));
    assert_eq!((apres[0], apres.len()), (123 + 100 + 2, 22));
    assert!(
        details.zone(361, 390, 73, 484) == compacte.zone(361, 390, 73, 484),
        "la barre d'état ne dit plus la même sélection"
    );
    // Et l'aller-retour ramène au même endroit (une touche montre l'anneau du clavier).
    let touchee = soixante(&essai, "repere", &[CHOISIR, DEFILER, DETAILS, LOIN]);
    let retour = [CHOISIR, DEFILER, COMPACTE, DETAILS, LOIN];
    let revenue = soixante(&essai, "repere", &retour);
    assert!(
        revenue.pixels == touchee.pixels,
        "l'aller-retour a déplacé la liste"
    );
}

#[test]
fn une_autre_largeur_garde_le_repere() {
    // Deux colonnes, puis trois : f30 reste à sa hauteur ; de retour, tout est comme avant.
    let essai = Essai::nouveau();
    const DEFILER: &str = "{ molette = [400.0, 250.0, -290.0] }";
    let debut = [CHOISIR, COMPACTE, DEFILER, LOIN];
    let rendre = |nom: &str, suite: &[&str]| soixante(&essai, nom, &[&debut[..], suite].concat());
    let avant = rendre("largeur-avant", &[]);
    let large = rendre("largeur-large", &[LARGE, ATTENDRE]);
    assert!(!choisi(&avant, 300).is_empty());
    assert_eq!(choisi(&avant, 300), choisi(&large, 300));
    let revenue = rendre("largeur-revenue", &[LARGE, ATTENDRE, ETROITE, ATTENDRE]);
    assert!(
        revenue.sous_l_adresse() == avant.sous_l_adresse(),
        "l'aller-retour a déplacé la liste"
    );
}

#[test]
fn un_onglet_cache_garde_le_repere() {
    // f30 choisi, la liste défilée ; puis la largeur change pendant qu'un autre onglet se montre,
    // ou pendant que celui-ci est fermé.
    let essai = Essai::nouveau();
    const AUTRE_ONGLET: &str = r#"{ touche = "Tab", ctrl = true }"#;
    const NOUVEL_ONGLET: &str = r#"{ touche = "t", ctrl = true }"#;
    const FERMER: &str = r#"{ touche = "w", ctrl = true }"#;
    const ROUVRIR: &str = r#"{ touche = "t", ctrl = true, maj = true }"#;
    let debut = [
        CHOISIR,
        COMPACTE,
        "{ molette = [400.0, 250.0, -290.0] }",
        ATTENDRE,
        NOUVEL_ONGLET,
        AUTRE_ONGLET,
    ];
    let rendre = |nom: &str, suite: &[&str]| {
        let gestes = [&debut[..], suite, &[LOIN, ATTENDRE]].concat();
        soixante(&essai, nom, &gestes)
    };
    let avant = rendre("cache-avant", &[]);
    assert!(!choisi(&avant, 300).is_empty());
    let cache = [AUTRE_ONGLET, LARGE, ATTENDRE, AUTRE_ONGLET];
    let ferme = [FERMER, LARGE, ATTENDRE, ROUVRIR];
    for (nom, gestes) in [("cache-large", cache), ("ferme-large", ferme)] {
        let large = rendre(nom, &gestes);
        assert_eq!(choisi(&large, 300), choisi(&avant, 300), "{nom}");
        // De retour à la largeur d'avant, tout est comme avant.
        let revenue = rendre(nom, &[&gestes[..], &[ATTENDRE, ETROITE]].concat());
        assert!(
            revenue.sous_l_adresse() == avant.sous_l_adresse(),
            "{nom} : l'aller-retour a déplacé la liste"
        );
    }
}
