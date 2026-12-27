//! Les lancements (F12, Alt+Entrée, double-clic) et les menus : celui du bouton droit, « Plus
//! d'options » et les verbes de Windows.

use super::*;

#[test]
fn f12_et_alt_entree_lancent_vers_leur_cible_sans_rien_lancer() {
    // F12 sur le dossier choisi : Claude Code dans ce dossier (R176). Alt+Entrée sur le
    // fichier choisi : ses propriétés. L'extérieur du rendu est fictif : il note chaque
    // programme au journal et ne lance rien (R177).
    let essai = Essai::nouveau();
    let scenario = essai.scenario(
        "lanceurs",
        &format!(
            "{PHOTOS_ET_NOTES}gestes = [{}]",
            r#"{ choisir = "Photos" }, { touche = "F12" }, { choisir = "notes.txt" },
               { touche = "Entree", alt = true }"#
        ),
    );
    let rendu = essai.rendre(&scenario, "lanceurs.png", &[]);
    rendu.reussi();
    let lances: Vec<&str> = rendu
        .journal
        .lines()
        .filter(|l| l.contains("Lancement fictif, rien n'est lancé"))
        .collect();
    assert_eq!(lances.len(), 2, "journal :\n{}", rendu.journal);
    assert!(
        lances[0].contains("ClaudeCode(") && lances[0].contains(r#"lanceurs\\Photos")"#),
        "{}",
        lances[0]
    );
    assert!(
        lances[1].contains("Proprietes([") && lances[1].contains(r#"lanceurs\\notes.txt"])"#),
        "{}",
        lances[1]
    );
}

#[test]
fn un_double_clic_sur_un_fichier_le_lance_par_l_exterieur() {
    // Deux clics au même point sur notes.txt : Slint y voit un double-clic. Puis Entrée sur la
    // même ligne, puis Entrée sur Photos. Le fichier part deux fois par l'extérieur fictif, qui
    // le note au journal sans rien ouvrir (R177, R181) ; le dossier s'ouvre dans l'onglet, sans
    // rien lancer.
    let essai = Essai::nouveau();
    let scenario = essai.scenario(
        "double-clic",
        &format!(
            "{PHOTOS_ET_NOTES}gestes = [{}]",
            r#"{ clic = [300.0, 167.0] }, { clic = [300.0, 167.0] }, { touche = "Entree" },
               { choisir = "Photos" }, { touche = "Entree" }"#
        ),
    );
    let rendu = essai.rendre(&scenario, "double-clic.png", &[]);
    rendu.reussi();
    let lances: Vec<&str> = rendu
        .journal
        .lines()
        .filter(|l| l.contains("Lancement fictif, rien n'est lancé"))
        .collect();
    assert_eq!(lances.len(), 2, "journal :\n{}", rendu.journal);
    for lance in lances {
        assert!(
            lance.contains(r#"Ouvrir("#) && lance.contains(r#"double-clic\\notes.txt")"#),
            "{lance}"
        );
    }
}

#[test]
fn un_lancement_rate_se_dit_dans_la_barre_d_etat() {
    // F12 sur Photos, les lancements du fictif en panne : l'avis de l'échec revient par la
    // boucle jusqu'à la barre d'état de la fenêtre qui a agi (R169, R172). C'est celui que le
    // geste `avis` y met mot pour mot ; sans panne, la barre n'en dit rien.
    let essai = Essai::nouveau();
    const AVIS: &str = "Claude Code ne s'est pas ouvert (panne simulée).";
    let rate = essai.apres(
        "lancement-rate",
        r#"{ choisir = "Photos" }, { lancements_en_panne = true }, { touche = "F12" }"#,
    );
    let dit = essai.apres(
        "lancement-dit",
        &format!(r#"{{ choisir = "Photos" }}, {{ avis = "{AVIS}" }}"#),
    );
    let sans = essai.apres(
        "lancement-sans",
        r#"{ choisir = "Photos" }, { touche = "F12" }"#,
    );
    assert!(
        rate.barre_d_etat() == dit.barre_d_etat(),
        "la barre d'état ne dit pas « {AVIS} »"
    );
    assert!(
        rate.barre_d_etat() != sans.barre_d_etat(),
        "la barre d'état ne dit rien"
    );
    // Un fichier ouvert par Entrée (comme un double-clic) dit son échec par le même rappel.
    const AVIS_FICHIER: &str = "Le fichier ne s'est pas ouvert (panne simulée).";
    let rate = essai.apres(
        "ouverture-ratee",
        r#"{ choisir = "notes.txt" }, { lancements_en_panne = true }, { touche = "Entree" }"#,
    );
    let dit = essai.apres(
        "ouverture-dite",
        &format!(r#"{{ choisir = "notes.txt" }}, {{ avis = "{AVIS_FICHIER}" }}"#),
    );
    assert!(
        rate.barre_d_etat() == dit.barre_d_etat(),
        "la barre d'état ne dit pas « {AVIS_FICHIER} »"
    );
}

#[test]
fn le_clic_droit_choisit_la_ligne_visee_et_ouvre_son_menu() {
    // Photos choisi, clic droit sur notes.txt : notes.txt est choisi seul, puis son menu
    // s'ouvre ; comme si notes.txt était déjà choisi (une ligne choisie garde la sélection).
    // L'attente laisse finir l'animation du fond des lignes.
    let essai = Essai::nouveau();
    const CLIC_DROIT: &str = r#"{ clic = [300.0, 167.0], bouton = "droit" }, { attendre = 500 }"#;
    let ailleurs = essai.apres(
        "clic-droit-ailleurs",
        &format!(r#"{{ choisir = "Photos" }}, {CLIC_DROIT}"#),
    );
    let dessus = essai.apres(
        "clic-droit-dessus",
        &format!(r#"{{ choisir = "notes.txt" }}, {CLIC_DROIT}"#),
    );
    let sans_menu = essai.apres(
        "clic-droit-sans",
        r#"{ choisir = "notes.txt" }, { attendre = 500 }"#,
    );
    // Sous l'adresse : l'onglet porte le nom du dossier d'essai, propre à chaque rendu.
    assert!(
        ailleurs.sous_l_adresse() == dessus.sous_l_adresse(),
        "le clic droit n'a pas choisi la ligne visée"
    );
    assert!(
        dessus.sous_l_adresse() != sans_menu.sous_l_adresse(),
        "le clic droit n'a pas ouvert de menu"
    );
}

#[test]
fn le_clic_droit_sur_le_fond_vide_la_selection() {
    // Le fond de la liste, sous les lignes : la sélection se vide et la barre d'état le dit,
    // comme sans rien de choisi.
    let essai = Essai::nouveau();
    const CLIC_DROIT: &str = r#"{ clic = [300.0, 300.0], bouton = "droit" }"#;
    let choisi = essai.apres(
        "fond-choisi",
        &format!(r#"{{ choisir = "notes.txt" }}, {CLIC_DROIT}"#),
    );
    let rien = essai.apres("fond-rien", CLIC_DROIT);
    let avant = essai.apres("fond-avant", r#"{ choisir = "notes.txt" }"#);
    assert!(
        choisi.barre_d_etat() == rien.barre_d_etat(),
        "la sélection ne s'est pas vidée"
    );
    assert!(
        choisi.barre_d_etat() != avant.barre_d_etat(),
        "la barre d'état ne change pas avec la sélection"
    );
}

#[test]
fn plus_d_options_montre_le_menu_de_windows_de_la_cible() {
    // Maj+clic droit sur notes.txt, puis sur le fond : le menu de Windows de notes.txt, puis
    // celui du dossier. Puis « Plus d'options », choisie au clavier dans le menu maison (Fin
    // amène Propriétés, ↑ Plus d'options). L'extérieur du rendu est fictif : il note le menu
    // au journal et ne montre rien (R177, R183).
    let essai = Essai::nouveau();
    let scenario = essai.scenario(
        "plus-d-options",
        &format!(
            "{PHOTOS_ET_NOTES}gestes = [{}]",
            r#"{ clic = [300.0, 167.0], bouton = "droit", maj = true },
               { clic = [300.0, 300.0], bouton = "droit", maj = true },
               { clic = [300.0, 137.0], bouton = "droit" },
               { touche = "Fin" }, { touche = "Haut" }, { touche = "Entree" }"#
        ),
    );
    let rendu = essai.rendre(&scenario, "plus-d-options.png", &[]);
    rendu.reussi();
    let menus = menus_de_windows(&rendu.journal);
    assert_eq!(menus.len(), 3, "journal :\n{}", rendu.journal);
    assert!(
        menus[0].contains(r#"MenuWindows([""#)
            && menus[0].contains(r#"plus-d-options\\notes.txt"])"#),
        "{}",
        menus[0]
    );
    assert!(
        menus[1].contains(r#"plus-d-options"])"#),
        "le fond vise le dossier : {}",
        menus[1]
    );
    assert!(
        menus[2].contains(r#"plus-d-options\\Photos"])"#),
        "{}",
        menus[2]
    );
}

#[test]
fn la_touche_menu_ouvre_le_menu_de_la_selection_ou_du_fond() {
    // Maj+F10 sans rien de choisi, puis Menu sur notes.txt choisi : Fin et Entrée y choisissent
    // Propriétés, du dossier puis de notes.txt. Rien n'est lancé (extérieur fictif).
    let essai = Essai::nouveau();
    let scenario = essai.scenario(
        "touche-menu",
        &format!(
            "{PHOTOS_ET_NOTES}gestes = [{}]",
            r#"{ touche = "F10", maj = true }, { touche = "Fin" }, { touche = "Entree" },
               { choisir = "notes.txt" }, { touche = "Menu" }, { touche = "Fin" },
               { touche = "Entree" }"#
        ),
    );
    let rendu = essai.rendre(&scenario, "touche-menu.png", &[]);
    rendu.reussi();
    let lances: Vec<&str> = rendu
        .journal
        .lines()
        .filter(|l| l.contains("Lancement fictif, rien n'est lancé"))
        .collect();
    assert_eq!(lances.len(), 2, "journal :\n{}", rendu.journal);
    assert!(
        lances[0].contains(r#"Proprietes(["#) && lances[0].contains(r#"touche-menu"])"#),
        "{}",
        lances[0]
    );
    assert!(
        lances[1].contains(r#"Proprietes(["#) && lances[1].contains(r#"touche-menu\\notes.txt"])"#),
        "{}",
        lances[1]
    );
}

#[test]
fn un_menu_de_windows_rate_se_dit_dans_la_barre_d_etat() {
    // Les lancements du fictif en panne : le menu de Windows ne s'ouvre pas, et l'avis le dit
    // mot pour mot, comme le geste `avis`.
    let essai = Essai::nouveau();
    const AVIS: &str = "Le menu de Windows ne s'est pas ouvert (panne simulée).";
    let rate = essai.apres(
        "menu-windows-rate",
        r#"{ lancements_en_panne = true }, { clic = [300.0, 167.0], bouton = "droit", maj = true }"#,
    );
    let dit = essai.apres(
        "menu-windows-dit",
        &format!(r#"{{ choisir = "notes.txt" }}, {{ avis = "{AVIS}" }}"#),
    );
    assert!(
        rate.barre_d_etat() == dit.barre_d_etat(),
        "la barre d'état ne dit pas « {AVIS} »"
    );
}

#[test]
fn pres_du_bord_droit_le_menu_se_retourne_selon_sa_vraie_largeur() {
    // À 388 px dans une fenêtre de 640, un menu de 240 px tiendrait à droite du pointeur (avec
    // la marge de 8 px), mais celui d'un fichier est plus large : il se retourne vers la
    // gauche, son bord droit au pointeur, au lieu de passer sous lui (R194). À droite du
    // pointeur, au-delà de son ombre, la fenêtre est celle sans menu.
    let essai = Essai::nouveau();
    let menu = essai.apres(
        "bande-menu",
        r#"{ clic = [388.0, 167.0], bouton = "droit" }, { attendre = 500 }"#,
    );
    let sans = essai.apres(
        "bande-sans",
        r#"{ choisir = "notes.txt" }, { survol = [388.0, 167.0] }, { attendre = 500 }"#,
    );
    assert!(
        menu.zone(90, 400, 440, 640) == sans.zone(90, 400, 440, 640),
        "le menu passe à droite du pointeur"
    );
    assert!(
        menu.zone(90, 400, 140, 380) != sans.zone(90, 400, 140, 380),
        "le menu n'est pas à gauche du pointeur"
    );
}

#[test]
fn pres_du_bas_le_menu_ouvert_au_clavier_s_ouvre_au_dessus_de_la_ligne() {
    // Le menu d'un fichier ouvert au clavier sur f19.txt (ligne 18 : de 662 à 692 px) ne tient pas
    // dessous dans 900 px : comme dans l'Explorateur, il s'ouvre au-dessus de la ligne, son bord
    // bas sur le haut de la ligne, sans la couvrir. Sur f01.txt (ligne 0, bas à 152 px), il
    // s'ouvre dessous : le dedans des deux menus est le même, décalé.
    // 14 lignes, 3 séparateurs et 14 px de marges ; un outil prêt y ajoute la sienne : 30 px pour
    // l'étiquette, 41 pour l'archive et son séparateur.
    const HAUTEURS: [u32; 4] = [467, 467 + 30, 467 + 41, 467 + 71];
    let essai = Essai::nouveau();
    let fichiers: Vec<String> = (1..=20).map(|i| format!("\"f{i:02}.txt:2048\"")).collect();
    let au_clavier = |nom: &str, fichier: &str| {
        let scenario = essai.scenario(
            nom,
            &format!(
                "fichiers = [{}]\ngestes = [{{ taille = [640.0, 900.0] }}, {{ choisir = \"{fichier}\" }}, {{ touche = \"Menu\" }}, {{ attendre = 500 }}]\n",
                fichiers.join(", ")
            ),
        );
        essai.image(&scenario, &format!("{nom}.png"))
    };
    let bas = au_clavier("clavier-bas", "f19.txt");
    let haut = au_clavier("clavier-haut", "f01.txt");
    assert!(
        HAUTEURS.iter().any(|hauteur| {
            bas.zone(662 - hauteur + 8, 662 - 8, 119, 349)
                == haut.zone(152 + 8, 152 + hauteur - 8, 119, 349)
        }),
        "le menu ne finit pas sur le haut de la ligne choisie"
    );
}

#[test]
fn le_menu_du_clavier_passe_par_dessus_l_apercu_en_bas() {
    // 650 × 820, l'aperçu ouvert en bas (312 px, R263) : la carte de la liste finit à 492 px. Le
    // menu de f01.txt, ouvert au clavier sous sa ligne (de 152 à 619 px), passe par-dessus l'aperçu
    // : son dedans est celui du même menu aperçu fermé.
    const HAUTEUR: u32 = 467;
    let fichiers: Vec<String> = (1..=14).map(|i| format!("\"f{i:02}.txt:2048\"")).collect();
    let au_clavier = |essai: Essai, nom: &str| {
        let scenario = essai.scenario_de(
            nom,
            (650, 820),
            &format!(
                "fichiers = [{}]\ngestes = [{{ choisir = \"f01.txt\" }}, {{ touche = \"Menu\" }}, {{ attendre = 500 }}]\n",
                fichiers.join(", ")
            ),
        );
        essai.image(&scenario, &format!("{nom}.png"))
    };
    let ouvert = au_clavier(Essai::avec_apercu(), "menu-apercu-bas");
    let ferme = au_clavier(Essai::nouveau(), "menu-sans-apercu");
    assert!(
        ouvert.zone(152 + 8, 152 + HAUTEUR - 8, 119, 349)
            == ferme.zone(152 + 8, 152 + HAUTEUR - 8, 119, 349),
        "le menu ne passe pas par-dessus l'aperçu"
    );
    assert!(
        ouvert.bande(600, 800) != ferme.bande(600, 800),
        "l'aperçu n'est pas en bas"
    );
}

#[test]
fn un_long_nom_cite_dans_un_menu_s_abrege_et_le_menu_tient_dans_la_fenetre() {
    // « Annuler le renommage de « nom très long » » dans le menu « Plus » : le menu ne dépasse
    // pas la fenêtre (640 px), le nom s'abrège au milieu (R167) et le raccourci reste au bord
    // droit du menu, à la même place que pour un nom court (R194). La barre latérale est dépliée :
    // le bouton « Plus » en est plus près du bord droit.
    let essai = Essai::nouveau();
    let renommer_puis_plus = |nom: &str| {
        format!(
            r#"{DEPLIER}, {{ choisir = "{nom}" }}, {{ touche = "F2" }}, {{ saisie = "a" }},
               {{ touche = "Entree" }}, {{ clic = [432.0, 335.0] }}, {{ attendre = 500 }}"#
        )
    };
    let scenario = essai.scenario(
        "annuler-long",
        &format!(
            "fichiers = [\"Photos/\", \"{NOM_LONG}:2048\"]\ngestes = [{}]",
            renommer_puis_plus(NOM_LONG)
        ),
    );
    let long = essai.image(&scenario, "annuler-long.png");
    let court = essai.apres("annuler-court", &renommer_puis_plus("notes.txt"));
    let sans = essai.apres(
        "annuler-sans",
        &format!(r#"{DEPLIER}, {{ choisir = "notes.txt" }}"#),
    );
    assert!(
        court.zone(90, 330, 600, 640) != sans.zone(90, 330, 600, 640),
        "le menu ne s'est pas ouvert"
    );
    assert!(
        long.zone(90, 330, 600, 640) == court.zone(90, 330, 600, 640),
        "le bord droit du menu n'est pas celui d'un nom court"
    );
}

#[test]
fn coller_dans_plus_d_options_d_un_dossier_colle_dans_ce_dossier() {
    // notes.txt copié, puis « Coller » choisi dans le menu de Windows de Photos (Maj+clic
    // droit) : la copie va dans Photos, comme dans l'Explorateur, et non dans le dossier montré
    // (R184). Sur le fond, elle va dans le dossier montré.
    let journal = journal_apres(
        "coller-dans-photos",
        r#"{ presse_papiers = ["notes.txt"] }, { menu_de_windows = "paste" },
           { clic = [300.0, 137.0], bouton = "droit", maj = true },
           { menu_de_windows = "paste" },
           { clic = [300.0, 300.0], bouton = "droit", maj = true }"#,
    );
    let operations = operations(&journal);
    assert_eq!(operations.len(), 2, "journal :\n{journal}");
    assert!(
        operations[0].contains("Copier {")
            && operations[0].contains(r#"coller-dans-photos\\notes.txt"]"#)
            && operations[0].contains(r#"dossier: ""#)
            && operations[0].contains(r#"coller-dans-photos\\Photos" }"#),
        "{}",
        operations[0]
    );
    assert!(
        operations[1].contains(r#"coller-dans-photos" }"#),
        "le fond colle dans le dossier montré : {}",
        operations[1]
    );
}

#[test]
fn supprimer_avec_maj_dans_plus_d_options_passe_par_la_boite_c() {
    // « Supprimer » choisi Maj tenue dans le menu de Windows : la boîte C s'ouvre, comme pour
    // Maj+Suppr, et rien n'est supprimé avant la réponse (R184). Sans Maj, l'élément va à la
    // corbeille.
    let (menu, journal) = rendu_seul(
        "menu-windows-maj-suppr",
        r#"{ choisir = "notes.txt" }, { menu_de_windows = "delete", maj = true },
           { clic = [300.0, 167.0], bouton = "droit", maj = true }, { attendre = 500 }"#,
    );
    assert!(operations(&journal).is_empty(), "journal :\n{journal}");
    let essai = Essai::nouveau();
    let touche = essai.apres(
        "touche-maj-suppr",
        r#"{ choisir = "notes.txt" }, { survol = [300.0, 167.0] },
           { touche = "Suppr", maj = true }, { attendre = 500 }"#,
    );
    let sans = essai.apres(
        "menu-windows-sans-choix",
        r#"{ choisir = "notes.txt" }, { clic = [300.0, 167.0], bouton = "droit", maj = true },
           { attendre = 500 }"#,
    );
    assert!(
        menu.sous_l_adresse() == touche.sous_l_adresse(),
        "la boîte C de Maj+Suppr ne s'est pas ouverte"
    );
    assert!(
        menu.sous_l_adresse() != sans.sous_l_adresse(),
        "la boîte C ne se voit pas"
    );
    let journal = journal_apres(
        "menu-windows-suppr",
        r#"{ choisir = "notes.txt" }, { menu_de_windows = "delete" },
           { clic = [300.0, 167.0], bouton = "droit", maj = true }"#,
    );
    let operations = operations(&journal);
    assert_eq!(operations.len(), 1, "journal :\n{journal}");
    assert!(
        operations[0].contains("Corbeille {")
            && operations[0].contains(r#"menu-windows-suppr\\notes.txt"]"#),
        "{}",
        operations[0]
    );
}

#[test]
fn un_verbe_de_windows_est_ecarte_si_le_choix_a_change_depuis_le_clic() {
    // Le choix change entre le Maj+clic droit et l'ouverture du menu (Ctrl+clic sur Photos dans
    // le même tour de boucle) : « Supprimer », choisi dans le menu, est écarté ; rien ne va à la
    // corbeille (R183). Sans ce changement, il y va (voir l'essai précédent).
    let journal = journal_apres(
        "verbe-ecarte",
        r#"{ choisir = "notes.txt" }, { menu_de_windows = "delete" },
           { clic = [300.0, 167.0], bouton = "droit", maj = true },
           { ajouter = "Photos", aussitot = true }"#,
    );
    assert!(operations(&journal).is_empty(), "journal :\n{journal}");
    assert!(
        journal.contains("« delete » du menu de Windows écarté"),
        "journal :\n{journal}"
    );
}

#[test]
fn un_verbe_de_windows_que_recif_ne_peut_pas_faire_se_dit() {
    // « Coller » choisi dans le menu de Windows du fond, sans fichiers au presse-papiers : Récif
    // dit pourquoi, mot pour mot comme le geste `avis` (R192).
    let essai = Essai::nouveau();
    const AVIS: &str = "Rien à coller : le presse-papiers ne porte pas de fichiers.";
    let impossible = essai.apres(
        "coller-impossible",
        r#"{ menu_de_windows = "paste" }, { clic = [300.0, 300.0], bouton = "droit", maj = true }"#,
    );
    let dit = essai.apres(
        "coller-impossible-dit",
        &format!(r#"{{ avis = "{AVIS}" }}"#),
    );
    assert!(
        impossible.barre_d_etat() == dit.barre_d_etat(),
        "la barre d'état ne dit pas « {AVIS} »"
    );
}

#[test]
fn une_entree_de_windows_ratee_se_dit_avec_son_libelle() {
    // Le menu de Windows s'est ouvert, l'entrée choisie a échoué : l'avis la nomme (R193), et
    // ne dit pas que le menu ne s'est pas ouvert.
    let essai = Essai::nouveau();
    let avis = format!("{} n'a pas abouti (panne simulée).", cite("Entrée d'essai"));
    let rate = essai.apres(
        "entree-ratee",
        r#"{ choisir = "notes.txt" }, { menu_de_windows = "rate" },
           { clic = [300.0, 167.0], bouton = "droit", maj = true }"#,
    );
    let dit = essai.apres(
        "entree-ratee-dite",
        &format!(r#"{{ choisir = "notes.txt" }}, {{ avis = "{avis}" }}"#),
    );
    assert!(
        rate.barre_d_etat() == dit.barre_d_etat(),
        "la barre d'état ne dit pas « {avis} »"
    );
}

/// Dans une fenêtre plus basse que lui, le menu défile, à la molette comme au clavier, jusqu'à « Propriétés ».
#[test]
fn un_menu_plus_haut_que_la_fenetre_defile() {
    let essai = Essai::nouveau();
    let apres = |nom: &str, gestes: &str| {
        let contenu = format!(
            "fichiers = [\"un/\"]\ngestes = [{}, {gestes}, {}]",
            r#"{ clic = [300.0, 137.0], bouton = "droit" }"#, "{ attendre = 300 }"
        );
        let scenario = essai.scenario(nom, &contenu);
        essai.image(&scenario, &format!("{nom}.png"))
    };
    let clavier = apres("menu-fin", r#"{ touche = "Fin" }"#);
    let propriete = "{ survol = [400.0, 370.0] }";
    let molette = apres(
        "menu-molette",
        &format!("{{ molette = [400.0, 200.0, -600.0] }}, {propriete}"),
    );
    // La molette tourne sur le bord du menu, où aucune ligne ne prend le curseur : la touche ramène en vue la sienne.
    let revenu = apres(
        "menu-fin-revenu",
        r#"{ touche = "Fin" }, { molette = [302.0, 200.0, 600.0] }, { touche = "Fin" }"#,
    );
    let sans = apres("menu-haut", propriete);
    let menu = |image: &Image| image.zone(8, 392, 305, 540);
    assert!(menu(&clavier) == menu(&molette), "la même dernière ligne");
    assert!(menu(&clavier) != menu(&sans), "le menu a défilé");
    assert!(
        menu(&clavier) == menu(&revenu),
        "la ligne du clavier se voit"
    );
}
