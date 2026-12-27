//! « Ici », « Partout » et les filtres : au clavier, à la souris, et d'un onglet à l'autre.
//!
//! À 640 × 400, la rangée de filtres descend la liste de 40 px : sa première ligne est vers y = 177.

use super::double::{F10, clic};
use super::*;

/// « t » trouve ici `Été`, `note.txt` et `tri.png`, puis ce que contient `Été`.
const FICHIERS: &str = r#"everything = true
fichiers = ["Été/", "Été/note.txt:20@60", "Été/toit.png:30@30", "note.txt:10@90", "tri.png:40", "zoo.pdf:5"]
"#;
const PETITE: (u32, u32) = (640, 400);
const LARGE: (u32, u32) = (1920, 1030);
const CTRL_F: &str = r#"{ touche = "f", ctrl = true }"#;
const CTRL_MAJ_F: &str = r#"{ touche = "F", ctrl = true, maj = true }"#;
const T: &str = r#"{ saisie = "t" }"#;
const TAB: &str = r#"{ touche = "Tab" }"#;
const ESPACE: &str = r#"{ touche = "Espace" }"#;
const ECHAP: &str = r#"{ touche = "Echap" }"#;
const BAS: &str = r#"{ touche = "Bas" }"#;
const SUPPR: &str = r#"{ touche = "Suppr" }"#;
const LOIN: &str = "{ survol = [-1.0, -1.0] }";

fn rendre_de(taille: (u32, u32), gestes: &[&str]) -> (Image, String) {
    rendre_regle(taille, "", gestes)
}

/// Le même, avec d'autres réglages du scénario.
fn rendre_regle(taille: (u32, u32), reglages: &str, gestes: &[&str]) -> (Image, String) {
    let essai = Essai::nouveau();
    let contenu = format!("{reglages}{FICHIERS}gestes = [{}]", gestes.join(", "));
    let rendu = essai.rendre(
        &essai.scenario_de("portee", taille, &contenu),
        "portee.png",
        &[],
    );
    rendu.reussi();
    (Image::lire(&rendu.image), rendu.journal)
}

fn rendre(gestes: &[&str]) -> Image {
    rendre_de(PETITE, gestes).0
}

/// Les lignes de la liste, sous la rangée de filtres.
fn liste(image: &Image) -> Vec<u8> {
    image.zone(163, 350, 70, 630)
}

/// La barre d'adresse, les filtres et la liste.
fn carte(image: &Image) -> Vec<u8> {
    image.zone(42, 350, 70, 630)
}

/// La recherche de « t », puis le clavier `tabs` boutons plus loin.
fn apres_tab(tabs: usize, suite: &[&str]) -> Vec<String> {
    let debut = [CTRL_F, T].into_iter();
    (debut.chain(std::iter::repeat_n(TAB, tabs)))
        .chain(suite.iter().copied())
        .map(str::to_owned)
        .collect()
}

fn rendre_apres_tab(tabs: usize, suite: &[&str]) -> Image {
    let gestes = apres_tab(tabs, suite);
    rendre(&gestes.iter().map(String::as_str).collect::<Vec<_>>())
}

#[test]
fn ctrl_maj_f_cherche_partout() {
    let ici = liste(&rendre(&[CTRL_F, T]));
    let partout = liste(&rendre(&[CTRL_MAJ_F, T]));
    assert!(ici != partout);
    // Déjà ouverte, elle y passe, avec son texte ; Ctrl+F et F3 n'en reviennent pas.
    assert!(liste(&rendre(&[CTRL_F, T, CTRL_MAJ_F])) == partout);
    let f3 = r#"{ touche = "F3" }"#;
    assert!(liste(&rendre(&[CTRL_MAJ_F, T, CTRL_F, f3])) == partout);
    // Fermée, la suivante repart d'ici, et une lettre tapée dans la liste aussi.
    assert!(liste(&rendre(&[CTRL_MAJ_F, T, ECHAP, CTRL_F, T])) == ici);
    assert!(liste(&rendre(&[CTRL_MAJ_F, T, ECHAP, T])) == ici);
}

