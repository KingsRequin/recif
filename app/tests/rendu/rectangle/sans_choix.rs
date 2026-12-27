//! Le choix vidé par un clic sur le fond ou un rectangle vide laisse le curseur où il était (R907) : le
//! clavier n'agit pas pour autant sur son élément.

use super::*;

#[test]
fn entree_n_ouvre_que_ce_qui_est_choisi() {
    const ENTREE: &str = r#"{ touche = "Entree" }"#;
    const EN_PANNE: &str = "{ lancements_en_panne = true }";
    let contenu = "fichiers = [\"D/\", \"D/dedans.txt:2048\", \"f.txt:2048\"]\n";
    let rendre = |nom: &str, gestes: &[&str]| rendre(nom, contenu, gestes).0;
    // La barre d'état : un fichier qui s'ouvre y dit sa panne, un dossier son seul élément.
    let vue = |image: &Image| image.zone(355, 391, 73, 470);
    let vide =
        r#"{ appui = [400.0, 330.0] }, { survol = [380.0, 300.0] }, { relache = [380.0, 300.0] }"#;
    for (nom, geste) in [("clic", &*a("clic", 400, 330)), ("rectangle", vide)] {
        for element in ["f.txt", "D"] {
            let choisi = choisir(&[element]);
            let debut = [EN_PANNE, &choisi, geste];
            let sans = rendre(&format!("{nom}-{element}-sans"), &debut);
            let avec = [&debut[..], &[ENTREE]].concat();
            let avec = rendre(&format!("{nom}-{element}-entree"), &avec);
            assert!(
                vue(&sans) == vue(&avec),
                "{nom} : Entrée a ouvert {element}"
            );
        }
    }
    for element in ["f.txt", "D"] {
        let choisi = choisir(&[element]);
        let sans = rendre(&format!("{element}-choisi"), &[EN_PANNE, &choisi]);
        let ouvert = rendre(&format!("{element}-ouvert"), &[EN_PANNE, &choisi, ENTREE]);
        assert!(vue(&sans) != vue(&ouvert), "Entrée n'ouvre plus {element}");
    }
    // Ctrl+clic retire l'élément du curseur : Entrée ouvre celui qui reste choisi, comme « Ouvrir ».
    let retire = [
        &*choisir(&["D", "f.txt"]),
        r#"{ ajouter = "f.txt" }"#,
        ENTREE,
    ];
    let retire = rendre("retire", &retire);
    let ouvert = rendre("retire-attendu", &[&choisir(&["D"]), ENTREE]);
    assert!(vue(&retire) == vue(&ouvert), "D ne s'est pas ouvert");
}

#[test]
fn le_menu_du_fond_au_clavier_s_ouvre_en_haut() {
    // Le curseur est resté sur la dernière ligne, qui n'est plus choisie. La fenêtre est assez haute pour
    // que le menu tienne sous elle.
    let essai = Essai::nouveau();
    let rendre = |nom: &str, gestes: &[&str]| {
        let menu = r#"{ clic = [400.0, 600.0] }, { touche = "Menu" }, { attendre = 300 }"#;
        let gestes = [gestes, &[menu]].concat().join(", ");
        let contenu = format!("{}gestes = [{gestes}]", fichiers(6));
        let scenario = essai.scenario_de(nom, (1000, 1000), &contenu);
        essai
            .image(&scenario, &format!("{nom}.png"))
            .zone(122, 940, 73, 990)
    };
    let reste = rendre("menu-curseur", &[&choisir(&["f5.txt"])]);
    assert!(reste == rendre("menu-sans-curseur", &[]));
}
