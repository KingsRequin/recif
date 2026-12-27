//! La recherche quand Everything ne répond pas : sa note, et le bouton qui le lance.

use super::*;

const FICHIERS: &str = r#"everything = true
fichiers = ["Été/", "Été/note.txt:20@60", "note.txt:10@90", "zoo.pdf:5"]
"#;
/// La note y est sous les filtres.
const PETITE: (u32, u32) = (640, 400);
const CTRL_F: &str = r#"{ touche = "f", ctrl = true }"#;
const T: &str = r#"{ saisie = "t" }"#;
const TAB: &str = r#"{ touche = "Tab" }"#;
const ESPACE: &str = r#"{ touche = "Espace" }"#;
const LOIN: &str = "{ survol = [-1.0, -1.0] }";
const LANCE: &str = "{ everything_lance = true }";

fn rendre(sans: &str, gestes: &[&str]) -> Image {
    let essai = Essai::nouveau();
    let contenu = format!("{sans}{FICHIERS}gestes = [{}]", gestes.join(", "));
    let scenario = essai.scenario_de("sans", PETITE, &contenu);
    let rendu = essai.rendre(&scenario, "sans.png", &[]);
    rendu.reussi();
    Image::lire(&rendu.image)
}

/// La barre d'adresse, les filtres et la liste.
fn carte(image: &Image) -> Vec<u8> {
    image.zone(42, 350, 70, 630)
}

const ARRETE: &str = "sans_everything = \"arrete\"\n";

/// Le bouton au clavier : Everything lancé, la note s'en va, la liste remonte, et le clavier revient au champ.
#[test]
fn everything_lance_la_recherche_reprend_et_le_clavier_revient_au_champ() {
    let au_bouton = [&[CTRL_F, T][..], &[TAB; 8]].concat();
    let avec = |suite: &[&str]| carte(&rendre(ARRETE, &[&au_bouton[..], suite, &[LOIN]].concat()));
    assert!(avec(&[]) != avec(&[ESPACE]), "le bouton dit qu'il lance");
    let normale = |suite: &[&str]| {
        carte(&rendre(
            "",
            &[&[CTRL_F, T, CTRL_F][..], suite, &[LOIN]].concat(),
        ))
    };
    assert!(avec(&[ESPACE, LANCE]) == normale(&[]));
    // Une lettre de plus va au champ.
    assert!(avec(&[ESPACE, LANCE, T]) == normale(&[T]));
}

/// Everything lancé, les deux panneaux ont les tailles de leurs dossiers, qu'ils y cherchent ou non.
#[test]
fn everything_lance_les_dossiers_montres_ont_leur_taille() {
    const F10: &str = r#"{ touche = "F10" }"#;
    const ECHAP: &str = r#"{ touche = "Echap" }"#;
    let essai = Essai::nouveau();
    let rendre = |nom: &str, sans: &str, gestes: &[&str]| {
        let gestes = [&[F10, CTRL_F, T][..], gestes, &[ECHAP, ECHAP, LOIN]].concat();
        let contenu = format!(
            "{sans}{FICHIERS}tailles = {{ \"Été\" = 5242880 }}\ngestes = [{}]",
            gestes.join(", ")
        );
        let scenario = essai.scenario_de(nom, (1600, 500), &contenu);
        let rendu = essai.rendre(&scenario, &format!("{nom}.png"), &[]);
        rendu.reussi();
        Image::lire(&rendu.image)
    };
    let au_bouton = [&[TAB; 8][..], &[ESPACE]].concat();
    let lance = rendre("lance", ARRETE, &[&au_bouton[..], &[LANCE]].concat());
    let arrete = rendre("arrete", ARRETE, &au_bouton);
    let normale = rendre("normale", "", &[]);
    // Chaque panneau a sa liste sous ses en-têtes.
    for (gauche, droite) in [(230, 785), (1000, 1580)] {
        let liste = |image: &Image| image.zone(120, 440, gauche, droite);
        assert!(
            liste(&arrete) != liste(&normale),
            "des comptes, de {gauche} à {droite}"
        );
        assert!(
            liste(&lance) == liste(&normale),
            "des tailles, de {gauche} à {droite}"
        );
    }
}

/// Un lancement raté se dit en bas ; la note et son bouton restent.
#[test]
fn un_lancement_rate_se_dit_dans_la_barre() {
    let clic = "{ clic = [560.0, 142.0] }";
    let avant = rendre(ARRETE, &[CTRL_F, T, LOIN]);
    let rate = rendre(
        ARRETE,
        &[CTRL_F, T, clic, "{ everything_lance = false }", LOIN],
    );
    assert!(carte(&rate) == carte(&avant));
    assert!(rate.barre_d_etat() != avant.barre_d_etat());
}

/// Chaque état a sa note ; sans Everything sur le PC, pas de bouton.
#[test]
fn chaque_etat_a_sa_note() {
    let note = |sans: &str| {
        let sans = format!("sans_everything = \"{sans}\"\n");
        rendre(&sans, &[CTRL_F, T, LOIN]).zone(126, 160, 70, 630)
    };
    let etats = [
        "arrete",
        "pas_installe",
        "en_chargement",
        "hors_index",
        "muet",
    ]
    .map(note);
    for (i, etat) in etats.iter().enumerate() {
        assert!(!etats[..i].contains(etat), "l'état {i}");
    }
}
