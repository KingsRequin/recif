//! Les boutons et les menus d'un panneau quand l'autre est l'actif, ou que leur place change.

use super::*;

const CTRL_F10: &str = r#"{ touche = "F10", ctrl = true }"#;
const ECHAP: &str = r#"{ touche = "Echap" }"#;

#[test]
fn les_assistants_de_l_inactif_s_ouvrent_dans_son_dossier() {
    let essai = Essai::nouveau();
    let captures = captures_a_droite();
    let tab = r#"{ touche = "Tab" }"#;
    for (x, nom) in [(1752, "ClaudeCode("), (1860, "Codex(")] {
        let bouton = clic(x, 64);
        let (_, journal) = rendu(&essai, "en-face", &[&captures, tab, &bouton]);
        attendre(&journal, &[(PREMIER, ""), (SECOND_ACTIF, "Captures")]);
        let lances: Vec<&str> = (journal.lines())
            .filter(|l| l.contains("Lancement fictif, rien n'est lancé"))
            .collect();
        assert!(
            lances.len() == 1
                && lances[0].contains(nom)
                && lances[0].contains(r"en-face\\Captures"),
            "{lances:?}"
        );
    }
}

#[test]
fn f10_et_ctrl_f10_ferment_les_menus_ouverts() {
    let essai = Essai::nouveau();
    let droit = format!(r#"{{ clic = [{GAUCHE}.0, {LIGNE_3}.0], bouton = "droit" }}"#);
    // « ··· », au début du chemin, que seul un panneau étroit replie : le menu de ses dossiers.
    let plis = clic(420, 64);
    let en_double = [(F10, vec![F10]), (CTRL_F10, vec![F10])];
    let partout = [&[(F10, vec![])], &en_double[..]].concat();
    for (menu, ouvrir, cas) in [
        ("d'actions", &droit, &partout[..]),
        ("du chemin", &plis, &en_double[..]),
    ] {
        for (touche, avant) in cas {
            let rendre = |suite: &[&str]| {
                let gestes = [&avant[..], &[ouvrir], suite].concat();
                rendu(&essai, "menus-ouverts", &gestes).0
            };
            let ferme = rendre(&[ECHAP, touche]);
            assert!(
                rendre(&[]).pixels != rendre(&[ECHAP]).pixels,
                "le menu {menu} ne s'est pas ouvert, après {avant:?}"
            );
            assert!(
                rendre(&[touche]).pixels == ferme.pixels,
                "le menu {menu} reste à son ancienne place : {avant:?} puis {touche}"
            );
        }
    }
}
