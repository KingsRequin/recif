//! Une page dans un onglet : ce qui s'y montre, ce qui ne s'y lit pas, et ce qu'elle refuse.

use super::*;

mod boite;
mod fiches;
mod jeux;
mod sous_menu;

const LARGE: (u32, u32) = (1920, 1030);

/// La page Projets dans le premier onglet, un dossier dans le second, l'aperçu ouvert. `parti` n'est plus là.
fn rendre(nom: &str, gestes: &str) -> (Image, String) {
    let contenu = format!(
        "fichiers = [\"z/dedans.txt:10\", \"a.txt:10\", \"autre/\"]\n\
         pages = {{ projets = [\"z/\", \"parti/\", \"a.txt\"] }}\n\
         session = [{{ rangees = [{{ onglets = [{{ page = \"projets\" }}, \"autre\"], actif = 0 }}] }}]\n\
         gestes = [{gestes}]"
    );
    let essai = Essai::avec_apercu().detaille();
    let scenario = essai.scenario_de(nom, LARGE, &contenu);
    let rendu = essai.rendre(&scenario, &format!("{nom}.png"), &[]);
    rendu.reussi();
    let debut = rendu.journal.rfind("Rendu de ").unwrap();
    (Image::lire(&rendu.image), rendu.journal[debut..].to_owned())
}

#[test]
fn une_page_se_montre_sans_lire_aucun_dossier() {
    let (_, journal) = rendre("page", r#"{ choisir = "z" }, { choisir = "parti" }"#);
    assert!(journal.contains("Onglet 1 (montré) : page Projets"));
    assert!(!journal.contains("Lecture de "), "{journal}");
}

/// Une lecture sur un partage éteint tiendrait un des deux fils de l'aperçu.
#[test]
fn l_apercu_ne_lit_pas_une_fiche_absente() {
    let (_, journal) = rendre("page-apercu", r#"{ choisir = "z" }, { choisir = "parti" }"#);
    assert!(journal.contains("aperçu : dossier « z »"), "{journal}");
    assert!(!journal.contains("« parti »"), "{journal}");
}

#[test]
fn le_vide_d_une_page_n_a_pas_de_menu_de_windows() {
    let droit = r#"{ clic = [900.0, 850.0], bouton = "droit", maj = true }"#;
    let (_, journal) = rendre("page-vide", droit);
    let avis = "Avis : Une page n'a pas de dossier dont montrer le menu.";
    assert!(journal.contains(avis), "{journal}");
}

/// Le relais des pages : une fenêtre ouverte montre ce qui s'y range.
#[test]
fn une_fenetre_suit_ce_qui_se_range_dans_sa_page() {
    // Le même dossier d'essai pour les trois : les fiches écrivent où vivent leurs éléments.
    let rendre = |gestes: &str| rendre("page-suivie", gestes);
    let (avant, _) = rendre("");
    let (jeux, _) = rendre(r#"{ range = ["jeux", "autre/"] }"#);
    // Seul le nombre d'éléments de Jeux change, dans la barre latérale (212 px).
    let panneau = |image: &Image| image.zone(0, LARGE.1, 212, LARGE.0);
    assert!(panneau(&avant) == panneau(&jeux), "une autre page a changé");
    let ligne = |image: &Image, haut: u32| image.zone(haut, haut + 30, 0, 212);
    assert!(ligne(&avant, 286) == ligne(&jeux, 286), "Projets");
    assert!(ligne(&avant, 316) != ligne(&jeux, 316), "Jeux");
    let range = r#"{ range = ["projets", "autre/"] }"#;
    let (apres, _) = rendre(&format!("{range}, {{ choisir = \"autre\" }}"));
    assert!(avant.pixels != apres.pixels);
}

#[test]
fn rien_ne_se_supprime_ni_ne_se_coupe_depuis_une_page() {
    let retire = "Avis : 1 élément retiré de la page.";
    let refuse = "Avis : Une page ne change rien aux vrais dossiers.";
    for (touche, avis) in [
        (r#"{ touche = "Suppr" }"#, retire),
        (r#"{ touche = "Suppr", maj = true }"#, retire),
        (r#"{ touche = "x", ctrl = true }"#, refuse),
    ] {
        let (_, journal) = rendre("page-refus", &format!("{{ choisir = \"z\" }}, {touche}"));
        assert!(operations(&journal).is_empty(), "{touche}");
        assert!(journal.contains(avis), "{touche} : {journal}");
    }
}
