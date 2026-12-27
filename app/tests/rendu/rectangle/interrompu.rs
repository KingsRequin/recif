//! Ce qui interrompt un rectangle ou un appui, et ce qu'il en reste.

use super::*;

/// Un dossier « D » de six fichiers, ouvert.
fn dans_d() -> (String, &'static str) {
    let fichiers: Vec<String> = (0..6).map(|i| format!("\"D/f{i}.txt:2048\"")).collect();
    (
        format!("fichiers = [\"D/\", {}]\n", fichiers.join(", ")),
        r#"{ choisir = "D" }, { touche = "Entree" }, { montre = "D" }"#,
    )
}

/// Le bord gauche du rectangle tiré de (300, 137) à (320, 200).
fn trace(image: &Image) -> bool {
    image.pixel(300, 180) == TRAIT
}

#[test]
fn changer_de_dossier_annule_le_rectangle() {
    let (contenu, ouvrir) = dans_d();
    let (depart, bout) = (a("appui", 300, 137), a("survol", 320, 200));
    let gestes = [ouvrir, &depart, &bout];
    let (image, _) = rendre("dossier-tire", &contenu, &gestes);
    assert!(trace(&image));
    // Le bouton Précédent de la souris ; le pointeur bouge encore, et rien n'est choisi de plus.
    let retour = [&gestes[..], &[r#"{ souris = "precedent" }"#]].concat();
    let (image, _) = rendre("dossier-quitte", &contenu, &retour);
    assert!(!trace(&image));
    let bouge = a("survol", 320, 137);
    let suite = [&retour[..], &[&bouge]].concat();
    let (bouge, _) = rendre("dossier-quitte-puis-bouge", &contenu, &suite);
    assert!(!trace(&bouge));
    assert_eq!(lignes(&bouge), lignes(&image));
}

#[test]
fn une_relecture_en_erreur_annule_le_rectangle() {
    let (contenu, ouvrir) = dans_d();
    let (depart, bout) = (a("appui", 300, 137), a("survol", 320, 200));
    let gestes = [ouvrir, &depart, &bout, r#"{ disparait = "D" }"#];
    let (image, _) = rendre("dossier-parti", &contenu, &gestes);
    assert!(!trace(&image));
    assert!(lignes(&image).is_empty());
}

#[test]
fn un_menu_qui_s_ouvre_annule_le_rectangle() {
    // Celui d'un dépôt au bouton droit, le seul qui s'ouvre pendant que la souris est prise.
    let depot = "{ depot_droit = [200.0, 330.0] }, { attendre = 300 }";
    let (f5, depart) = (choisir(&["f5.txt"]), a("appui", 400, 330));
    let gestes = [&*f5, &depart, &a("survol", 300, 200)];
    assert_eq!(choix("menu-avant", &gestes), [2, 3, 4, 5]);
    let ouvert = [&gestes[..], &[depot]].concat();
    let (image, _) = rendre("menu-ouvert", &fichiers(6), &ouvert);
    assert_eq!(lignes(&image), [5]);
    assert_ne!(image.pixel(399, 215), TRAIT);
}

#[test]
fn un_rectangle_part_d_un_en_tete_de_groupe() {
    // Groupés par type : l'en-tête va de 123 à 155 px, et les lignes le suivent.
    const PAR_TYPE: &str = r#"{ clic = [609.0, 371.0] }, { touche = "Bas" }, { touche = "Bas" }, { touche = "Espace" }, { touche = "Echap" }"#;
    let (depart, bout) = (a("appui", 300, 139), a("survol", 320, 200));
    let (image, _) = rendre("en-tete", &fichiers(5), &[PAR_TYPE, &depart, &bout]);
    let choisies = (0..5).filter(|i| image.pixel(619, 160 + 30 * i) == SELECTION);
    assert_eq!(choisies.collect::<Vec<u32>>(), [0, 1]);
    assert!(trace(&image));
}

#[test]
fn un_autre_bouton_ne_fait_que_finir_le_rectangle() {
    let droit = r#"{ appui = [320.0, 200.0], bouton = "droit" }"#;
    let lache = r#"{ relache = [320.0, 260.0], bouton = "droit" }"#;
    let loin = a("survol", 320, 260);
    // Parti d'une ligne : rien ne glisse. Parti du fond : son menu, qui viderait le choix, ne s'ouvre pas.
    for (nom, depart, attendu) in [
        ("ligne", a("appui", 300, 137), &[0, 1, 2][..]),
        ("fond", a("appui", 400, 330), &[2, 3, 4, 5]),
    ] {
        let gestes = [&*depart, &a("survol", 320, 200), droit, &loin, lache];
        let (image, journal) = rendre(&format!("autre-bouton-{nom}"), &fichiers(6), &gestes);
        assert!(!glisse(&journal), "journal :\n{journal}");
        assert_eq!(lignes(&image), attendu, "{nom}");
    }
}

#[test]
fn un_appui_dont_la_ligne_s_est_refaite_ne_tire_rien() {
    // Le dossier montré change de nom entre l'appui et le premier mouvement : la cellule tenue ne montre
    // plus rien.
    let (contenu, ouvrir) = dans_d();
    let renomme = r#"{ renomme = ["D", "E"] }, { montre = "E" }"#;
    let gestes = [
        ouvrir,
        &a("appui", 300, 198),
        renomme,
        &a("survol", 301, 198),
    ];
    let (image, _) = rendre("appui-refait", &contenu, &gestes);
    assert_eq!(lignes(&image), [2]);
    let loin = a("survol", 320, 260);
    let loin = [&gestes[..], &[&*loin]].concat();
    let (image, _) = rendre("appui-refait-loin", &contenu, &loin);
    assert_eq!(lignes(&image), [2]);
}

#[test]
fn perdre_le_clavier_lache_aussi_une_ligne() {
    const INACTIVE: &str = "{ active = false }";
    let nue = |image: &Image| image.zone(245, 270, 73, 623);
    let (depart, loin) = (a("appui", 300, 137), a("survol", 320, 260));
    let ailleurs = a("survol", 320, 330);
    for (nom, bout, attendu) in [
        ("tiree", a("survol", 320, 170), &[0, 1][..]),
        // Sous le seuil : rien n'est encore parti, et rien ne part ensuite.
        ("pressee", a("survol", 301, 138), &[0]),
    ] {
        let gestes = [&*depart, &bout, INACTIVE, &loin];
        let (image, journal) = rendre(&format!("lachee-{nom}"), &fichiers(6), &gestes);
        assert_eq!(lignes(&image), attendu, "{nom}");
        assert!(!glisse(&journal));
        let suite = [&gestes[..], &[&ailleurs]].concat();
        let (sans, _) = rendre(&format!("lachee-{nom}-ailleurs"), &fichiers(6), &suite);
        assert!(nue(&image) != nue(&sans), "{nom} : le survol est figé");
    }
    // Pressé sur un nom, puis sur le fond : ni fichier, ni rectangle.
    let nom = [&*a("appui", 120, 137), INACTIVE, &loin];
    let (_, journal) = rendre("lachee-nom", &fichiers(6), &nom);
    assert!(!glisse(&journal), "journal :\n{journal}");
    let haut = a("survol", 300, 200);
    let fond = [&*a("appui", 400, 330), INACTIVE, &haut];
    assert!(choix("lache-fond", &fond).is_empty());
    // Et le relâché qui arrive tard n'est plus un clic, qui viderait le choix.
    let un = choisir(&["f1.txt"]);
    let tard = [
        &*un,
        &a("appui", 400, 330),
        INACTIVE,
        &a("relache", 400, 330),
    ];
    assert_eq!(choix("lache-fond-tard", &tard), [1]);
}

#[test]
fn le_clic_d_apres_un_relache_perdu_compte() {
    // Le bouton s'est relâché ailleurs, sans rien dire : le premier clic du retour est un clic.
    let revenir = ["{ active = false }", "{ active = true }"];
    let cas = |nom: &str, geste: &[&str], (x, y): (u32, u32)| {
        let clic = [&*a("appui", x, y), &a("relache", x, y)];
        choix(nom, &[geste, &revenir, &clic].concat())
    };
    let fond = [&*a("appui", 400, 330), &a("survol", 300, 200)];
    assert!(cas("perdu-fond", &fond, (400, 330)).is_empty());
    let ligne = [&*a("appui", 300, 137), &a("survol", 320, 170)];
    assert_eq!(cas("perdu-ligne", &ligne, (300, 257)), [4]);
    // Sans avoir bougé, depuis le vide d'une ligne, puis son nom.
    assert_eq!(cas("perdu-vide", &ligne[..1], (300, 257)), [4]);
    let nom = a("appui", 120, 137);
    assert_eq!(cas("perdu-nom", &[&nom], (300, 257)), [4]);
}

#[test]
fn la_liste_tiree_defile_selon_sa_grille() {
    // À 1920 px, la carte de droite va de 1098 à 1912 px. Le bouton Précédent, au-dessus de celle de gauche,
    // qui n'a qu'une ligne, en fait l'active : la liste de droite, longue, défile encore.
    let essai = Essai::nouveau();
    let noms: Vec<String> = (0..60).map(|i| format!("\"D/f{i:02}.txt:2048\"")).collect();
    let rendre = |nom: &str, suite: &[&str]| {
        let ouvrir = r#"{ choisir = "D" }, { touche = "Entree" }, { montre = "D" }"#;
        let debut = [
            F10,
            r#"{ touche = "Tab" }"#,
            ouvrir,
            "{ appui = [1750.0, 137.0] }",
            "{ survol = [600.0, 500.0] }",
            r#"{ souris = "precedent" }"#,
        ];
        let gestes = [&debut[..], suite].concat().join(", ");
        let contenu = format!(
            "fichiers = [\"D/\", {}]\ngestes = [{gestes}]",
            noms.join(", ")
        );
        let scenario = essai.scenario_de(nom, (1920, 1030), &contenu);
        essai
            .image(&scenario, &format!("{nom}.png"))
            .zone(122, 970, 1110, 1890)
    };
    let avant = rendre("autre-actif", &[]);
    let defilee = rendre(
        "autre-actif-molette",
        &["{ molette = [600.0, 500.0, -300.0] }"],
    );
    assert!(avant != defilee, "la liste tirée n'a pas défilé");
}
