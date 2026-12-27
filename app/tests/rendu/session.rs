//! Une fenêtre de la session (R626 à R629) : ce qui s'y lit, ce qu'elle garde d'un dossier absent, et
//! ce qu'elle fait d'un partage qui ne répond pas.

use super::double::clic;
use super::*;

/// Du second panneau, l'actif, qui en a deux.
const AUTRE_ONGLET: &str = r#"{ touche = "Tab", ctrl = true }"#;

/// Cinq dossiers d'un fichier, et la session de deux panneaux dont `second` est le second.
fn scenario(second: &str, reste: &str) -> String {
    format!(
        "fichiers = [\"A/a.txt:10\", \"B/b.txt:10\", \"C/c.txt:10\", \"D/d.txt:10\", \
         \"E/e.txt:10\"]\nsession = [{{ double = true, second_actif = true, rangees = [\
         {{ onglets = [\"A\", \"B\", \"C\"], actif = 1 }}, {second}] }}]\n{reste}"
    )
}

fn rendre(essai: &Essai, nom: &str, second: &str, reste: &str) -> (Image, String) {
    let scenario = essai.scenario_de(nom, (1920, 1030), &scenario(second, reste));
    let rendu = essai.rendre(&scenario, &format!("{nom}.png"), &[]);
    rendu.reussi();
    let debut = rendu.journal.rfind("Rendu de ").unwrap();
    (Image::lire(&rendu.image), rendu.journal[debut..].to_owned())
}

/// Le dernier dossier de chaque chemin qui suit `avant` au journal, jusqu'à ` : ` ou la fin.
fn dossiers<'a>(journal: &'a str, avant: &str) -> Vec<&'a str> {
    let mut lus: Vec<&str> = journal
        .lines()
        .filter_map(|l| {
            l.split_once(avant)?
                .1
                .split(" : ")
                .next()?
                .rsplit('\\')
                .next()
        })
        .collect();
    lus.sort_unstable();
    lus
}

#[test]
fn seul_l_onglet_montre_est_lu() {
    let second = r#"{ onglets = ["D", "E"], actif = 0 }"#;
    let essai = Essai::nouveau().detaille();
    let (_, journal) = rendre(&essai, "montres", second, "");
    assert_eq!(dossiers(&journal, "Lecture de "), ["B", "D"]);
    // Un autre onglet se lit quand on y va.
    let onglet_a = format!("gestes = [{}]", clic(250, 22));
    let (_, journal) = rendre(&essai, "un-autre", second, &onglet_a);
    assert_eq!(dossiers(&journal, "Lecture de "), ["A", "B", "D"]);
    assert!(journal.contains("Onglet 1 (montré) du premier panneau (actif)"));
}

/// Pendant qu'une fenêtre se compose, ses listes annoncent une vue encore vide, qui peut n'être
/// traitée qu'après la vraie : chaque panneau montre quand même ses éléments.
#[test]
fn les_deux_panneaux_montrent_leurs_elements() {
    let essai = Essai::nouveau();
    let second = r#"{ onglets = ["D", "E"], actif = 0 }"#;
    let (image, _) = rendre(&essai, "deux-listes", second, "");
    // La première ligne de chaque liste (à l'échelle 1), du pictogramme à la fin du nom.
    for (panneau, gauche) in [("premier", 236), ("second", 1056)] {
        let ligne = image.zone(130, 156, gauche, gauche + 90);
        let fond = &ligne[..3];
        assert!(
            ligne.chunks(3).any(|pixel| pixel != fond),
            "rien dans la liste du {panneau} panneau"
        );
    }
}

