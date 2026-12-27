//! La liste : la ligne que l'appli choisit se fait voir.

use super::*;

/// 30 dossiers, puis « zz » : à 640 × 400, sa ligne est loin sous le bas de la vue.
fn trente_dossiers_puis_zz() -> String {
    let noms: Vec<String> = (1..=30)
        .map(|n| format!("\"d{n:02}/\""))
        .chain(["\"zz/\"".to_owned()])
        .collect();
    format!("fichiers = [{}]\n", noms.join(", "))
}

#[test]
fn le_dossier_quitte_en_remontant_se_fait_voir() {
    // Remonter (Alt+Haut) choisit le dossier quitté dès que la liste neuve le montre, et la
    // fait défiler jusqu'à lui : la vue est celle de Fin, le dernier élément en bas de la vue.
    // La ligne n'est pas encore posée quand elle arrive : un défilement calculé alors était
    // ramené au haut de la liste à sa mise en page, et la ligne restait cachée.
    let essai = Essai::nouveau();
    let dossiers = trente_dossiers_puis_zz();
    let remonte = essai.image(
        &essai.scenario(
            "liste-remonter",
            &format!(
                r#"{dossiers}gestes = [{{ choisir = "zz" }}, {{ touche = "Entree" }},
                   {{ montre = "zz" }}, {{ touche = "Haut", alt = true }}]"#
            ),
        ),
        "liste-remonter.png",
    );
    let fin = essai.image(
        &essai.scenario(
            "liste-fin",
            &format!(r#"{dossiers}gestes = [{{ touche = "Fin" }}]"#),
        ),
        "liste-fin.png",
    );
    assert!(
        remonte.sous_l_adresse() == fin.sous_l_adresse(),
        "la liste après la remontée n'est pas celle de Fin : « zz » ne se voit pas"
    );
}

#[test]
fn un_onglet_qui_revient_apres_un_dossier_vide_garde_son_defilement() {
    // La liste vide n'a aucune hauteur : le défilement rendu à l'onglet qui revient ne doit pas
    // être ramené en haut avant que ses lignes soient posées.
    let essai = Essai::nouveau();
    let dossiers = trente_dossiers_puis_zz();
    let rendre = |nom: &str, dans_l_autre: &str| {
        let gestes = format!(
            r#"{dossiers}gestes = [{{ molette = [400.0, 250.0, -300.0] }},
               {{ touche = "T", ctrl = true }}, {dans_l_autre}
               {{ touche = "Tab", ctrl = true, maj = true }}]"#
        );
        essai.image(&essai.scenario(nom, &gestes), &format!("{nom}.png"))
    };
    let attendue = rendre("onglet-revenu", "");
    let entrer = r#"{ choisir = "d01" }, { touche = "Entree" }, { montre = "d01" },"#;
    let revenue = rendre("onglet-revenu-du-vide", entrer);
    assert!(
        revenue.sous_l_adresse() == attendue.sous_l_adresse(),
        "le défilement de l'onglet s'est perdu"
    );
}

