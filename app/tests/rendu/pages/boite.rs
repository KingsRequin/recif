//! La boîte où une page se nomme, à la souris : ses cases, son bouton, et son voile qui garde tout.

use super::*;

const TAILLE: (u32, u32) = (1440, 800);
/// « Nouvelle page », sous Projets et Jeux.
const OUVRIR: &str = "{ clic = [100.0, 361.0] }";
/// L'étoile, le rose et « Créer ».
const ETOILE: &str = "{ clic = [746.0, 406.0] }";
const ROSE: &str = "{ clic = [683.0, 506.0] }";
const CREER: &str = "{ clic = [987.0, 555.0] }";
/// Sur le voile, au-dessus d'une ligne de la liste.
const VOILE: &str = "{ clic = [300.0, 138.0] }";

fn apres(essai: &Essai, reglages: &str, gestes: &[&str]) -> Image {
    let contenu = format!(
        "fichiers = [\"un/\", \"deux/\"]\n{reglages}gestes = [{}]",
        gestes.join(", ")
    );
    let scenario = essai.scenario_de("boite-page", TAILLE, &contenu);
    essai.image(&scenario, "boite-page.png")
}

#[test]
fn un_clic_sur_le_voile_ne_traverse_pas_et_ne_ferme_rien() {
    let nom = r#"{ saisie = "Voyage" }"#;
    let survol = "{ survol = [300.0, 138.0] }";
    let essai = Essai::nouveau();
    let ouverte = apres(&essai, "", &[OUVRIR, nom, survol]);
    let droit = r#"{ clic = [300.0, 138.0], bouton = "droit" }"#;
    let molette = "{ molette = [300.0, 138.0, -120.0] }";
    let gestes = [OUVRIR, nom, VOILE, VOILE, droit, molette, survol];
    let cliquee = apres(&essai, "", &gestes);
    assert!(cliquee.pixels == ouverte.pixels);
    assert!(
        ouverte.pixels != apres(&essai, "", &[survol]).pixels,
        "la boîte s'ouvre"
    );
}

#[test]
fn la_page_creee_a_la_souris_a_les_cases_choisies() {
    let loin = "{ survol = [900.0, 700.0] }";
    // Le clic dans les grilles leur donne le clavier ; un autre dans le champ le lui rend.
    let champ = "{ clic = [800.0, 317.0] }";
    let nom = r#"{ saisie = "Voyage" }"#;
    let essai = Essai::nouveau();
    let creee = apres(&essai, "", &[OUVRIR, ETOILE, ROSE, champ, nom, CREER, loin]);
    let attendue =
        "pages_creees = [{ nom = \"Voyage\", picto = \"star\", couleur = \"musique\" }]\n";
    let attendue = apres(&essai, attendue, &[loin]);
    let pages = |image: &Image| image.zone(260, 410, 0, 212);
    assert!(pages(&creee) == pages(&attendue));
}
