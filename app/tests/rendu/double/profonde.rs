//! « Comparer tout » (R619) : ce qui se marque, l'autre panneau qui suit, ce qui coupe.

use super::comparer::{COMPARER, ECHANGER, LOIN, TAB, barres, marques};
use super::*;

const TOUT: (u32, u32) = (1066, 616);
/// Le bouton « Tout lire », au bout du bandeau.
const TOUT_LIRE: (u32, u32) = (1870, 1011);
/// Le fond des menus et des infobulles.
const MENU: u32 = 0x1A1C1F;

/// À gauche, dans `A`, `c/`, `e/`, `seul/`, `f.txt` et `g.txt` ; à droite, dans `B`, `C/`, `e/`, `f.txt` et `g.txt`.
/// Dans `c\d`, une taille diffère ; `g.txt` n'a pas la même date, mais le même contenu.
const FICHIERS: &str = r#"fichiers = ["A/", "A/c/", "A/c/d/", "A/c/d/x.txt:10", "A/e/", "A/e/y.txt:5", "A/seul/",
  "A/f.txt:7", "A/g.txt:9", "B/", "B/C/", "B/C/d/", "B/C/d/x.txt:20", "B/e/", "B/e/y.txt:5", "B/f.txt:7",
  "B/g.txt:9@90000"]
"#;

/// `A` à gauche et `B` à droite, le premier actif, puis « Comparer tout », puis `suite`.
fn compares(essai: &Essai, nom: &str, suite: &[&str]) -> (Image, String) {
    compares_apres(essai, nom, &[], suite)
}

