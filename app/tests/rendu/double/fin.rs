//! Le second panneau refermé, rouvert, ou devenu l'unique.

use super::*;

#[test]
fn referme_puis_rouvert_le_second_retrouve_son_dossier() {
    let essai = Essai::nouveau();
    let captures = captures_a_droite();
    // Refermé quand il était actif : le premier reprend l'actif, et le garde à la réouverture.
    let (_, journal) = rendu(&essai, "f10-retour", &[&captures, F10, F10]);
    attendre(&journal, &[(PREMIER_ACTIF, ""), (SECOND, "Captures")]);
    // Sa recherche, ouverte par Ctrl+F ou en tapant, puis rouverte avec lui, ne prend pas le clavier : Suppr
    // va au premier.
    for ouvrir in [r#"{ touche = "F", ctrl = true }"#, r#"{ attendre = 0 }"#] {
        let (_, journal) = rendu(
            &essai,
            "f10-recherche",
            &[
                F10,
                &clic(DROITE, LIGNE_1),
                ouvrir,
                r#"{ saisie = "o" }"#,
                F10,
                r#"{ choisir = "notes.txt" }"#,
                F10,
                r#"{ touche = "Suppr" }"#,
            ],
        );
        attendre(&journal, &[(PREMIER_ACTIF, ""), (SECOND, "")]);
        let faites = operations(&journal).len();
        assert_eq!(faites, 1, "{ouvrir}, journal :\n{journal}");
    }
}

#[test]
fn une_fenetre_resservie_est_simple() {
    let essai = Essai::nouveau();
    let captures = captures_a_droite();
    let rouverte = r#"{ fenetre = "rouverte" }"#;
    let (neuve, _) = rendu(&essai, "resservie", &[r#"{ attendre = 0 }"#]);
    let disposition = r#"{ touche = "F10", ctrl = true }"#;
    let (image, journal) = rendu(&essai, "resservie", &[&captures, disposition, rouverte]);
    attendre(&journal, &[("1 (montré)", "")]);
    assert!(
        cartes(&image) == cartes(&neuve),
        "la fenêtre garde quelque chose du double"
    );
    // Rien du second d'avant ne revient, ni sa disposition forcée.
    let (double, _) = rendu(&essai, "resservie", &[F10]);
    let (image, journal) = rendu(
        &essai,
        "resservie",
        &[&captures, disposition, rouverte, F10],
    );
    attendre(&journal, &[(PREMIER_ACTIF, ""), (SECOND, "")]);
    assert!(
        cartes(&image) == cartes(&double),
        "la disposition est restée"
    );
}

#[test]
fn fermer_le_dernier_onglet_d_un_panneau_laisse_l_autre() {
    let essai = Essai::nouveau();
    let captures = captures_a_droite();
    let ctrl_w = r#"{ touche = "W", ctrl = true }"#;
    // Celui du second finit le double ; celui du premier fait du second l'unique.
    let (_, journal) = rendu(&essai, "dernier-onglet", &[&captures, ctrl_w]);
    attendre(&journal, &[("1 (montré)", "")]);
    let (image, journal) = rendu(
        &essai,
        "dernier-onglet",
        &[&captures, r#"{ touche = "Tab" }"#, ctrl_w],
    );
    attendre(&journal, &[("1 (montré)", "Captures")]);
    // Sa liste est bien celle qui se montre, dans toute la largeur.
    let (attendue, _) = rendu(
        &essai,
        "dernier-onglet",
        &[r#"{ choisir = "Captures" }"#, r#"{ touche = "Entree" }"#],
    );
    let sans_adresse = |i: &Image| i.zone(90, 980, 221, 1911);
    let (image, attendue) = (sans_adresse(&image), sans_adresse(&attendue));
    // Le choix de `capture.png` (le clic, puis Entrée) reste à l'onglet : les tailles se comparent.
    assert_eq!(image.len(), attendue.len());
    assert!(image == attendue, "la liste montrée n'est pas la sienne");
}

#[test]
fn rouvert_le_second_retrouve_son_defilement_et_son_chemin_replie() {
    let essai = Essai::nouveau();
    let noms: Vec<String> = (0..80)
        .map(|i| format!("\"f{i:02}.txt:{}\"", 100 + i))
        .collect();
    let fichiers = format!("fichiers = [{}]\n", noms.join(", "));
    let molette = format!("{{ molette = [{DROITE}.0, 600.0, -300.0] }}");
    // Le pointeur part de la liste : la ligne survolée ne compte pas.
    let loin = "{ survol = [1066.0, 300.0] }";
    let rendre = |gestes: &[&str]| {
        let (image, journal) = rendu_de(&essai, "defilement-au-retour", LARGE, &fichiers, gestes);
        attendre(&journal, &[(PREMIER_ACTIF, ""), (SECOND, "")]);
        (cartes(&image), image.zone(45, 85, 1099, 1911))
    };
    let (en_haut, _) = rendre(&[F10, loin]);
    let (defile, adresse) = rendre(&[F10, &molette, loin]);
    assert!(en_haut[1] != defile[1], "rien n'a défilé");
    let (retour, adresse_au_retour) = rendre(&[F10, &molette, loin, F10, F10]);
    assert!(adresse_au_retour == adresse, "le chemin a changé");
    assert!(retour[1] == defile[1], "le défilement s'est perdu");
    assert!(retour[0] == defile[0], "le premier a bougé");
}
