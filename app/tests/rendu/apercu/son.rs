//! Un son dans l'aperçu (dessin D, R273) : sa pochette, son onde et sa barre, dans le panneau, en
//! grand et dans un aperçu bas, et ce que le lecteur reçoit.

use super::video::{MEDIA, PISTE, ordres};
use super::*;

/// `Balise.c-sons` et `Balise.icone` (app/ui/theme.slint), en sombre : la part lue, et le reste.
const SONS: u32 = 0xFFB020;
const ICONE: u32 = 0xBCC2CA;
/// Le bouton Lire, à 1920 × 1030, puis de quoi en ôter le pointeur.
const LIRE: &str = ", { clic = [1399.0, 536.0] }, { survol = [900.0, 600.0] }";
/// Les 64 px de l'onde.
const ONDE: (u32, u32) = (444, 508);

fn rendre_la_chanson(nom: &str, taille: (u32, u32), gestes: &str) -> (Image, String) {
    let media = ("chanson.mp3", "chanson.mp3");
    let essai = Essai::avec_apercu();
    let rendu = rendre_le_media(&essai, nom, taille, media, gestes);
    assert!(alertes(&rendu.journal).is_empty(), "{}", rendu.journal);
    (Image::lire(&rendu.image), rendu.journal)
}

/// Combien de pixels de `couleur` a la colonne `x` de l'onde.
fn dans_l_onde(image: &Image, x: u32, couleur: u32) -> usize {
    (ONDE.0..ONDE.1)
        .filter(|&y| image.pixel(x, y) == couleur)
        .count()
}

#[test]
fn apercu_d_un_son() {
    let (image, journal) = rendre_la_chanson("son", (1920, 1030), "");
    for lu in [
        "son « chanson.mp3 » lu en",
        "forme d'onde « chanson.mp3 » lue en",
    ] {
        assert_eq!(journal.matches(lu).count(), 1, "{lu} : {journal}");
    }
    assert!(ordres(&journal).is_empty(), "rien ne part seul : {journal}");
    // La pochette et son liseré, dans leur carré de 96 px.
    let (gauche, droite) = MEDIA;
    assert_eq!(image.pixel(gauche - 1, 382), ECRAN_SOMBRE);
    assert_eq!(image.pixel(gauche, 382), TRAIT_NET_SOMBRE);
    assert_eq!(image.pixel(gauche + 95, 382), TRAIT_NET_SOMBRE);
    assert_eq!(image.pixel(gauche + 96, 382), ECRAN_SOMBRE);
    // L'onde va d'un bord à l'autre du média, d'une seule couleur, et a du relief.
    let hauteurs: Vec<usize> = (gauche..droite)
        .map(|x| dans_l_onde(&image, x, ICONE))
        .collect();
    assert!(hauteurs.iter().all(|&h| h >= 2), "{hauteurs:?}");
    assert_eq!(hauteurs.iter().max(), Some(&64));
    assert!(hauteurs.iter().min() < Some(&10));
    assert!((gauche..droite).all(|x| dans_l_onde(&image, x, SONS) == 0));
}

#[test]
fn la_part_lue_du_son_prend_sa_couleur() {
    let gestes = format!("{LIRE}, {{ position = [2.0, 4.0] }}");
    let (image, journal) = rendre_la_chanson("son-lu", (1920, 1030), &gestes);
    let ordres = ordres(&journal);
    assert_eq!(ordres.len(), 2, "{journal}");
    assert!(ordres[0].contains("mode: Son, hwnd: None"), "{}", ordres[0]);
    assert_eq!(ordres[1], "Son(true)");
    // La moitié des 507 px, au pixel près : rien n'est des deux couleurs.
    let milieu = MEDIA.0 + 254;
    for x in MEDIA.0..MEDIA.1 {
        let (lue, reste) = (dans_l_onde(&image, x, SONS), dans_l_onde(&image, x, ICONE));
        assert_eq!((lue > 0, reste > 0), (x < milieu, x >= milieu), "à {x}");
    }
}

#[test]
fn un_clic_sur_l_onde_y_mene() {
    let gestes = format!("{LIRE}, {{ position = [0.0, 4.0] }}, {{ clic = [1644.5, 476.0] }}");
    let (_, journal) = rendre_la_chanson("son-clic", (1920, 1030), &gestes);
    let ordres = ordres(&journal);
    assert_eq!(ordres.len(), 3, "{journal}");
    let secondes = ordres[2].strip_prefix("Chercher(").unwrap();
    let secondes: f64 = secondes.trim_end_matches(')').parse().unwrap();
    assert!((secondes - 2.0).abs() < 0.02, "{secondes}");
}

#[test]
fn un_son_en_grand_ne_s_etire_pas() {
    let (image, journal) = rendre_la_chanson(
        "son-grand",
        (1920, 1030),
        r#", { attendre = 200 }, { touche = "Espace" }"#,
    );
    assert_eq!(
        journal.matches("« chanson.mp3 » lu").count(),
        2,
        "{journal}"
    );
    let y = (400..700)
        .find(|&y| (560..1360).all(|x| image.pixel(x, y) == ICONE))
        .expect("le milieu de l'onde, sur 800 px");
    assert_eq!(image.pixel(559, y), ECRAN_SOMBRE);
    assert_eq!(image.pixel(1360, y), ECRAN_SOMBRE);
}

/// Trop peu de haut pour l'onde : la pochette reste, et la barre porte la piste.
#[test]
fn un_apercu_bas_garde_la_pochette_et_la_piste() {
    let gestes = ", { attendre = 200 }";
    let (image, _) = rendre_la_chanson("son-bas", (900, 520), gestes);
    // L'aperçu commence à 592 px.
    let compte = |couleur| {
        (86..480)
            .flat_map(|y| (600..image.largeur).map(move |x| (x, y)))
            .filter(|&(x, y)| image.pixel(x, y) == couleur)
            .count()
    };
    let piste = compte(PISTE);
    assert!(
        (150..700).contains(&piste),
        "trois lignes de piste : {piste}"
    );
    assert!(compte(ICONE) < 200, "pas d'onde");
}

/// Une seconde fenêtre joue la chanson.
const DANS_L_AUTRE: &str =
    r#", { fenetre = "autre" }, { choisir = "chanson.mp3" }, { attendre = 200 }"#;

#[test]
fn un_son_se_tait_avec_sa_fenetre() {
    let gestes = format!(r#"{DANS_L_AUTRE}{LIRE}, {{ fenetre = "fermee" }}"#);
    let (_, journal) = rendre_la_chanson("son-ferme", (1920, 1030), &gestes);
    let ordres = ordres(&journal);
    assert_eq!(ordres.len(), 3, "{journal}");
    assert!(ordres[0].contains("mode: Son"), "{}", ordres[0]);
    assert_eq!(ordres[1..], ["Son(true)", "Liberer"]);
}

/// Quitté depuis moins de 30 s, le son est arrêté, mais son processus attend le suivant.
#[test]
fn un_son_quitte_libere_son_lecteur_avec_sa_fenetre() {
    let gestes = format!(
        r#"{DANS_L_AUTRE}{LIRE}, {{ choisir = "notes.txt" }}, {{ attendre = 1000 }}, {{ fenetre = "fermee" }}"#
    );
    let (_, journal) = rendre_la_chanson("son-quitte-ferme", (1920, 1030), &gestes);
    let ordres = ordres(&journal);
    assert_eq!(ordres.len(), 4, "{journal}");
    assert_eq!(ordres[2..], ["Arreter", "Liberer"]);
}
