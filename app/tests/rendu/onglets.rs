//! Les onglets qui se ferment et se rouvrent (Ctrl+Maj+T), et ceux qu'on glisse. Aux mêmes places que
//! `double.rs`.

use super::double::{F10, attendre, captures_a_droite, clic, rendu};
use super::*;

const CTRL_T: &str = r#"{ touche = "T", ctrl = true }"#;
const CTRL_W: &str = r#"{ touche = "W", ctrl = true }"#;
const CTRL_MAJ_T: &str = r#"{ touche = "T", ctrl = true, maj = true }"#;
const ENTREE: &str = r#"{ touche = "Entree" }"#;
const ALT_GAUCHE: &str = r#"{ touche = "Gauche", alt = true }"#;

#[test]
fn ctrl_maj_t_rend_l_onglet_a_son_rang_avec_son_historique() {
    let essai = Essai::nouveau();
    // Le premier de deux onglets va dans Captures, se ferme, et revient.
    let gestes = [
        CTRL_T,
        r#"{ touche = "Tab", ctrl = true }"#,
        r#"{ choisir = "Captures" }"#,
        ENTREE,
        CTRL_W,
        CTRL_MAJ_T,
    ];
    let (_, journal) = rendu(&essai, "rouvert", &gestes);
    attendre(&journal, &[("1 (montré)", "Captures"), ("2", "")]);
    // Son historique est là : Alt+← remonte au dossier d'où il était parti.
    let (_, journal) = rendu(&essai, "rouvert", &[&gestes[..], &[ALT_GAUCHE]].concat());
    attendre(&journal, &[("1 (montré)", ""), ("2", "")]);
}

#[test]
fn ctrl_maj_t_rend_l_onglet_a_son_panneau() {
    let essai = Essai::nouveau();
    // Un onglet du second panneau se ferme, puis l'actif change.
    let captures = captures_a_droite();
    let a_gauche = clic(420, 600);
    let gestes = [&captures, CTRL_T, CTRL_W, &a_gauche, CTRL_MAJ_T];
    let (_, journal) = rendu(&essai, "rouvert-en-face", &gestes);
    attendre(
        &journal,
        &[
            ("1 (montré) du premier panneau", ""),
            ("1 du second panneau (actif)", "Captures"),
            ("2 (montré) du second panneau (actif)", "Captures"),
        ],
    );
    // Fermé avec son panneau, il revient dans celui qui reste, toujours à son rang.
    let (_, journal) = rendu(&essai, "rouvert-en-face", &[&captures, CTRL_W, CTRL_MAJ_T]);
    attendre(&journal, &[("1 (montré)", "Captures"), ("2", "")]);
}

