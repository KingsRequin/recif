//! Le menu des options d'affichage et les groupes d'une liste.
//!
//! À 640 × 400, barre latérale en rail, la barre du bas va de 351 à 391 px, et le bouton des options de
//! 593 à 625 px ; les éléments commencent à 123 px, et un en-tête de groupe en fait 32.

use super::apercu::ECRAN_SOMBRE;
use super::compacte::{ATTENDRE, LOIN, choisi, soixante};
use super::double::clic;
use super::*;

/// `Balise.menu`, en sombre.
const MENU: u32 = 0x1A1C1F;
/// « Regrouper par » : Aucun, puis Type.
const PAR_TYPE: &str = r#"{ touche = "Bas" }, { touche = "Bas" }, { touche = "Espace" }"#;
const ECHAP: &str = r#"{ touche = "Echap" }"#;
const CHOISIR: &str = r#"{ choisir = "f00.txt" }"#;

fn bouton() -> String {
    clic(609, 371)
}

/// Le fond du menu, juste au-dessus de son bord du bas, à 6 px du bouton.
fn menu_ouvert(image: &Image) -> bool {
    image.pixel(620, 346) == MENU
}

/// L'image sans la barre d'adresse ni le bouton, dont le voile suit le pointeur.
fn liste(image: &Image) -> Vec<u8> {
    image.zone(90, 350, 0, 640)
}

#[test]
fn le_menu_reste_ouvert_apres_un_choix() {
    let essai = Essai::nouveau();
    let bouton = bouton();
    let rendre = |nom: &str, gestes: &[&str]| soixante(&essai, nom, gestes);
    let ouvert = rendre("options", &[CHOISIR, &bouton, ATTENDRE]);
    assert!(menu_ouvert(&ouvert), "le bouton n'ouvre pas le menu");
    assert_eq!(choisi(&ouvert, 200)[0], 123 + 1);

    let choix = rendre("options", &[CHOISIR, &bouton, PAR_TYPE, ATTENDRE]);
    assert!(menu_ouvert(&choix), "le menu s'est fermé");
    // Un seul groupe, « Documents » : tout descend de son en-tête.
    assert_eq!(choisi(&choix, 200)[0], 123 + 32 + 1);

    // Échap le ferme, un second clic sur le bouton aussi, et le choix reste.
    let ferme = rendre("options", &[CHOISIR, &bouton, PAR_TYPE, ECHAP, LOIN]);
    assert!(!menu_ouvert(&ferme));
    assert_eq!(choisi(&ferme, 200)[0], 123 + 32 + 1);
    let reclic = rendre("options", &[CHOISIR, &bouton, PAR_TYPE, &bouton, LOIN]);
    assert!(!menu_ouvert(&reclic));
    assert!(
        liste(&ferme) == liste(&reclic),
        "le bouton a fait autre chose"
    );
}

#[test]
fn les_caches_se_montrent_dans_toutes_les_fenetres() {
    let essai = Essai::nouveau();
    let bouton = bouton();
    // « Fichiers cachés », la dernière ligne.
    let basculer = format!(
        r#"{bouton}, {{ touche = "Bas", repetitions = 4 }}, {{ touche = "Espace" }}, {ECHAP}, {LOIN}"#
    );
    let rendre = |gestes: &str| {
        let fichiers = "fichiers = [\"a.txt\", \"b.txt\", \"c.txt\"]\ncaches = [\"b.txt\"]\n";
        let scenario = essai.scenario("caches", &format!("{fichiers}gestes = [{gestes}]"));
        essai.image(&scenario, "caches.png")
    };
    let encre = |image: &Image, rang: u32| {
        let lignes = 123 + 30 * rang..123 + 30 * (rang + 1);
        lignes
            .flat_map(|y| (100..300).map(move |x| (x, y)))
            .any(|(x, y)| image.pixel(x, y) != ECRAN_SOMBRE)
    };
    let sans = rendre(LOIN);
    assert!(encre(&sans, 1) && !encre(&sans, 2));
    let avec = rendre(&basculer);
    assert!(encre(&avec, 2) && !encre(&avec, 3));
    // Depuis une autre fenêtre : la première aussi, et de même au retour.
    let autre = r#"{ fenetre = "autre" }"#;
    let premiere = r#"{ fenetre = "premiere" }"#;
    let d_ailleurs = rendre(&format!("{autre}, {basculer}, {premiere}, {LOIN}"));
    assert!(liste(&d_ailleurs) == liste(&avec));
    let deux_fois = rendre(&format!("{basculer}, {basculer}"));
    assert!(liste(&deux_fois) == liste(&sans));
}

#[test]
fn un_en_tete_de_groupe_vaut_le_fond() {
    // Un clic ni ne choisit un groupe, ni ne le replie : il fait ce que fait le fond (R826).
    let essai = Essai::nouveau();
    let rendre = |ou: &str| {
        let gestes = [
            r#"{ choisir = "notes.txt" }"#,
            &bouton(),
            PAR_TYPE,
            ECHAP,
            ou,
            LOIN,
        ];
        essai.apres("en-tete", &gestes.join(", "))
    };
    // « Dossiers » et son élément, puis « Documents ».
    let (en_tete, fond) = (rendre(&clic(300, 139)), rendre(&clic(300, 320)));
    assert!(liste(&en_tete) == liste(&fond));
}

#[test]
fn a_640_px_le_bouton_a_sa_place() {
    // Le pictogramme est là, sur la rangée des actions pendant une opération, et rien ne le touche.
    let essai = Essai::nouveau();
    const OPERATION: &str = r#"{ operation = "Mise à la corbeille de 12 345 éléments", genre = "suppression", part = 0.45, autres = 2 }"#;
    let dessin = |image: &Image, haut: u32| {
        let encre = |x: u32| (haut..haut + 32).any(|y| image.pixel(x, y) != BOITIER_SOMBRE);
        (570..625).map(encre).collect::<Vec<bool>>()
    };
    let mut attendu = vec![false; 55];
    attendu[32..46].fill(true);
    for (nom, geste, haut) in [("sans", CHOISIR, 355), ("avec", OPERATION, 319)] {
        let image = soixante(&essai, nom, &[CHOISIR, geste, LOIN]);
        let dessin = dessin(&image, haut);
        // Le bouton et ses 4 px ; avant, le choix de la vue sur une seule rangée, sinon rien.
        assert_eq!(dessin[19..], attendu[19..], "{nom} opération");
        if nom == "avec" {
            assert_eq!(dessin, attendu, "les actions touchent le bouton");
        }
    }
    // De là aussi, le menu s'ouvre, 6 px au-dessus.
    let gestes = [CHOISIR, OPERATION, &clic(609, 335), ATTENDRE];
    let image = soixante(&essai, "avec", &gestes);
    assert_eq!(image.pixel(620, 346 - 36), MENU);
}