#[test]
fn tab_mene_a_la_portee_puis_aux_filtres() {
    let partout = liste(&rendre(&[CTRL_MAJ_F, T]));
    assert!(liste(&rendre_apres_tab(2, &[ESPACE])) == partout);
    let entree = r#"{ touche = "Entree" }"#;
    assert!(liste(&rendre_apres_tab(2, &[entree])) == partout);
    // Ici est déjà allumé.
    let ici = liste(&rendre(&[CTRL_F, T]));
    assert!(liste(&rendre_apres_tab(1, &[ESPACE])) == ici);
    // Une autre liste pour chaque filtre ; aucun son ni vidéo.
    let vues: Vec<Vec<u8>> = (3..8)
        .map(|tabs| liste(&rendre_apres_tab(tabs, &[ESPACE])))
        .collect();
    let [images, videos, sons, documents, dossiers] = &vues[..] else {
        panic!()
    };
    assert!(videos == sons, "ni vidéo ni son");
    for (a, b) in [
        (images, documents),
        (documents, dossiers),
        (dossiers, videos),
    ] {
        assert!(a != b && *a != ici);
    }
    // Deux fois éteint.
    assert!(liste(&rendre_apres_tab(3, &[ESPACE, ESPACE])) == ici);
    // Après le dernier, la liste : Suppr y agit. Avant, non.
    let supprime = |tabs| {
        let gestes = apres_tab(tabs, &[BAS, SUPPR]);
        let gestes: Vec<&str> = gestes.iter().map(String::as_str).collect();
        operations(&rendre_de(PETITE, &gestes).1).len()
    };
    assert_eq!(supprime(8), 1);
    let sur_un_filtre = apres_tab(5, &[SUPPR]);
    let gestes: Vec<&str> = sur_un_filtre.iter().map(String::as_str).collect();
    assert_eq!(operations(&rendre_de(PETITE, &gestes).1), [""; 0]);
}

#[test]
fn echap_et_bas_partent_d_un_bouton_comme_du_champ() {
    let ferme = rendre(&[BAS]);
    for tabs in [1, 5] {
        assert!(rendre_apres_tab(tabs, &[ECHAP, BAS]).pixels == ferme.pixels);
        assert!(rendre_apres_tab(tabs, &[BAS]).pixels == rendre(&[CTRL_F, T, BAS]).pixels);
    }
}

/// Le bouton garde le clavier quand la fenêtre le perd et le reprend.
#[test]
fn un_bouton_garde_le_clavier_au_retour_de_la_fenetre() {
    let retour = r#"{ active = false }, { active = true }"#;
    let garde = rendre_apres_tab(3, &[retour, ESPACE]);
    assert!(garde.pixels == rendre_apres_tab(3, &[ESPACE]).pixels);
}

#[test]
fn la_portee_et_les_filtres_attendent_leur_onglet() {
    let nouvel = r#"{ touche = "t", ctrl = true }"#;
    let revenir = r#"{ touche = "Tab", ctrl = true }"#;
    let filtre = [CTRL_MAJ_F, T, TAB, TAB, TAB, ESPACE, BAS];
    let avant = rendre(&filtre);
    let revenu = rendre(&[&filtre[..], &[nouvel, CTRL_F, revenir, BAS]].concat());
    // Le clavier : le champ le reprend, ↓ le rend à la liste.
    assert!(carte(&avant) == carte(&revenu));
    let autre = rendre(&[&filtre[..], &[nouvel]].concat());
    assert!(carte(&autre) != carte(&avant));
}

/// Un clic sur un filtre d'en face en fait l'actif, et le clavier quitte le champ de l'autre.
#[test]
fn un_filtre_d_en_face_active_son_panneau() {
    let second = clic(1300, 900);
    let premier = clic(420, 900);
    // « Images » du second, le premier bouton après « Filtres ».
    let images = clic(1200, 107);
    let gestes = [F10, &second, CTRL_F, T, &premier, CTRL_F, T, &images, LOIN];
    let vue = |suite: &[&str]| rendre_de(LARGE, &[&gestes[..], suite].concat());
    let droite = |image: &Image| image.zone(130, 900, 1100, 1900);
    let gauche = |image: &Image| image.zone(42, 900, 222, 1030);
    let avant = rendre_de(LARGE, &gestes[..7]).0;
    let (apres, _) = vue(&[]);
    assert!(droite(&apres) != droite(&avant), "le filtre n'a rien fait");
    assert!(gauche(&vue(&[BAS]).0) == gauche(&apres));
    let (_, journal) = vue(&[BAS, SUPPR]);
    let vues = operations(&journal);
    assert!(vues.len() == 1 && vues[0].contains("tri.png"), "{vues:?}");
}

/// Rien ne bouge que le temps : la barre d'état se redessine d'elle-même à 400 ms (R820).
#[test]
fn une_recherche_longue_se_dit_a_400_ms_sans_un_geste() {
    let reglages = "animations = false\nrecherches_retenues = true\n";
    let apres = |ms: u32| {
        let attendre = format!("{{ attendre = {ms} }}");
        rendre_regle(PETITE, reglages, &[CTRL_MAJ_F, T, &attendre]).0
    };
    let [debut, avant, apres] = [1, 399, 400].map(apres);
    assert!(debut.barre_d_etat() == avant.barre_d_etat());
    assert!(avant.barre_d_etat() != apres.barre_d_etat());
}