#[test]
fn ctrl_maj_t_sans_rien_de_ferme_ne_fait_rien() {
    let essai = Essai::nouveau();
    let (sans, _) = rendu(&essai, "rien-de-ferme", &[r#"{ attendre = 0 }"#]);
    let (avec, journal) = rendu(&essai, "rien-de-ferme", &[CTRL_MAJ_T]);
    attendre(&journal, &[("1 (montré)", "")]);
    assert!(avec.pixels == sans.pixels, "quelque chose a changé");
    // F10 n'est pas une fermeture : ses onglets l'attendent, Ctrl+Maj+T ne les rend pas.
    let (_, journal) = rendu(&essai, "rien-de-ferme", &[F10, F10, CTRL_MAJ_T]);
    attendre(&journal, &[("1 (montré)", "")]);
}

#[test]
fn ctrl_maj_t_valide_d_abord_le_renommage() {
    let essai = Essai::nouveau();
    // Un nom refusé garde son champ : l'onglet attend, et revient une fois le nom abandonné.
    let renomme = [
        CTRL_T,
        CTRL_W,
        r#"{ choisir = "notes.txt" }"#,
        r#"{ touche = "F2" }"#,
        r#"{ saisie = "a?b" }"#,
        CTRL_MAJ_T,
    ];
    let (_, journal) = rendu(&essai, "rouvert-refuse", &renomme);
    attendre(&journal, &[("1 (montré)", "")]);
    let suite = [r#"{ touche = "Echap" }"#, CTRL_MAJ_T];
    let gestes = [&renomme[..], &suite].concat();
    let (_, journal) = rendu(&essai, "rouvert-refuse", &gestes);
    attendre(&journal, &[("1", ""), ("2 (montré)", "")]);
}

#[test]
fn ctrl_maj_t_rend_l_onglet_a_sa_fenetre() {
    let essai = Essai::nouveau();
    // Un onglet se ferme dans une autre fenêtre, puis l'on appuie dans la première.
    let gestes = |fin: &'static str| {
        let ferme = [r#"{ fenetre = "autre" }"#, CTRL_T, CTRL_W];
        let appuie = [r#"{ fenetre = "premiere" }"#, CTRL_MAJ_T];
        [&ferme[..], &appuie, &[fin]].concat()
    };
    let (_, journal) = rendu(&essai, "sa-fenetre", &gestes(r#"{ attendre = 0 }"#));
    attendre(&journal, &[("1 (montré)", "")]);
    let (_, journal) = rendu(&essai, "sa-fenetre", &gestes(r#"{ fenetre = "autre" }"#));
    attendre(&journal, &[("1", ""), ("2 (montré)", "")]);
    // La sienne fermée, même si elle attend encore sa vidéo, il revient là où l'on appuie.
    for fin in [r#"{ fenetre = "fermee" }"#, r#"{ fenetre = "partante" }"#] {
        let fermee = [r#"{ fenetre = "autre" }"#, CTRL_T, CTRL_W, fin, CTRL_MAJ_T];
        let (_, journal) = rendu(&essai, "sa-fenetre", &fermee);
        attendre(&journal, &[("1", ""), ("2 (montré)", "")]);
    }
}

/// Le premier onglet du premier panneau et du second, puis le bout de leur bande.
const ONGLET: [f32; 2] = [240.0, 22.0];
/// Le second onglet du premier panneau.
const DEUXIEME: [f32; 2] = [370.0, 22.0];
const ONGLET_D_EN_FACE: [f32; 2] = [1118.0, 22.0];
const BOUT: [f32; 2] = [900.0, 22.0];
/// Sous la fenêtre.
const DEHORS: [f32; 2] = [600.0, 1200.0];
/// Une ligne de dossier (`Photos`) dans la liste de gauche, puis de droite.
const LIGNE: [f32; 2] = [420.0, 167.0];
const LIGNE_D_EN_FACE: [f32; 2] = [1300.0, 167.0];
const ECHAP: &str = r#"{ touche = "Echap" }"#;
const AUTRE: &str = r#"{ fenetre = "autre" }"#;

/// Deux onglets : `Captures`, qui se montre, puis le dossier d'essai.
const DEUX: [&str; 4] = [
    CTRL_T,
    r#"{ touche = "Tab", ctrl = true }"#,
    r#"{ choisir = "Captures" }"#,
    ENTREE,
];

/// L'onglet sous `de` est tenu, et emmené jusqu'à `vers`.
fn tenu(de: [f32; 2], vers: [f32; 2]) -> String {
    let ([x, y], [vx, vy]) = (de, vers);
    format!("{{ appui = [{x:?}, {y:?}] }}, {{ survol = [{vx:?}, {vy:?}] }}")
}

fn relache([x, y]: [f32; 2]) -> String {
    format!("{{ relache = [{x:?}, {y:?}] }}")
}

fn glisse(de: [f32; 2], vers: [f32; 2]) -> String {
    format!("{}, {}", tenu(de, vers), relache(vers))
}

/// Ni fichier glissé, ni opération, ni fenêtre demandée.
#[track_caller]
fn rien_d_autre(journal: &str) {
    for trace in ["Glisser fictif", "Opération fictive", "Fenêtre demandée"] {
        assert!(!journal.contains(trace), "« {trace} » :\n{journal}");
    }
}

#[test]
fn un_onglet_glisse_change_de_rang() {
    let essai = Essai::nouveau();
    let apres = |geste: &str| {
        let gestes = [&DEUX[..], &[geste]].concat();
        let (_, journal) = rendu(&essai, "rang", &gestes);
        rien_d_autre(&journal);
        journal
    };
    let avant = [("1 (montré)", "Captures"), ("2", "")];
    // Au bout de sa rangée : il se montre toujours.
    let journal = apres(&glisse(ONGLET, BOUT));
    attendre(&journal, &[("1", ""), ("2 (montré)", "Captures")]);
    // À sa place, ou sur la liste de son panneau : rien.
    attendre(&apres(&glisse(ONGLET, [230.0, 22.0])), &avant);
    attendre(&apres(&glisse(ONGLET, LIGNE)), &avant);
}

#[test]
fn un_onglet_a_peine_bouge_se_clique() {
    let essai = Essai::nouveau();
    let clique = glisse(ONGLET, [242.0, 23.0]);
    let (_, journal) = rendu(&essai, "clique", &[CTRL_T, &clique]);
    attendre(&journal, &[("1 (montré)", ""), ("2", "")]);
    // Glissé puis ramené, il ne s'active pas : ce n'est plus un clic.
    let ramene = format!("{}, {}", tenu(ONGLET, BOUT), relache(ONGLET));
    let (_, journal) = rendu(&essai, "clique", &[CTRL_T, &ramene]);
    attendre(&journal, &[("1", ""), ("2 (montré)", "")]);
}

#[test]
fn un_onglet_passe_dans_l_autre_panneau() {
    let essai = Essai::nouveau();
    let apres = |geste: &str| {
        let gestes = [&DEUX[..], &[F10, geste]].concat();
        let (_, journal) = rendu(&essai, "en-face", &gestes);
        rien_d_autre(&journal);
        journal
    };
    let montre = "1 (montré) du premier panneau";
    // Sur sa rangée, au rang visé ; sur sa carte, même sur un dossier, au bout.
    let journal = apres(&glisse(ONGLET, [1108.0, 22.0]));
    let en_tete = [
        (montre, ""),
        ("1 (montré) du second panneau (actif)", "Captures"),
        ("2 du second panneau (actif)", "Captures"),
    ];
    attendre(&journal, &en_tete);
    let journal = apres(&glisse(ONGLET, LIGNE_D_EN_FACE));
    let au_bout = [
        (montre, ""),
        ("1 du second panneau (actif)", "Captures"),
        ("2 (montré) du second panneau (actif)", "Captures"),
    ];
    attendre(&journal, &au_bout);
    // Le seul de son panneau, qui se ferme.
    let journal = apres(&glisse(ONGLET_D_EN_FACE, LIGNE));
    let seul = [("1", "Captures"), ("2", ""), ("3 (montré)", "Captures")];
    attendre(&journal, &seul);
}

#[test]
fn un_onglet_lache_dehors_ouvre_une_fenetre() {
    let essai = Essai::nouveau();
    let dehors = glisse(ONGLET, DEHORS);
    let sorti = [&DEUX[..], &[&dehors]].concat();
    // Il n'est pas fermé : Ctrl+Maj+T ne le rend pas.
    let (_, journal) = rendu(&essai, "dehors", &[&sorti[..], &[CTRL_MAJ_T]].concat());
    attendre(&journal, &[("1 (montré)", "")]);
    // La souris est au quart de la largeur de la fenêtre neuve, dans sa rangée d'onglets.
    assert!(
        journal.contains("Fenêtre demandée en (280, 1184) : 1280 × 800 px"),
        "journal :\n{journal}"
    );
    let (_, journal) = rendu(&essai, "dehors", &[&sorti[..], &[AUTRE]].concat());
    attendre(&journal, &[("1 (montré)", "Captures")]);
    let (_, journal) = rendu(
        &essai,
        "dehors",
        &[&sorti[..], &[AUTRE, ALT_GAUCHE]].concat(),
    );
    attendre(&journal, &[("1 (montré)", "")]);
}

#[test]
fn un_onglet_sorti_garde_son_defilement() {
    let essai = Essai::nouveau();
    let noms: Vec<String> = (0..400)
        .map(|i| format!("\"f{i:03}.txt:{}\"", 100 + i))
        .collect();
    let fichiers = format!("fichiers = [{}]\n", noms.join(", "));
    // Au milieu, puis tout en bas : la place se redonne entière. À 150 %, la fenêtre neuve se croit
    // d'abord trop haute : elle lit le dossier avant de connaître l'échelle de son écran.
    const DETAILS: &str = r#"{ touche = "6", ctrl = true, maj = true }"#;
    const COMPACTE: &str = r#"{ touche = "5", ctrl = true, maj = true }"#;
    for (vue, bas) in [
        (DETAILS, -300.0),
        (DETAILS, -15000.0),
        (COMPACTE, -310.0),
        (COMPACTE, -15000.0),
    ] {
        let molette = format!("{vue}, {{ molette = [420.0, 400.0, {bas:?}] }}");
        let rendre = |fin: &[&str]| {
            let gestes = [&[CTRL_T, &molette][..], fin].concat().join(", ");
            let scenario = format!("{fichiers}gestes = [{gestes}]");
            let scenario = essai.scenario_de("sorti-defile", (1920, 1030), &scenario);
            let rendu = essai.rendre(&scenario, "sorti-defile.png", &["--echelle", "1.5"]);
            rendu.reussi();
            let image = Image::lire(&rendu.image);
            image.zone(195, 1440, 360, 2866)
        };
        let avant = rendre(&["{ survol = [1066.0, 22.0] }"]);
        let apres = rendre(&[&glisse(DEUXIEME, DEHORS), AUTRE]);
        assert!(
            apres == avant,
            "{vue}, molette {bas} : le défilement s'est perdu"
        );
    }
}

#[test]
fn si_la_fenetre_neuve_ne_nait_pas_l_onglet_se_rouvre() {
    let essai = Essai::nouveau();
    let dehors = glisse(ONGLET, DEHORS);
    let panne = r#"{ lancements_en_panne = true }"#;
    const AVIS: &str = "La fenêtre ne s'est pas ouverte : Ctrl+Maj+T rend l'onglet.";
    let dit = format!(r#"{{ avis = "{AVIS}" }}"#);
    // Un avis le dit, et Ctrl+Maj+T rend l'onglet à son rang, dans son panneau.
    let apres = |fin: &[&str]| {
        let gestes = [&DEUX[..], &[F10, panne, &dehors], fin].concat();
        rendu(&essai, "pas-nee", &gestes)
    };
    let (image, journal) = apres(&[]);
    let premier = "1 (montré) du premier panneau (actif)";
    let second = "1 (montré) du second panneau";
    attendre(&journal, &[(premier, ""), (second, "Captures")]);
    let (attendue, _) = apres(&[&dit]);
    assert!(image.pixels == attendue.pixels, "l'avis ne se dit pas");
    let (_, journal) = apres(&[&clic(1300, 600), CTRL_MAJ_T]);
    let rendu_a_sa_place = [
        (premier, "Captures"),
        ("2 du premier panneau (actif)", ""),
        (second, "Captures"),
    ];
    attendre(&journal, &rendu_a_sa_place);
}

#[test]
fn le_seul_onglet_lache_dehors_reste() {
    let essai = Essai::nouveau();
    let dehors = glisse(ONGLET, DEHORS);
    let (_, journal) = rendu(&essai, "seul-dehors", &[&dehors]);
    attendre(&journal, &[("1 (montré)", "")]);
    rien_d_autre(&journal);
    // Seul dans son panneau, mais pas dans sa fenêtre : il part, et son panneau se ferme.
    let captures = captures_a_droite();
    let (_, journal) = rendu(&essai, "seul-dehors", &[&captures, &dehors]);
    attendre(&journal, &[("1 (montré)", "Captures")]);
    assert!(journal.contains("Fenêtre demandée"), "journal :\n{journal}");
}

#[test]
fn echap_annule_le_glisser() {
    let essai = Essai::nouveau();
    let avant = [("1 (montré)", "Captures"), ("2", "")];
    let tenu = tenu(ONGLET, [700.0, 22.0]);
    // Puis la souris bouge encore, et lâche : rien ne reprend. De même quand la fenêtre perd le
    // clavier.
    for (nom, arret) in [
        ("echap", ECHAP),
        ("inactive", "{ active = false }, { active = true }"),
    ] {
        for vers in [BOUT, DEHORS] {
            let fin = format!(
                "{{ survol = [{:?}, {:?}] }}, {}",
                vers[0],
                vers[1],
                relache(vers)
            );
            let gestes = [&DEUX[..], &[&tenu, arret, &fin]].concat();
            let (_, journal) = rendu(&essai, nom, &gestes);
            attendre(&journal, &avant);
            rien_d_autre(&journal);
        }
    }
    // Annulé, plus rien n'en reste à l'écran.
    let image = |gestes: &[&str]| rendu(&essai, "echap", &[&DEUX[..], gestes].concat()).0;
    let au_repos = image(&[r#"{ survol = [700.0, 22.0] }"#]);
    let annule = image(&[&tenu, ECHAP, &relache([700.0, 22.0])]);
    assert!(
        annule.pixels == au_repos.pixels,
        "le geste a laissé une trace"
    );
    assert!(
        image(&[&tenu]).pixels != au_repos.pixels,
        "rien ne se montre"
    );
    // Les autres touches attendent le relâché : Ctrl+W ne ferme rien.
    let fin = relache(BOUT);
    let gestes = [&DEUX[..], &[&tenu, CTRL_W, &fin]].concat();
    let (_, journal) = rendu(&essai, "echap", &gestes);
    attendre(&journal, &[("1", ""), ("2 (montré)", "Captures")]);
}

#[test]
fn glisser_valide_d_abord_le_renommage() {
    let essai = Essai::nouveau();
    // Un nom refusé garde son champ : l'onglet reste. Abandonné, l'onglet part.
    let geste = glisse(ONGLET, BOUT);
    let refuse = [
        CTRL_T,
        r#"{ choisir = "notes.txt" }"#,
        r#"{ touche = "F2" }"#,
        r#"{ saisie = "a?b" }"#,
        &geste,
    ];
    let (_, journal) = rendu(&essai, "glisse-refuse", &refuse);
    attendre(&journal, &[("1", ""), ("2 (montré)", "")]);
    let (_, journal) = rendu(
        &essai,
        "glisse-refuse",
        &[&refuse[..], &[ECHAP, &geste]].concat(),
    );
    attendre(&journal, &[("1 (montré)", ""), ("2", "")]);
    // Un nom permis s'écrit au départ du geste.
    let permis = [
        CTRL_T,
        r#"{ choisir = "notes.txt" }"#,
        r#"{ touche = "F2" }"#,
        r#"{ saisie = "carnet" }"#,
        &geste,
    ];
    let (_, journal) = rendu(&essai, "glisse-permis", &permis);
    attendre(&journal, &[("1 (montré)", ""), ("2", "")]);
    assert!(
        journal.contains("Renommer") && journal.contains("carnet.txt"),
        "journal :\n{journal}"
    );
}

#[test]
fn un_autre_bouton_annule_le_glisser() {
    let essai = Essai::nouveau();
    let a_mi_chemin = [700.0, 22.0];
    let tenu = tenu(ONGLET, a_mi_chemin);
    let avant = [("1 (montré)", "Captures"), ("2", "")];
    let image = |gestes: &[&str]| rendu(&essai, "bouton", &[&DEUX[..], gestes].concat());
    let (au_repos, _) = image(&[r#"{ survol = [700.0, 22.0] }"#]);
    for bouton in ["droit", "milieu"] {
        let autre = format!(r#"{{ clic = [700.0, 22.0], bouton = "{bouton}" }}"#);
        // Lâché ensuite, ici ou dehors, l'onglet reste, et ne se ferme pas ; rien ne se voit plus.
        let (annule, journal) = image(&[&tenu, &autre, &relache(a_mi_chemin)]);
        attendre(&journal, &avant);
        assert!(annule.pixels == au_repos.pixels, "{bouton} : une trace");
        let (_, journal) = image(&[&tenu, &autre, &relache(DEHORS)]);
        attendre(&journal, &avant);
        rien_d_autre(&journal);
        // Le clavier répond, et le glisser suivant emmène bien l'onglet qu'il tient.
        let (_, journal) = image(&[&tenu, &autre, &relache(a_mi_chemin), CTRL_W]);
        attendre(&journal, &[("1 (montré)", "")]);
        // Le second passe devant ; `Captures`, l'ancien, se montre toujours.
        let suivant = glisse(DEUXIEME, [230.0, 22.0]);
        let (_, journal) = image(&[&tenu, &autre, &relache(a_mi_chemin), &suivant]);
        attendre(&journal, &[("1", ""), ("2 (montré)", "Captures")]);
    }
}

#[test]
fn un_menu_ou_la_boite_annule_le_glisser() {
    let essai = Essai::nouveau();
    let avant = [("1 (montré)", "Captures"), ("2", "")];
    let appui = format!("{{ appui = [{:?}, {:?}] }}", ONGLET[0], ONGLET[1]);
    let tire = |vers: [f32; 2]| format!("{{ survol = [{:?}, {:?}] }}", vers[0], vers[1]);
    let menu = r#"{ depot_droit = [300.0, 200.0] }"#;
    let touche_menu = r#"{ touche = "Menu" }"#;
    let boite = r#"{ touche = "Suppr", maj = true }"#;
    for (nom, gestes) in [
        // Le menu d'un dépôt s'ouvre pendant que l'onglet glisse.
        ("menu", vec![&appui[..], &tire([700.0, 22.0]), menu]),
        // Au clavier, l'onglet tenu mais pas encore glissé : il ne part pas sous eux.
        ("menu-au-clavier", vec![&appui, touche_menu]),
        (
            "boite",
            vec![r#"{ choisir = "capture.png" }"#, &appui, boite],
        ),
    ] {
        for vers in [BOUT, DEHORS] {
            let fin = [tire(vers), relache(vers)];
            let gestes = [&DEUX[..], &gestes, &[&fin[0], &fin[1]]].concat();
            let (_, journal) = rendu(&essai, nom, &gestes);
            attendre(&journal, &avant);
            rien_d_autre(&journal);
        }
    }
}
