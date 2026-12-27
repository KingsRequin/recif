//! Comparer les deux dossiers (R619, R620) : ce qui se marque, ce qui suit, ce qui coupe.

use super::*;

pub(super) const COMPARER: (u32, u32) = (1066, 560);
pub(super) const ECHANGER: (u32, u32) = (1066, 672);
pub(super) const TAB: &str = r#"{ touche = "Tab" }"#;
/// Le début de la colonne Modifié du second panneau, à [`LARGE`].
const COLONNE_DATE: u32 = 1595;
/// Une comparaison se refait au plus une fois par seconde.
const SECONDE: &str = "{ attendre = 1000 }";
/// Rien sous le pointeur.
pub(super) const LOIN: &str = "{ survol = [1066.0, 300.0] }";

/// À gauche `Captures/`, `Photos/`, `date.txt`, `notes.txt`, `taille.txt` ; à droite, dans
/// `Captures`, `date.txt`, `notes.txt`, `seul.txt`, `taille.txt`.
const FICHIERS: &str = r#"fichiers = ["Captures/", "Photos/", "date.txt:10", "notes.txt:2048",
  "taille.txt:10", "Captures/date.txt:10@90000", "Captures/notes.txt:2048@2",
  "Captures/seul.txt:5", "Captures/taille.txt:20"]
"#;

/// Les deux panneaux face à face, le premier actif, puis la comparaison, puis `suite`.
fn compares(essai: &Essai, nom: &str, suite: &[&str]) -> (Image, String) {
    let captures = captures_a_droite();
    let comparer = clic(COMPARER.0, COMPARER.1);
    let debut = [&captures[..], TAB, &comparer, LOIN];
    rendu_de(essai, nom, LARGE, FICHIERS, &[&debut, suite].concat())
}

/// Pour chaque ligne montrée de chaque panneau, si elle porte la barre d'une différence.
pub(super) fn barres(image: &Image) -> [Vec<bool>; 2] {
    barres_depuis(image, [LIGNE_1, LIGNE_1])
}

/// Le même, la première ligne de chaque panneau à cette hauteur.
fn barres_depuis(image: &Image, premieres: [u32; 2]) -> [Vec<bool>; 2] {
    const VOYANT: u32 = 0xE8ECF2;
    const ICONE: u32 = 0xBCC2CA;
    // Le milieu des 3 px de la barre, dans la marge de la ligne.
    [(231, premieres[0]), (1109, premieres[1])].map(|(x, haut)| {
        let ligne = |i: u32| [VOYANT, ICONE].contains(&image.pixel(x, haut + 30 * i));
        (0..6).map(ligne).collect()
    })
}

pub(super) fn marques(rangs: &[usize]) -> Vec<bool> {
    (0..6).map(|i| rangs.contains(&i)).collect()
}

#[test]
fn comparer_marque_les_differences_des_deux_cotes() {
    let essai = Essai::nouveau();
    let (image, _) = compares(&essai, "marques", &[]);
    // À gauche, tout sauf notes.txt ; à droite, tout sauf lui aussi.
    assert_eq!(
        barres(&image),
        [marques(&[0, 1, 2, 4]), marques(&[0, 2, 3])]
    );
    // La barre de l'inactif est éteinte.
    assert_eq!(image.pixel(231, LIGNE_1), 0xE8ECF2);
    assert_eq!(image.pixel(1109, LIGNE_1), 0xBCC2CA);
    // Un second clic l'arrête : tout redevient comme avant.
    let encore = clic(COMPARER.0, COMPARER.1);
    let (coupee, _) = compares(&essai, "marques", &[&encore, LOIN]);
    let jamais = [&captures_a_droite()[..], TAB, LOIN];
    let (jamais, _) = rendu_de(&essai, "marques", LARGE, FICHIERS, &jamais);
    assert!(coupee.pixels == jamais.pixels, "il reste une marque");
}