#[test]
fn un_dossier_absent_garde_son_onglet() {
    let essai = Essai::nouveau();
    let second = r#"{ onglets = ["Absent", "E"], actif = 0 }"#;
    let (absent, journal) = rendre(&essai, "absent", second, "");
    assert!(journal.contains("Onglet 1 (montré) du second panneau (actif)"));
    let ligne = |l: &str| l.contains("Onglet 1") && l.ends_with(r"\Absent");
    assert!(journal.lines().any(ligne), "{journal}");
    // Il dit son erreur là où un dossier vide dit qu'il l'est ; le premier panneau, lui, se lit.
    let vide = scenario(&second.replace("Absent", "Vide"), "").replace("\"A/", "\"Vide/\", \"A/");
    let vide = essai.image(&essai.scenario_de("vide", (1920, 1030), &vide), "vide.png");
    let carte = |image: &Image, gauche| image.zone(130, 900, gauche, gauche + 780);
    assert_ne!(carte(&absent, 1110), carte(&vide, 1110));
    assert_eq!(carte(&absent, 232), carte(&vide, 232));
    // Les autres s'ouvrent.
    let onglet_e = format!("gestes = [{}]", AUTRE_ONGLET);
    let (_, journal) = rendre(&essai, "ailleurs", second, &onglet_e);
    assert!(journal.contains("Onglet 2 (montré) du second panneau (actif)"));
}

#[test]
fn un_partage_qui_ne_repond_pas_laisse_la_fenetre_vivre() {
    let essai = Essai::nouveau().detaille();
    let second = r#"{ onglets = ["D", "E"], actif = 0 }"#;
    // D ne répond pas : la fenêtre se montre, B se lit, puis E s'ouvre et se lit.
    let gestes = format!("muet = \"D\"\ngestes = [{}]", AUTRE_ONGLET);
    let (_, journal) = rendre(&essai, "muet", second, &gestes);
    assert_eq!(dossiers(&journal, "Lecture de "), ["B", "E"]);
    assert!(journal.contains("Onglet 2 (montré) du second panneau (actif)"));
    // Il répond enfin : on y retourne, il est là.
    let gestes = format!(
        "muet = \"D\"\ngestes = [{}, {{ repond = true }}, {}]",
        AUTRE_ONGLET, AUTRE_ONGLET
    );
    let (_, journal) = rendre(&essai, "repond", second, &gestes);
    assert!(dossiers(&journal, "Lecture de ").contains(&"D"));
    assert!(journal.contains("Onglet 1 (montré) du second panneau (actif)"));
}

#[test]
fn seul_un_onglet_un_dossier_ou_la_disposition_change_la_session() {
    let essai = Essai::nouveau();
    let second = r#"{ onglets = ["D", "E"], actif = 0 }"#;
    let changements = |nom: &str, gestes: &str| -> u32 {
        let reste = format!("gestes = [{gestes}]");
        let (_, journal) = rendre(&essai, nom, second, &reste);
        let ligne = journal.lines().find_map(|l| l.split_once("Session : "));
        let nombre = ligne.unwrap().1.split(' ').next().unwrap();
        nombre.parse().unwrap()
    };
    let naissance = changements("rien", "");
    let gestes = [
        // Un choix, un tri, une recherche : rien.
        (0, r#"{ choisir = "d.txt" }"#.to_owned()),
        (
            0,
            r#"{ touche = "f", ctrl = true }, { saisie = "x" }"#.to_owned(),
        ),
        // Un onglet montré, l'autre panneau, la disposition, le second refermé : un chacun.
        (1, AUTRE_ONGLET.to_owned()),
        (1, r#"{ touche = "Tab" }"#.to_owned()),
        (1, r#"{ touche = "F10", ctrl = true }"#.to_owned()),
        (1, r#"{ touche = "F10" }"#.to_owned()),
        // Un nouvel onglet, puis il se ferme.
        (1, r#"{ touche = "t", ctrl = true }"#.to_owned()),
        (
            2,
            r#"{ touche = "t", ctrl = true }, { touche = "w", ctrl = true }"#.to_owned(),
        ),
        // Le dossier parent.
        (1, r#"{ touche = "Haut", alt = true }"#.to_owned()),
    ];
    for (rang, (attendus, geste)) in gestes.into_iter().enumerate() {
        let annonces = changements(&format!("geste-{rang}"), &geste);
        assert_eq!(annonces - naissance, attendus, "{geste}");
    }
}