/// La croix détruit le filtre qui a le clavier, sans que Slint le lui retire. La recherche suivante n'en
/// garde rien : si le champ du nom se ferme dans la fenêtre inactive, le clavier revient à la liste.
#[test]
fn un_bouton_disparu_ne_tient_plus_le_clavier() {
    let retour = r#"{ touche = "F2" }, { active = false }, { disparait = "tri.png" },
                    { active = true }, { touche = "Haut" }"#;
    let suite = [CTRL_F, T, BAS, "{ choisir = 'tri.png' }", retour];
    let attendue = liste(&rendre(&suite));
    let croix = clic(521, 64);
    for (tabs, ferme) in [(1, ECHAP), (5, ECHAP), (1, &croix), (5, &croix)] {
        let avant = apres_tab(tabs, &[ferme]);
        let avant: Vec<&str> = avant.iter().map(String::as_str).collect();
        let vue = liste(&rendre(&[&avant[..], &suite].concat()));
        assert!(vue == attendue, "après {tabs} Tab, {ferme}");
    }
}

/// Taper un chemin pendant une recherche ne la ferme pas : ses filtres restent, la liste ne saute pas.
#[test]
fn taper_un_chemin_garde_les_filtres() {
    let ctrl_l = r#"{ touche = "l", ctrl = true }"#;
    let sous_l_adresse = |gestes: &[&str]| rendre(gestes).zone(90, 350, 70, 630);
    let avant = sous_l_adresse(&[CTRL_F, T]);
    assert!(sous_l_adresse(&[CTRL_F, T, ctrl_l]) == avant);
    assert!(sous_l_adresse(&[CTRL_F, T, ctrl_l, ECHAP]) == avant);
    // Sans recherche, pas de filtres.
    assert!(sous_l_adresse(&[ctrl_l]) == sous_l_adresse(&[LOIN]));
}

/// Dans « Partout », la taille du résultat choisi reste, tant que son dossier tient entier.
#[test]
fn la_taille_du_resultat_choisi_se_montre_dans_partout() {
    let essai = Essai::nouveau();
    let barre = |dossier: &str, taille: u32| {
        let fichiers = format!("everything = true\nfichiers = [\"{dossier}t.txt:{taille}\"]\n");
        let choix = format!("{{ choisir = '{}t.txt' }}", dossier.replace('/', "\\"));
        let contenu = format!(
            "{fichiers}gestes = [{}]",
            [CTRL_MAJ_F, T, &choix].join(", ")
        );
        let rendu = essai.rendre(&essai.scenario_de("p", LARGE, &contenu), "p.png", &[]);
        rendu.reussi();
        Image::lire(&rendu.image).barre_d_etat().to_vec()
    };
    assert!(barre("", 11) != barre("", 77), "la taille ne se voit pas");
    // Un dossier qui prend toute la place la garde pour lui.
    let long = format!("{0}/{0}/{0}/", "un dossier au nom interminable".repeat(2));
    assert!(barre(&long, 11) == barre(&long, 77));
}

/// Sur deux lignes, la taille du résultat choisi ouvre la seconde ; un avis la cache (R1051).
#[test]
fn sur_deux_lignes_la_taille_du_resultat_choisi_cede_a_un_avis() {
    let essai = Essai::nouveau();
    // Seule la taille du fichier change d'un rendu à l'autre : le même nom de scénario, la même adresse.
    let barre = |taille: u32, avis: &str| {
        let contenu = format!(
            "everything = true\nfichiers = [\"note.txt:{taille}\"]\ngestes = [{CTRL_MAJ_F}, {T}, {BAS}{avis}]"
        );
        let scenario = essai.scenario_de("portee", (780, 400), &contenu);
        let rendu = essai.rendre(&scenario, "portee.png", &[]);
        rendu.reussi();
        Image::lire(&rendu.image)
    };
    let bas = |image: &Image| image.zone(362, 399, 290, 620);
    let (petit, gros) = (barre(10, ""), barre(900, ""));
    let differentes: Vec<u32> = (362..399)
        .filter(|&y| petit.zone(y, y + 1, 290, 620) != gros.zone(y, y + 1, 290, 620))
        .collect();
    assert!(!differentes.is_empty(), "la taille se montre");
    assert!(
        differentes[0] >= 371,
        "sur la seconde ligne : {differentes:?}"
    );
    let avis = r#", { avis = "Copié." }"#;
    let (petit, gros) = (barre(10, avis), barre(900, avis));
    assert!(bas(&petit) == bas(&gros), "un avis la cache");
}

/// Une puce à son libellé n'a pas d'infobulle, qui le redirait ; sans lui, elle dit son nom.
#[test]
fn l_infobulle_d_un_filtre_ne_redit_pas_son_libelle() {
    let depliee = r#"{ touche = "b", ctrl = true }"#;
    let attente = "{ attendre = 600 }";
    for (avant, x, une_bulle) in [("", 160.0, false), (depliee, 300.0, true)] {
        let photo = |pointeur: &str| {
            let gestes = [avant, CTRL_F, T, attente, pointeur, attente];
            let gestes: Vec<&str> = gestes.into_iter().filter(|g| !g.is_empty()).collect();
            // Sous la puce, là où l'infobulle descend.
            rendre(&gestes).zone(124, 145, 70, 630)
        };
        let survol = format!("{{ survol = [{x:?}, 107.0] }}");
        assert_eq!(photo(LOIN) != photo(&survol), une_bulle, "à {x}");
    }
}
