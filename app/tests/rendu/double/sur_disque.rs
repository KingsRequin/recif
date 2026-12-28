//! F7 et F8 de bout en bout : du geste dans la fenêtre au disque, par le vrai moteur de Windows, dans
//! le dossier d'essai. Chaque fichier a sa taille à lui : elle dit lequel il est. En essai, un nom
//! déjà pris renomme le nouveau venu, là où Windows demanderait.

use super::*;

const TAB: &str = r#"{ touche = "Tab" }"#;
const ANNULER: &str = r#"{ touche = "Z", ctrl = true }"#;

/// Les fichiers du dossier d'essai à la fin du rendu, avec leur taille.
fn sur_le_disque(journal: &str) -> Vec<&str> {
    let mut fichiers: Vec<&str> = (journal.lines())
        .filter_map(|l| Some(l.split_once("Sur le disque : ")?.1))
        .collect();
    fichiers.sort_unstable();
    fichiers
}

#[test]
fn f7_f8_un_nom_pris_puis_ctrl_z() {
    let essai = Essai::nouveau();
    // Sans animations : la surveillance peut n'annoncer un fichier qu'à la fin du rendu.
    let fichiers = r#"operations = "reelles"
animations = false
fichiers = ["Captures/", "Captures/pris.txt:40", "copie.txt:10", "deplace.txt:20", "pris.txt:30"]
"#;
    let captures = captures_a_droite();
    let envoyer =
        |nom: &str, touche: &str| format!(r#"{{ choisir = "{nom}" }}, {{ touche = "{touche}" }}"#);
    let envois = [
        envoyer("copie.txt", "F7"),
        envoyer("deplace.txt", "F8"),
        envoyer("pris.txt", "F8"),
    ];
    let apres = |suite: &[&str]| {
        let [a, b, c] = &envois;
        let gestes = [&[&captures[..], TAB, a, b, c], suite].concat();
        let (_, journal) = rendu_de(&essai, "disque", LARGE, fichiers, &gestes);
        assert!(operations(&journal).is_empty(), "simulée : {journal}");
        journal
    };
    let journal = apres(&[]);
    // Windows traduit la mention ajoutée en cas de conflit. Le fichier de 30 octets
    // doit être arrivé dans Captures sous un autre nom, avec son radical et son extension.
    let mut fichiers = sur_le_disque(&journal);
    let rang = fichiers
        .iter()
        .position(|f| f.ends_with(" (30)"))
        .unwrap_or_else(|| panic!("déplacement absent : {fichiers:?}"));
    let arrivee = fichiers.remove(rang);
    let mention = arrivee
        .strip_prefix(r"Captures\pris - ")
        .and_then(|nom| nom.strip_suffix(".txt (30)"))
        .unwrap_or_else(|| panic!("nom inattendu : {arrivee}"));
    assert!(
        !mention.trim().is_empty() && !mention.contains(['\\', '/']),
        "{arrivee}"
    );
    assert_eq!(
        fichiers,
        [
            r"Captures\copie.txt (10)",
            r"Captures\deplace.txt (20)",
            r"Captures\pris.txt (40)",
            "copie.txt (10)",
        ]
    );
    // Chaque Ctrl+Z ramène un déplacement ; la copie reste (son annulation irait à la corbeille).
    let journal = apres(&[ANNULER]);
    assert_eq!(
        sur_le_disque(&journal),
        [
            r"Captures\copie.txt (10)",
            r"Captures\deplace.txt (20)",
            r"Captures\pris.txt (40)",
            "copie.txt (10)",
            "pris.txt (30)",
        ]
    );
    let journal = apres(&[ANNULER, ANNULER]);
    assert_eq!(
        sur_le_disque(&journal),
        [
            r"Captures\copie.txt (10)",
            r"Captures\pris.txt (40)",
            "copie.txt (10)",
            "deplace.txt (20)",
            "pris.txt (30)",
        ]
    );
}
