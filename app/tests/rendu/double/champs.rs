//! Les champs de deux panneaux : le nom en cours, la recherche, la saisie d'un chemin.

use super::*;

#[test]
fn changer_de_panneau_attend_un_nom_valide() {
    let essai = Essai::nouveau();
    let nommer = |nom: &str| {
        format!(
            r#"{F10}, {{ choisir = "notes.txt" }}, {{ touche = "F2" }}, {{ saisie = "{nom}" }}, {}"#,
            clic(DROITE, LIGNE_1)
        )
    };
    let refuse = nommer("a:b");
    let (avant, journal) = rendu(&essai, "nom-en-face", &[&refuse]);
    attendre(&journal, &[(PREMIER_ACTIF, ""), (SECOND, "")]);
    assert!(operations(&journal).is_empty(), "{journal}");
    // Le champ est resté, avec le clavier : une frappe de plus s'y voit.
    let (apres, _) = rendu(&essai, "nom-en-face", &[&refuse, r#"{ saisie = "c" }"#]);
    assert!(
        cartes(&apres)[0] != cartes(&avant)[0],
        "le champ n'a plus le clavier"
    );
    // Un nom permis se valide, puis le clic a lieu.
    let (_, journal) = rendu(&essai, "nom-en-face", &[&nommer("mémo")]);
    attendre(&journal, &[(PREMIER, ""), (SECOND_ACTIF, "")]);
    let vues = operations(&journal);
    assert!(vues.len() == 1 && vues[0].contains("mémo"), "{vues:?}");
}

#[test]
fn f10_depuis_la_recherche_ouvre_le_second_panneau() {
    let essai = Essai::nouveau();
    let chercher = r#"{ touche = "F", ctrl = true }"#;
    let (dedans, journal) = rendu(
        &essai,
        "f10-cherche",
        &[chercher, r#"{ saisie = "no" }"#, F10, r#"{ saisie = "t" }"#],
    );
    attendre(&journal, &[(PREMIER_ACTIF, ""), (SECOND, "")]);
    // Le clavier est resté dans la recherche : la frappe d'après s'y ajoute.
    let (dabord, _) = rendu(
        &essai,
        "f10-cherche",
        &[chercher, r#"{ saisie = "not" }"#, F10],
    );
    assert!(
        dedans.pixels == dabord.pixels,
        "la recherche a perdu la frappe"
    );
}

#[test]
fn un_clic_dans_la_recherche_d_en_face_y_met_le_clavier() {
    let essai = Essai::nouveau();
    let chercher = r#"{ touche = "F", ctrl = true }"#;
    let dans_le_champ = clic(500, 64);
    let en_face = clic(DROITE, LIGNE_1);
    // « p » laisse Captures et Photos à gauche ; « ph », Photos seul.
    let rendre = |gestes: &[&str]| {
        let (image, journal) = rendu(&essai, "recherche-en-face", gestes);
        attendre(&journal, &[(PREMIER_ACTIF, ""), (SECOND, "")]);
        let [gauche, _] = cartes(&image);
        gauche
    };
    let p = r#"{ saisie = "p" }"#;
    let h = r#"{ saisie = "h" }"#;
    let attendue = rendre(&[chercher, r#"{ saisie = "ph" }"#, F10]);
    assert!(attendue != rendre(&[chercher, p, F10]), "rien à distinguer");
    // Depuis la recherche d'en face, puis depuis la saisie d'un chemin, qui se ferme.
    let adresse = r#"{ touche = "L", ctrl = true }"#;
    for ouvert in [chercher, adresse] {
        assert!(
            rendre(&[chercher, p, F10, &en_face, ouvert, &dans_le_champ, h]) == attendue,
            "la frappe n'est pas allée au champ cliqué, après {ouvert}"
        );
    }
}

#[test]
fn le_champ_de_renommage_ne_s_ouvre_que_dans_l_actif() {
    let essai = Essai::nouveau();
    let choisir = r#"{ choisir = "notes.txt" }"#;
    let (avant, _) = rendu(&essai, "un-champ", &[F10, choisir]);
    let (pendant, _) = rendu(
        &essai,
        "un-champ",
        &[
            F10,
            choisir,
            r#"{ touche = "F2" }"#,
            r#"{ saisie = "zzz" }"#,
        ],
    );
    assert!(cartes(&pendant)[0] != cartes(&avant)[0], "pas de champ");
    assert!(
        cartes(&pendant)[1] == cartes(&avant)[1],
        "le champ ou son texte se voit en face"
    );
}

#[test]
fn une_frappe_dans_la_recherche_d_en_face_y_garde_le_clavier() {
    // Un nom refusé s'édite à gauche ; le clic dans la recherche de droite et la première lettre
    // arrivent dans le même tour : le nom s'abandonne, et les touches suivantes restent au champ.
    // Rendu à la liste, le clavier enverrait Suppr aux fichiers (R654).
    let essai = Essai::nouveau();
    let gestes = [
        F10,
        &clic(DROITE, LIGNE_1),
        r#"{ touche = "F", ctrl = true }"#,
        &clic(GAUCHE, LIGNE_3),
        r#"{ touche = "F2" }"#,
        r#"{ saisie = "a:b" }"#,
        &clic(1378, 64),
        r#"{ saisie = "o", aussitot = true }"#,
    ];
    let rendre = |suite: &[&str]| {
        let (image, journal) = rendu(&essai, "frappe-en-face", &[&gestes, suite].concat());
        attendre(&journal, &[(PREMIER, ""), (SECOND_ACTIF, "")]);
        assert!(operations(&journal).is_empty(), "{journal}");
        cartes(&image)[1].clone()
    };
    // « o » laisse Photos et notes.txt ; « ot », aussi ; « oto », rien que Photos.
    let o = rendre(&[r#"{ touche = "Suppr" }"#]);
    let oto = rendre(&[r#"{ saisie = "to" }"#]);
    assert!(o != oto, "la suite de la frappe n'est pas allée au champ");
}