#[test]
fn la_comparaison_suit_un_fichier_qui_apparait() {
    let essai = Essai::nouveau();
    let (image, _) = compares(&essai, "suit", &[r#"{ apparait = "a.txt:5" }"#, SECONDE]);
    assert_eq!(
        barres(&image),
        [marques(&[0, 1, 2, 3, 5]), marques(&[0, 2, 3])]
    );
    // Parti d'un côté, il est seul de l'autre.
    let (image, _) = compares(&essai, "suit", &[r#"{ disparait = "notes.txt" }"#, SECONDE]);
    assert_eq!(
        barres(&image),
        [marques(&[0, 1, 2, 3]), marques(&[0, 1, 2, 3])]
    );
}

#[test]
fn la_comparaison_se_refait_au_plus_une_fois_par_seconde() {
    // Sans animations, l'horloge n'avance que par `attendre`.
    let essai = Essai::nouveau();
    let fichiers = format!("animations = false\n{FICHIERS}");
    let captures = captures_a_droite();
    let comparer = clic(COMPARER.0, COMPARER.1);
    let apparait = r#"{ apparait = "a.txt:5" }"#;
    let gauche = |suite: &[&str]| {
        let debut = [&captures[..], TAB, &comparer, LOIN, apparait];
        let gestes = [&debut, suite].concat();
        let (image, _) = rendu_de(&essai, "rythme", LARGE, &fichiers, &gestes);
        barres(&image)[0].clone()
    };
    // D'ici là, les marques trouvées restent, chacune à son nom.
    assert_eq!(gauche(&[]), marques(&[0, 1, 3, 5]));
    assert_eq!(gauche(&[SECONDE]), marques(&[0, 1, 2, 3, 5]));
}

#[test]
fn deux_dates_du_meme_jour_se_distinguent() {
    let essai = Essai::nouveau();
    // Une heure d'écart ; dix secondes d'écart ; un autre jour.
    let fichiers = r#"fichiers = ["Captures/", "a.txt:10", "b.txt:10", "c.txt:10",
  "Captures/a.txt:10@3600", "Captures/b.txt:10@10", "Captures/c.txt:10@172800"]
"#;
    let captures = captures_a_droite();
    let comparer = clic(COMPARER.0, COMPARER.1);
    let gestes = [&captures[..], TAB, &comparer, TAB, LOIN];
    let (image, _) = rendu_de(&essai, "jour", LARGE, fichiers, &gestes);
    // La colonne Modifié de chaque carte ; celle de gauche a le dossier `Captures` en plus.
    let date = |x: u32, haut: u32| image.zone(haut, haut + 26, x, x + 80);
    let (gauche, droite) = (COLONNE_DATE - 878, COLONNE_DATE);
    let a_gauche = |i: u32| date(gauche, LIGNE_1 + 30 * (i + 1) - 13);
    let a_droite = |i: u32| date(droite, LIGNE_1 + 30 * i - 13);
    for i in 0..3 {
        assert!(a_gauche(i) != a_droite(i), "la ligne {i} se lit pareil");
    }
}

#[test]
fn la_comparaison_ignore_la_recherche() {
    let essai = Essai::nouveau();
    let recherche = [
        r#"{ touche = "F", ctrl = true }"#,
        r#"{ saisie = "tai" }"#,
        LOIN,
    ];
    let (image, _) = compares(&essai, "cherche", &recherche);
    // Seul taille.txt se montre à gauche ; à droite, notes.txt n'est pas seul pour autant.
    // Les filtres de la recherche descendent la liste de gauche de 40 px.
    let vues = barres_depuis(&image, [LIGNE_1 + 40, LIGNE_1]);
    assert_eq!(vues, [marques(&[0]), marques(&[0, 2, 3])]);
}

#[test]
fn la_comparaison_se_coupe_en_changeant_de_dossier() {
    let essai = Essai::nouveau();
    let entrer = r#"{ choisir = "Photos" }, { touche = "Entree" }"#;
    let retour = r#"{ souris = "precedent" }"#;
    let survol = "{ survol = [420.0, 700.0] }";
    let (image, journal) = compares(&essai, "coupe", &[entrer, survol, retour, LOIN]);
    attendre(&journal, &[(PREMIER_ACTIF, ""), (SECOND, "Captures")]);
    // Revenu au même dossier, elle ne reprend pas.
    assert_eq!(barres(&image), [marques(&[]), marques(&[])]);
    // Relire le même dossier (F5) ne la coupe pas, le second panneau refermé, si.
    let (image, _) = compares(&essai, "coupe", &[r#"{ touche = "F5" }"#]);
    assert_eq!(barres(&image)[0], marques(&[0, 1, 2, 4]));
    let (image, _) = compares(&essai, "coupe", &[F10, F10, LOIN]);
    assert_eq!(barres(&image), [marques(&[]), marques(&[])]);
}

#[test]
fn la_comparaison_suit_l_echange() {
    let essai = Essai::nouveau();
    let echanger = clic(ECHANGER.0, ECHANGER.1);
    let (image, _) = compares(&essai, "echange", &[&echanger, LOIN]);
    assert_eq!(
        barres(&image),
        [marques(&[0, 2, 3]), marques(&[0, 1, 2, 4])]
    );
}
