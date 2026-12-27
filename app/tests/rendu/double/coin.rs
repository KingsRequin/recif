//! Le coin de la barre de titre à deux panneaux : la bascule, et les onglets qui s'arrêtent avant ;
//! une fenêtre qui n'a la place que d'un panneau.

use super::*;

/// Ce que la fenêtre annonce cliquable dans sa bande de titre à la fin du rendu, de gauche à
/// droite : le bouton de la barre latérale, les rangées d'onglets, puis le coin.
pub(crate) fn blocs_du_titre(journal: &str) -> Vec<(f32, f32)> {
    let mut annonces = journal.lines().rev();
    let annonce = annonces.find(|l| l.contains("Annonce des zones du titre"));
    let blocs = annonce.unwrap().split_once("actives ").unwrap().1;
    let bloc = |b: &str| {
        let (gauche, droite) = b.split_once("..").unwrap();
        (gauche.parse().unwrap(), droite.parse().unwrap())
    };
    blocs.split(' ').map(bloc).collect()
}

#[test]
fn les_onglets_ne_passent_pas_sous_le_coin() {
    let essai = Essai::nouveau();
    let onglets_a_foison = [r#"{ touche = "T", ctrl = true }"#; 12].join(", ");
    let empiler = r#"{ touche = "F10", ctrl = true }"#;
    let apercu = r#"{ touche = "P", alt = true }"#;
    let tab = r#"{ touche = "Tab" }"#;
    for (rangees, gestes) in [
        (2, vec![&onglets_a_foison[..], F10, tab, &onglets_a_foison]),
        (
            2,
            vec![&onglets_a_foison, F10, tab, &onglets_a_foison, apercu],
        ),
        (
            1,
            vec![&onglets_a_foison, F10, tab, &onglets_a_foison, empiler],
        ),
        (
            1,
            vec![
                &onglets_a_foison,
                F10,
                tab,
                &onglets_a_foison,
                empiler,
                apercu,
            ],
        ),
    ] {
        let (_, journal) = rendu(&essai, "coin", &gestes);
        let mut blocs = blocs_du_titre(&journal);
        let coin = blocs.pop().unwrap();
        blocs.remove(0);
        assert_eq!(blocs.len(), rangees, "{journal}");
        assert!(
            blocs.last().unwrap().1 <= coin.0 - 40.0,
            "sous le coin : {journal}"
        );
        if let [un, deux] = blocs[..] {
            assert!(un.1 < deux.0, "l'une sur l'autre : {journal}");
        }
    }
}

#[test]
fn la_bascule_du_coin_fait_comme_f10() {
    let essai = Essai::nouveau();
    // Le coin commence par elle ; le pointeur s'en va ensuite.
    let loin = "{ survol = [1066.0, 500.0] }";
    let bascule = |gestes: &[&str]| {
        let (_, journal) = rendu(&essai, "bascule", gestes);
        clic(blocs_du_titre(&journal).last().unwrap().0 as u32 + 16, 20)
    };
    let simple = bascule(&[loin]);
    let (clique, journal) = rendu(&essai, "bascule", &[&simple, loin]);
    attendre(&journal, &[(PREMIER_ACTIF, ""), (SECOND, "")]);
    let (touche, _) = rendu(&essai, "bascule", &[F10, loin]);
    assert!(clique.pixels == touche.pixels, "F10 donne autre chose");
    let (_, journal) = rendu(&essai, "bascule", &[&simple, &simple]);
    attendre(&journal, &[("1 (montré)", "")]);
    // Un nom refusé garde la fenêtre comme elle est, comme pour F10.
    let nommer = r#"{ choisir = "notes.txt" }, { touche = "F2" }"#;
    let refuse = [nommer, r#"{ saisie = "a:b" }"#, &simple].join(", ");
    let (_, journal) = rendu(&essai, "bascule", &[&refuse]);
    attendre(&journal, &[("1 (montré)", "")]);
}

#[test]
fn en_640_par_400_tab_montre_l_autre_dossier() {
    let essai = Essai::nouveau();
    let tab = r#"{ touche = "Tab" }"#;
    let ouvrir = r#"{ choisir = "Captures" }, { touche = "Entree" }"#;
    let rendre = |gestes: &[&str]| rendu_de(&essai, "un-seul", (640, 400), FICHIERS, gestes);
    let (simple, _) = rendre(&[r#"{ attendre = 0 }"#]);
    let (premier, journal) = rendre(&[F10]);
    attendre(&journal, &[(PREMIER_ACTIF, ""), (SECOND, "")]);
    // Tout sauf le coin (à partir de 416 px), où la bascule reste allumée : F10 a bien agi.
    let hors_du_coin = |i: &Image| [i.zone(0, 40, 0, 400), i.bande(40, 400).to_vec()];
    assert!(
        hors_du_coin(&premier) == hors_du_coin(&simple),
        "un seul panneau, comme en simple"
    );
    assert_ne!(premier.pixel(432, 8), simple.pixel(432, 8), "la bascule");
    let (captures, _) = rendre(&[ouvrir]);
    let (second, journal) = rendre(&[F10, tab, ouvrir]);
    attendre(&journal, &[(PREMIER, ""), (SECOND_ACTIF, "Captures")]);
    assert!(
        second.sous_l_adresse() == captures.sous_l_adresse(),
        "le second ne se montre pas à la place du premier"
    );
    let (retour, journal) = rendre(&[F10, tab, ouvrir, tab]);
    attendre(&journal, &[(PREMIER_ACTIF, ""), (SECOND, "Captures")]);
    assert!(
        retour.pixels == premier.pixels,
        "Tab n'a pas rendu le premier"
    );
}