/// De même, après `avant`.
fn compares_apres(essai: &Essai, nom: &str, avant: &[&str], suite: &[&str]) -> (Image, String) {
    let entrer = |nom: &str| format!(r#"{{ choisir = "{nom}" }}, {{ touche = "Entree" }}"#);
    let tout = clic(TOUT.0, TOUT.1);
    let (a, b) = (entrer("A"), entrer("B"));
    let debut = [F10, TAB, &b, TAB, &a, &tout, LOIN];
    rendu_de(
        essai,
        nom,
        LARGE,
        FICHIERS,
        &[avant, &debut, suite].concat(),
    )
}

/// Ce que le rendu dit du bandeau.
const BILAN: &str = "Comparaison : ";
const FINI: &str = "2 différences, dont 1 dossier entier, 2 supposés pareils (même taille, même date, contenu pas lu), \
                    1 lu en entier et pareil";

const ENTRER: &str = r#"{ choisir = "c" }, { touche = "Entree" }"#;
const RETOUR: &str = r#"{ souris = "precedent" }"#;
const SURVOL: &str = "{ survol = [420.0, 700.0] }";

#[test]
fn un_dossier_dit_ce_qui_differe_dedans_et_un_contenu_pareil_n_est_pas_marque() {
    let essai = Essai::nouveau();
    let (image, _) = compares(&essai, "profonde", &[]);
    let vues = [marques(&[0, 2]), marques(&[0])];
    assert_eq!(barres(&image), vues);
    // Un second clic l'arrête ; « Comparer » la remplace, et marque la date.
    let encore = clic(TOUT.0, TOUT.1);
    let (image, _) = compares(&essai, "profonde", &[&encore, LOIN]);
    assert_eq!(barres(&image), [marques(&[]), marques(&[])]);
    let simple = clic(COMPARER.0, COMPARER.1);
    let (image, _) = compares(&essai, "profonde", &[&simple, LOIN]);
    assert_eq!(barres(&image), [marques(&[2, 4]), marques(&[3])]);
}

#[test]
fn l_autre_panneau_entre_et_remonte_avec_celui_ci() {
    let essai = Essai::nouveau();
    let (image, journal) = compares(&essai, "suivie", &[ENTRER, LOIN]);
    // Chacun garde son orthographe.
    attendre(&journal, &[(PREMIER_ACTIF, r"A\c"), (SECOND, r"B\C")]);
    assert_eq!(barres(&image), [marques(&[0]), marques(&[0])]);
    let (image, journal) = compares(&essai, "suivie", &[ENTRER, SURVOL, RETOUR, LOIN]);
    attendre(&journal, &[(PREMIER_ACTIF, "A"), (SECOND, "B")]);
    assert_eq!(barres(&image), [marques(&[0, 2]), marques(&[0])]);
}

/// Dans les Détails aussi, l'infobulle dit le tout d'un dossier ; hors de la comparaison, le nom suffit.
#[test]
fn l_infobulle_d_un_dossier_dit_ce_qu_il_contient() {
    let essai = Essai::nouveau();
    let survol = format!("{{ survol = [{GAUCHE}.0, {LIGNE_1}.0] }}");
    // 20 px sous le pointeur : le fond des menus.
    let bulle = |suite: &[&str]| {
        let suite = [suite, &[&survol, "{ attendre = 600 }"]].concat();
        let (image, _) = compares(&essai, "bulle", &suite);
        image.pixel(GAUCHE + 4, LIGNE_1 + 20 + 3) == MENU
    };
    assert!(bulle(&[]), "rien ne se dit");
    let encore = clic(TOUT.0, TOUT.1);
    assert!(!bulle(&[&encore]), "une infobulle hors de la comparaison");
}

#[test]
fn hors_d_un_dossier_commun_elle_s_eteint() {
    let essai = Essai::nouveau();
    let seul = r#"{ choisir = "seul" }, { touche = "Entree" }"#;
    let (_, journal) = compares(&essai, "coupee", &[seul]);
    let avis = "Avis : Comparaison arrêtée : ce dossier n'est que d'un côté";
    assert!(
        journal.contains(avis) && !journal.contains(BILAN),
        "{journal}"
    );
    let (image, journal) = compares(&essai, "coupee", &[seul, SURVOL, RETOUR, LOIN]);
    attendre(&journal, &[(PREMIER_ACTIF, "A"), (SECOND, "B")]);
    assert_eq!(barres(&image), [marques(&[]), marques(&[])]);
    let (image, _) = compares(&essai, "coupee", &[F10, F10, LOIN]);
    assert_eq!(barres(&image), [marques(&[]), marques(&[])]);
}

/// Des deux côtés, mais un lien : elle ne dit pas qu'il manque.
#[test]
fn dans_un_dossier_pas_compare_elle_dit_pourquoi_elle_s_arrete() {
    let essai = Essai::nouveau();
    let liens = [
        r#"{ jonction = ["A/lien", "B"] }"#,
        r#"{ jonction = ["B/lien", "B"] }"#,
    ];
    let entrer = r#"{ choisir = "lien" }, { touche = "Entree" }"#;
    let (_, journal) = compares_apres(&essai, "lien", &liens, &[entrer]);
    let avis = "Avis : Comparaison arrêtée : ce dossier n'est pas comparé";
    assert!(journal.contains(avis), "{journal}");
}

#[test]
fn echangee_elle_mene_encore_l_autre_panneau() {
    let essai = Essai::nouveau();
    let echanger = clic(ECHANGER.0, ECHANGER.1);
    let (image, _) = compares(&essai, "echangee", &[&echanger, LOIN]);
    assert_eq!(barres(&image), [marques(&[0]), marques(&[0, 2])]);
    let (image, journal) = compares(&essai, "echangee", &[&echanger, ENTRER, LOIN]);
    attendre(&journal, &[(PREMIER, r"B\C"), (SECOND_ACTIF, r"A\c")]);
    assert_eq!(barres(&image), [marques(&[0]), marques(&[0])]);
}

fn bilan(journal: &str) -> Option<&str> {
    journal
        .lines()
        .find_map(|ligne| Some(ligne.split_once(BILAN)?.1))
}

/// Les pixels du texte du bandeau, plus bas que celui de la barre du bas quand elle a sa place.
fn texte_du_bandeau(image: &Image) -> usize {
    let pixels = (1012..1020).flat_map(|y| (222..1900).map(move |x| (x, y)));
    pixels
        .filter(|&(x, y)| image.pixel(x, y) == 0xE1E5EA)
        .count()
}

/// Ni un choix, ni un changement de dossier ne le font partir ; éteinte, elle rend sa place.
#[test]
fn le_bilan_se_lit_tant_qu_elle_est_allumee() {
    let essai = Essai::nouveau();
    let choisir = r#"{ choisir = "f.txt" }"#;
    for suite in [&[choisir, LOIN][..], &[ENTRER, LOIN]] {
        let (image, journal) = compares(&essai, "bandeau", suite);
        assert_eq!(bilan(&journal), Some(FINI));
        assert!(texte_du_bandeau(&image) > 50, "rien ne se lit");
    }
    let encore = clic(TOUT.0, TOUT.1);
    let (image, journal) = compares(&essai, "bandeau", &[&encore, LOIN]);
    assert_eq!(bilan(&journal), None);
    assert_eq!(texte_du_bandeau(&image), 0);
}

#[test]
fn tout_lire_ne_laisse_rien_de_suppose() {
    let essai = Essai::nouveau();
    let tout_lire = clic(TOUT_LIRE.0, TOUT_LIRE.1);
    let (_, journal) = compares(&essai, "tout-lire", &[&tout_lire, LOIN]);
    let lu = "2 différences, dont 1 dossier entier, 3 lus en entier et pareils";
    assert_eq!(bilan(&journal), Some(lu));
}

/// Ce que « Tout lire » vérifie, et ce qu'il ne compare pas.
#[test]
fn tout_lire_dit_ce_qu_il_verifie() {
    let essai = Essai::nouveau();
    let survol = format!("{{ survol = [{}.0, {}.0] }}", TOUT_LIRE.0, TOUT_LIRE.1);
    let bulle = |suite: &[&str]| {
        let (image, _) = compares(&essai, "bulle-tout-lire", suite);
        image.pixel(TOUT_LIRE.0, TOUT_LIRE.1 - 27) == MENU
    };
    assert!(bulle(&[&survol, "{ attendre = 600 }"]), "rien ne se dit");
    assert!(!bulle(&[]));
}

/// Le geste laisse un dossier en cours, qui se marque comme un fichier.
#[test]
fn un_dossier_pas_encore_vu_se_marque() {
    let essai = Essai::nouveau();
    let en_cours = "{ comparaison_en_cours = 0.9 }";
    let (image, _) = compares(&essai, "dossier-a-voir", &[en_cours, LOIN]);
    let marque = |rang: u32| image.pixel(231, LIGNE_1 + 30 * rang) == 0xBCC2CA;
    assert_eq!([0, 1, 2].map(marque), [false, false, true]);
}

/// Ce qui n'est pas encore vu ne ressemble pas à ce qui est pareil, dans aucune vue.
#[test]
fn ce_qui_reste_a_voir_se_marque_dans_toutes_les_vues() {
    const ICONE: u32 = 0xBCC2CA;
    let essai = Essai::nouveau();
    // Le milieu de la barre du premier élément.
    for (vue, x, y) in [("6", 231, LIGNE_1), ("5", 232, 136), ("2", 305, 126)] {
        let vue = format!(r#"{{ touche = "{vue}", ctrl = true, maj = true }}"#);
        for (part, marque) in [("0.0", true), ("1.0", false)] {
            let en_cours = format!("{{ comparaison_en_cours = {part} }}");
            let (image, journal) = compares(&essai, "a-voir", &[&vue, &en_cours, LOIN]);
            assert_eq!(image.pixel(x, y) == ICONE, marque, "{vue} {part}");
            let dite = bilan(&journal).unwrap();
            assert_eq!(
                dite.starts_with("Comparaison en cours : "),
                marque,
                "{dite}"
            );
        }
    }
}
