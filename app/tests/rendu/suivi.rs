//! Le dossier montré renommé : l'onglet le suit.

use super::*;

/// Le dossier de chaque onglet à la fin du rendu, dans l'ordre (`Onglet 2 (montré) : C:\…`).
fn onglets(journal: &str) -> Vec<String> {
    journal
        .lines()
        .filter_map(|l| l.split_once("Onglet ").map(|(_, reste)| reste))
        .filter_map(|reste| {
            reste
                .split_once(" : ")
                .map(|(_, chemin)| chemin.to_string())
        })
        .collect()
}

/// Les fichiers des rendus d'un dossier montré renommé.
const CAPTURES: &str = "fichiers = [\"Captures/\", \"Captures/capture.png:812345\", \
                        \"notes.txt:2048\"]\n";

#[test]
fn la_fenetre_qui_revient_suit_son_dossier_renomme_ailleurs() {
    // « Captures » montré ; la fenêtre inactive, un autre programme le renomme (le dossier
    // montré lui-même, R232). Le renommage rompt le verrou de la poignée de la surveillance,
    // qui apporte le nouveau chemin (R242 à R244, R252) : l'onglet le suit, et le rendu le voit
    // arriver (`montre`, garde-fou d'une minute). Le retour sur la fenêtre vérifie aussi le chemin
    // (`liaison::activite`, R233), mais la surveillance l'a déjà suivi : ce test ne dépend pas
    // de cette vérification, que prouve `la_fenetre_qui_revient_suit_sa_jonction_renommee`.
    let essai = Essai::nouveau();
    let scenario = essai.scenario(
        "retour-renomme",
        &format!(
            r#"{CAPTURES}gestes = [
                {{ choisir = "Captures" }}, {{ touche = "Entree" }}, {{ active = false }},
                {{ renomme = ["Captures", "Captures 2026"] }}, {{ active = true }},
                {{ montre = "Captures 2026" }}
            ]"#
        ),
    );
    let rendu = essai.rendre(&scenario, "retour-renomme.png", &[]);
    rendu.reussi();
    let onglets = onglets(&rendu.journal);
    assert_eq!(onglets.len(), 1, "journal :\n{}", rendu.journal);
    assert!(
        onglets[0].ends_with(r"retour-renomme\Captures 2026"),
        "journal :\n{}",
        rendu.journal
    );
    // La liste est celle du dossier, relu sous son nouveau nom : la même qu'en l'ouvrant ainsi.
    let ouvert = essai.image(
        &essai.scenario(
            "ouvert-renomme",
            r#"fichiers = ["Captures 2026/", "Captures 2026/capture.png:812345",
                          "notes.txt:2048"]
               gestes = [{ choisir = "Captures 2026" }, { touche = "Entree" }]"#,
        ),
        "ouvert-renomme.png",
    );
    assert!(
        Image::lire(&rendu.image).sous_l_adresse() == ouvert.sous_l_adresse(),
        "la liste du dossier suivi n'est pas celle du dossier renommé"
    );
}

#[test]
fn la_fenetre_qui_revient_suit_sa_jonction_renommee() {
    // « Lien », une jonction vers « Captures », montré ; la fenêtre inactive, un autre programme
    // renomme la jonction. Rien ne le dit à la surveillance, dont la poignée est sur
    // « Captures », que rien n'a touché : seule la fenêtre qui redevient active fait vérifier
    // le chemin montré (`liaison::activite`, R233, R239). Il ne mène plus au dossier : l'onglet
    // prend son chemin réel, « Captures », et le rendu le voit arriver (`montre`, garde-fou
    // d'une minute). Sans l'appel de `verifier_chemins` dans `activite`, l'onglet reste sur « Lien ».
    let essai = Essai::nouveau();
    let scenario = essai.scenario(
        "retour-jonction",
        &format!(
            r#"{CAPTURES}gestes = [
                {{ jonction = ["Lien", "Captures"] }},
                {{ choisir = "Lien" }}, {{ touche = "Entree" }}, {{ montre = "Lien" }},
                {{ active = false }}, {{ renomme = ["Lien", "Lien 2"] }}, {{ active = true }},
                {{ montre = "Captures" }}
            ]"#
        ),
    );
    let rendu = essai.rendre(&scenario, "retour-jonction.png", &[]);
    rendu.reussi();
    let onglets = onglets(&rendu.journal);
    assert_eq!(onglets.len(), 1, "journal :\n{}", rendu.journal);
    assert!(
        onglets[0].ends_with(r"retour-jonction\Captures"),
        "journal :\n{}",
        rendu.journal
    );
}

#[test]
fn un_renommage_de_recif_suivi_par_l_onglet_cache() {
    // Le scénario `dossier-renomme` : le premier onglet montre « Captures » ; le second
    // remonte au dossier d'essai et y renomme « Captures » par Récif (opération simulée, rien
    // ne change sur le disque). La suite `Deplace` va à chaque fenêtre (`appliquer`) : le
    // premier onglet, caché, est passé sur « Captures 2026 » ; le second n'a pas bougé.
    let essai = Essai::nouveau();
    let scenario = essai.scenario(
        "recif-renomme",
        &format!(
            r#"{CAPTURES}gestes = [
                {{ choisir = "Captures" }}, {{ touche = "Entree" }},
                {{ touche = "T", ctrl = true }}, {{ touche = "Haut", alt = true }},
                {{ touche = "F2" }}, {{ saisie = "Captures 2026" }}, {{ touche = "Entree" }}
            ]"#
        ),
    );
    let rendu = essai.rendre(&scenario, "recif-renomme.png", &[]);
    rendu.reussi();
    let onglets = onglets(&rendu.journal);
    assert_eq!(onglets.len(), 2, "journal :\n{}", rendu.journal);
    assert!(
        onglets[0].ends_with(r"recif-renomme\Captures 2026"),
        "journal :\n{}",
        rendu.journal
    );
    assert!(
        onglets[1].ends_with("recif-renomme"),
        "journal :\n{}",
        rendu.journal
    );
}