#[test]
fn le_survol_est_sous_le_pointeur_apres_un_defilement() {
    // La liste défile sous un pointeur immobile : le voile est sur la ligne qui arrive sous lui,
    // comme si le pointeur venait de bouger, et sur elle seule.
    let essai = Essai::nouveau();
    let dossiers = trente_dossiers_puis_zz();
    let rendre = |nom: &str, gestes: &str| {
        let scenario = essai.scenario(nom, &format!("{dossiers}gestes = [{gestes}]"));
        essai.image(&scenario, &format!("{nom}.png"))
    };
    let defiler = r#"{ survol = [400.0, 200.0] }, { touche = "Fin" }"#;
    let immobile = rendre("survol-immobile", defiler);
    let bouge = format!("{defiler}, {{ survol = [401.0, 200.0] }}");
    let bouge = rendre("survol-bouge", &bouge);
    assert!(
        immobile.sous_l_adresse() == bouge.sous_l_adresse(),
        "le voile n'est pas sous le pointeur"
    );
    let ailleurs = rendre("survol-ailleurs", r#"{ touche = "Fin" }"#);
    assert!(
        immobile.sous_l_adresse() != ailleurs.sous_l_adresse(),
        "aucun voile"
    );
    // Le pointeur sur l'en-tête, hors de la vue : aucune ligne n'est survolée.
    let entete = r#"{ survol = [400.0, 102.0] }, { touche = "Fin" }"#;
    let entete = rendre("survol-entete", entete);
    let lignes = |image: &Image| image.zone(122, 310, 230, 610);
    assert!(lignes(&entete) == lignes(&ailleurs), "un voile de trop");
}

#[test]
fn le_survol_attend_le_relache_du_bouton() {
    // Une ligne tenue pendant que la liste défile : aucune autre ne prend le voile, et au relâché il
    // passe à celle qui est sous le pointeur.
    let essai = Essai::nouveau();
    let dossiers = trente_dossiers_puis_zz();
    let rendre = |nom: &str, suite: &str| {
        let gestes = format!(
            r#"{dossiers}gestes = [{{ appui = [400.0, 200.0] }}, {{ touche = "Fin" }}{suite}]"#
        );
        essai.image(&essai.scenario(nom, &gestes), &format!("{nom}.png"))
    };
    // La ligne sous le pointeur, sans la sélection, qui est ailleurs (Fin a choisi la dernière).
    let sous_le_pointeur = |image: &Image| image.zone(180, 220, 230, 610);
    let tenu = rendre("survol-tenu", "");
    let sorti = rendre(
        "survol-tenu-sorti",
        ", { relache = [400.0, 200.0] }, { survol = [400.0, 102.0] }, { attendre = 1000 }",
    );
    assert!(
        sous_le_pointeur(&tenu) == sous_le_pointeur(&sorti),
        "un voile pendant l'appui"
    );
    let relache = rendre("survol-relache", ", { relache = [400.0, 200.0] }");
    assert!(
        sous_le_pointeur(&relache) != sous_le_pointeur(&tenu),
        "aucun voile après le relâché"
    );
}

#[test]
fn un_element_arrive_au_dessus_de_la_vue_ne_la_bouge_pas() {
    // Un dossier créé avant le premier visible d'une liste défilée : les mêmes lignes restent au
    // même endroit, au pixel près, première ligne coupée comprise.
    let essai = Essai::nouveau();
    let dossiers = trente_dossiers_puis_zz();
    let rendre = |nom: &str, suite: &str| {
        let gestes = format!("{dossiers}gestes = [{{ molette = [400.0, 250.0, -310.0] }}{suite}]");
        essai.image(&essai.scenario(nom, &gestes), &format!("{nom}.png"))
    };
    // Les lignes seules : ni la barre de défilement, ni la barre d'état, qui comptent un de plus.
    let lignes = |image: &Image| image.zone(122, 350, 230, 610);
    let avant = rendre("avant-l-arrivee", "");
    let apres = rendre("apres-l-arrivee", r#", { apparait = "a-nouveau/" }"#);
    assert!(lignes(&avant) == lignes(&apres), "les lignes ont bougé");
    let parti = rendre("apres-le-depart", r#", { disparait = "d02" }"#);
    assert!(lignes(&avant) == lignes(&parti), "les lignes ont bougé");
    // Ce que l'essai regarde change bien avec le défilement.
    let haut = essai.image(&essai.scenario("en-haut", &dossiers), "en-haut.png");
    assert!(lignes(&avant) != lignes(&haut), "la liste n'a pas défilé");
}

#[test]
fn le_menu_s_ouvre_au_point_de_l_appui_meme_si_la_liste_defile() {
    // Bouton droit tenu, la liste défile (Fin), relâché sans bouger : la ligne est partie, le menu
    // s'ouvre là où l'appui a eu lieu. La fenêtre a la place du menu entier, sous ce point.
    let essai = Essai::nouveau();
    let dossiers = trente_dossiers_puis_zz();
    let rendre = |nom: &str, defiler: &str| {
        let gestes = format!(
            r#"{dossiers}gestes = [{{ appui = [700.0, 260.0], bouton = "droit" }}, {defiler}
               {{ relache = [700.0, 260.0], bouton = "droit" }}]"#
        );
        let scenario = essai.scenario_de(nom, (1200, 920), &gestes);
        essai.image(&scenario, &format!("{nom}.png"))
    };
    let sans = rendre("menu-sans-defiler", "");
    let avec = rendre("menu-apres-fin", r#"{ touche = "Fin" },"#);
    let menu = |image: &Image| image.zone(264, 700, 704, 944);
    assert!(menu(&sans) == menu(&avec), "le menu a suivi la ligne");
    assert!(
        sans.sous_l_adresse() != avec.sous_l_adresse(),
        "la liste n'a pas défilé"
    );
}
