//! Taper dans la liste filtre le dossier (R836 à R838) : la frappe passe de la liste au champ de recherche, et
//! le clavier en revient.
//!
//! Deux suites de gestes qui mènent au même endroit donnent la même image, curseur de texte et anneau du
//! clavier compris. Un scénario garde donc le même nom d'un rendu à l'autre : l'adresse le montre.

use super::double::{F10, clic};
use super::*;

/// Dans l'ordre de la liste : `Photos`, `notes.txt`, `phare.txt`, `phono.txt`.
const FICHIERS: &str = "fichiers = [\"Photos/\", \"Photos/plage.jpg:2048\", \"notes.txt:2048\", \
                        \"phare.txt:2048\", \"phono.txt:2048\"]\n";
const CTRL_F: &str = r#"{ touche = "f", ctrl = true }"#;
const ENTREE: &str = r#"{ touche = "Entree" }"#;
const ECHAP: &str = r#"{ touche = "Echap" }"#;
const BAS: &str = r#"{ touche = "Bas" }"#;
const SUPPR: &str = r#"{ touche = "Suppr" }"#;

fn taper(texte: &str) -> String {
    format!("{{ saisie = \"{texte}\" }}")
}

/// La même frappe, sans laisser tourner la boucle depuis le geste d'avant.
fn aussitot(touche: &str) -> String {
    format!("{{ touche = \"{touche}\", aussitot = true }}")
}

/// Le rendu de [`FICHIERS`] après `gestes`, et le journal de ce rendu.
fn rendre(gestes: &[&str]) -> (Image, String) {
    rendre_de((640, 400), gestes)
}

fn rendre_de(taille: (u32, u32), gestes: &[&str]) -> (Image, String) {
    let essai = Essai::nouveau();
    let contenu = format!("{FICHIERS}gestes = [{}]", gestes.join(", "));
    let scenario = essai.scenario_de("filtre", taille, &contenu);
    let rendu = essai.rendre(&scenario, "filtre.png", &[]);
    rendu.reussi();
    (Image::lire(&rendu.image), rendu.journal)
}

#[track_caller]
fn pareils(un: &[&str], autre: &[&str]) {
    let (a, b) = (rendre(un).0, rendre(autre).0);
    assert!(
        a.pixels == b.pixels,
        "{un:?}\nne mène pas où mène\n{autre:?}"
    );
}

#[track_caller]
fn differents(un: &[&str], autre: &[&str]) {
    let (a, b) = (rendre(un).0, rendre(autre).0);
    assert!(a.pixels != b.pixels, "{un:?}\nmène où mène\n{autre:?}");
}

fn lancements(journal: &str) -> Vec<&str> {
    (journal.lines())
        .filter(|l| l.contains("Lancement fictif, rien n'est lancé"))
        .collect()
}

/// La seule opération du journal est la mise à la corbeille de `chemin`.
#[track_caller]
fn supprime(journal: &str, chemin: &str) {
    let vues = operations(journal);
    let attendu = format!(r"{}\\{chemin}", "filtre");
    assert!(
        vues.len() == 1 && vues[0].contains(&attendu),
        "« {attendu} » attendu : {vues:?}"
    );
}

#[test]
fn les_lettres_tapees_avant_le_focus_s_ajoutent() {
    let attendu = [CTRL_F, &taper("pho")];
    let (h, o) = (aussitot("h"), aussitot("o"));
    pareils(&[r#"{ touche = "p" }"#, &h, &o], &attendu);
    // Les trois dans un même geste, puis tenue.
    pareils(&[&taper("pho")], &attendu);
    pareils(
        &[r#"{ touche = "p", repetitions = 2 }"#],
        &[CTRL_F, &taper("ppp")],
    );
    // Rien de tout cela ne vaudrait si une lettre de moins se montrait pareil.
    differents(&[CTRL_F, &taper("ph")], &attendu);
}

#[test]
fn la_deuxieme_lettre_n_efface_pas_la_premiere() {
    pareils(&[&taper("p"), &taper("h")], &[CTRL_F, &taper("ph")]);
    // Le clavier revenu à la liste, la recherche ouverte : la lettre s'ajoute, et la suite aussi.
    let gestes = [&*taper("p"), BAS, &taper("h"), &taper("o")];
    let champ = |image: &Image| image.zone(47, 82, 190, 480);
    let vu = champ(&rendre(&gestes).0);
    assert!(vu == champ(&rendre(&[CTRL_F, &taper("pho")]).0));
}

#[test]
fn entree_ouvre_le_resultat_seul() {
    // Un fichier, une seule fois, même tenue ; le champ garde le clavier.
    let tenue = r#"{ touche = "Entree", repetitions = 3 }"#;
    let (_, journal) = rendre(&[&taper("not"), tenue]);
    let lances = lancements(&journal);
    assert!(
        lances.len() == 1 && lances[0].contains("notes.txt"),
        "{lances:?}"
    );
    pareils(
        &[&taper("not"), ENTREE, &taper("e")],
        &[&taper("note"), ENTREE],
    );
    // Un dossier : la recherche part avec l'ancien, et le clavier est à la liste du nouveau.
    let (_, journal) = rendre(&[&taper("phot"), ENTREE, BAS, SUPPR]);
    assert!(lancements(&journal).is_empty(), "{journal}");
    supprime(&journal, r"Photos\\plage.jpg");
    // De même si la suite n'attend pas.
    let (_, journal) = rendre(&[&taper("phot"), ENTREE, &aussitot("n"), ECHAP, BAS, SUPPR]);
    supprime(&journal, r"Photos\\plage.jpg");
}

#[test]
fn entree_sur_plusieurs_descend_dans_la_liste() {
    let (_, journal) = rendre(&[&taper("ph"), ENTREE, SUPPR]);
    assert!(lancements(&journal).is_empty(), "{journal}");
    supprime(&journal, "Photos");
    pareils(&[&taper("ph"), ENTREE], &[&taper("ph"), BAS]);
    // Tenue, elle n'ouvre pas le premier à la suite ; un second appui, si.
    let tenue = r#"{ touche = "Entree", repetitions = 3 }"#;
    pareils(&[&taper("ph"), tenue], &[&taper("ph"), BAS]);
    let (_, journal) = rendre(&[&taper(".txt"), ENTREE, ENTREE]);
    let lances = lancements(&journal);
    assert!(lances.len() == 1 && lances[0].contains("notes.txt"));
    // Un champ vide n'a pas de résultat, et rien ne descend vers une liste vide.
    let (_, journal) = rendre(&[CTRL_F, ENTREE, SUPPR]);
    supprime(&journal, "Photos");
    let retour = r#"{ touche = "Retour" }"#;
    pareils(
        &[&taper("phx"), ENTREE, BAS, retour, &taper("o")],
        &[&taper("pho")],
    );
}

#[test]
fn echap_dans_la_liste_ferme_la_recherche() {
    // Tout le dossier revient, et le choix fait parmi les résultats reste.
    pareils(&[&taper("ph"), BAS, ECHAP], &[BAS]);
    // Du champ aussi, d'où le clavier revient à la liste.
    pareils(&[&taper("ph"), ECHAP, BAS], &[BAS]);
    // Sans recherche, elle ne fait rien.
    pareils(&[ECHAP], &[r#"{ attendre = 0 }"#]);
    // Un menu et un rectangle la prennent d'abord.
    let menu = r#"{ touche = "Menu" }"#;
    pareils(&[&taper("ph"), BAS, menu, ECHAP], &[&taper("ph"), BAS]);
    let tirer = [
        "{ appui = [400.0, 330.0] }",
        "{ survol = [300.0, 200.0] }",
        "{ relache = [300.0, 200.0] }",
    ];
    let [appui, survol, relache] = tirer;
    differents(&[&taper("ph"), appui, survol], &[&taper("ph"), survol]);
    let annule = [&*taper("ph"), appui, survol, ECHAP, relache];
    let garde = champ_ouvert(&rendre(&annule).0);
    assert!(garde, "Échap a pris la recherche avec le rectangle");
    let ferme = [&annule[..], &[ECHAP]].concat();
    assert!(!champ_ouvert(&rendre(&ferme).0));
}

/// Le champ d'adresse porte la bordure d'un champ ouvert (`Balise.focus`), pas celle du chemin.
fn champ_ouvert(image: &Image) -> bool {
    let bord = |image: &Image| image.pixel(300, 47);
    let vu = bord(image);
    let ferme = bord(&rendre(&[r#"{ attendre = 0 }"#]).0);
    let ouvert = bord(&rendre(&[CTRL_F]).0);
    assert!(ouvert != ferme, "rien à distinguer");
    assert!(vu == ouvert || vu == ferme);
    vu == ouvert
}

#[test]
fn le_choix_reste_en_vue_quand_la_recherche_se_ferme() {
    let noms: Vec<String> = (0..80).map(|i| format!("\"f{i:02}.txt:100\"")).collect();
    let essai = Essai::nouveau();
    let rendre = |gestes: &str| {
        let contenu = format!("fichiers = [{}]\ngestes = [{gestes}]", noms.join(", "));
        essai.image(&essai.scenario("loin", &contenu), "loin.png")
    };
    let trouve = rendre(&format!("{}, {BAS}, {ECHAP}", taper("f60")));
    // La ligne choisie, là où aucun texte ne va.
    const SELECTION: u32 = 0x282B31;
    assert!((122..350).any(|y| trouve.pixel(619, y) == SELECTION));
    // Ce n'est pas la première de la liste restée en haut.
    assert!(trouve.pixels != rendre(BAS).pixels);
}

#[test]
fn taper_dans_une_liste_defilee_montre_les_premiers_resultats() {
    let noms: Vec<String> = (0..80).map(|i| format!("\"f{i:02}.txt:100\"")).collect();
    let essai = Essai::nouveau();
    let liste = |gestes: &str| {
        let contenu = format!("fichiers = [{}]\ngestes = [{gestes}]", noms.join(", "));
        let image = essai.image(&essai.scenario("defilee", &contenu), "defilee.png");
        image.zone(122, 312, 70, 630)
    };
    let f = taper("f");
    // Le pointeur voile une ligne : il est au même endroit dans l'image attendue.
    let survol = "{ survol = [400.0, 250.0] }";
    for (defiler, sans_defiler) in [
        ("{ molette = [400.0, 250.0, -900.0] }", survol),
        // Le curseur et le choix restent sur le dernier.
        (r#"{ touche = "Fin" }"#, "{ attendre = 0 }"),
    ] {
        let attendu = liste(&format!("{sans_defiler}, {f}"));
        assert!(liste(defiler) != attendu, "{defiler} ne défile pas");
        assert!(liste(&format!("{defiler}, {f}")) == attendu, "{defiler}");
    }
}

#[test]
fn ctrl_f_reprend_le_champ_deja_ouvert() {
    // Le clavier descendu dans la liste, Ctrl+F et F3 le ramènent au champ, tout choisi : la suite remplace.
    let champ = |gestes: &[&str]| rendre(gestes).0.zone(47, 82, 190, 480);
    let attendu = champ(&[CTRL_F, &taper("not")]);
    for touche in [CTRL_F, r#"{ touche = "F3" }"#] {
        assert!(
            champ(&[&taper("ph"), BAS, touche, &taper("not")]) == attendu,
            "{touche}"
        );
    }
    // Une lettre tapée ensuite dans la liste s'ajoute encore.
    let suite = [
        CTRL_F,
        &*taper("n"),
        BAS,
        CTRL_F,
        &taper("n"),
        BAS,
        &taper("ot"),
    ];
    assert!(champ(&suite) == attendu);
}

#[test]
fn un_second_panneau_rouvert_garde_la_premiere_lettre() {
    const LARGE: (u32, u32) = (1920, 1030);
    let champ = |gestes: &[&str]| rendre_de(LARGE, gestes).0.zone(47, 82, 1210, 1500);
    let a_droite = clic(1500, 600);
    let attendu = champ(&[F10, &a_droite, CTRL_F, &taper("pho")]);
    let rouverte = r#"{ fenetre = "rouverte" }"#;
    // Autant d'appels qu'avant, moins, ou plus.
    for avant in [&[taper("ph")][..], &[taper("ph"), ECHAP.into(), taper("n")]] {
        for revenir in [&[rouverte, F10][..], &[F10, F10]] {
            let mut gestes = vec![F10, &a_droite];
            gestes.extend(avant.iter().map(String::as_str));
            gestes.push(ECHAP);
            gestes.extend(revenir);
            gestes.push(&a_droite);
            for lettres in [&["pho"][..], &["n", "pho"]] {
                let mut gestes = gestes.clone();
                let lettres: Vec<String> = lettres.iter().map(|l| taper(l)).collect();
                for (i, l) in lettres.iter().enumerate() {
                    if i > 0 {
                        gestes.push(ECHAP);
                    }
                    gestes.push(l);
                }
                assert!(champ(&gestes) == attendu, "{gestes:?}");
            }
        }
    }
}

#[test]
fn ctrl_f_refuse_par_un_nom_n_appelle_pas_le_champ() {
    let refuse = [
        &*taper("ph"),
        BAS,
        r#"{ touche = "F2" }"#,
        &taper("a?b"),
        CTRL_F,
    ];
    // Le nom abandonné, le clavier est à la liste et y reste quand l'adresse se remontre (F5) : Suppr y agit.
    let f5 = r#"{ touche = "F5" }"#;
    let (_, journal) = rendre(&[&refuse[..], &[ECHAP, f5, SUPPR]].concat());
    supprime(&journal, "Photos");
}

#[test]
fn un_menu_ouvert_garde_les_lettres() {
    let choisir = r#"{ choisir = "notes.txt" }"#;
    let p = taper("p");
    for (quoi, ouvrir) in [
        ("le menu d'actions", r#"{ touche = "Menu" }"#),
        ("la confirmation", r#"{ touche = "Suppr", maj = true }"#),
        ("la vue en grand", r#"{ touche = "Espace" }"#),
    ] {
        let (ouvert, _) = rendre(&[choisir, ouvrir]);
        assert!(ouvert.pixels != rendre(&[choisir]).0.pixels, "{quoi}");
        let (apres, _) = rendre(&[choisir, ouvrir, &p]);
        assert!(apres.pixels == ouvert.pixels, "{quoi} a laissé une lettre");
        // Refermé, rien n'a été filtré derrière.
        pareils(&[choisir, ouvrir, &p, ECHAP], &[choisir, ouvrir, ECHAP]);
    }
    // Le champ du renommage la prend pour lui : le nom se valide ensuite.
    let (_, journal) = rendre(&[choisir, r#"{ touche = "F2" }"#, &p, ENTREE]);
    let vues = operations(&journal);
    assert!(vues.len() == 1 && vues[0].contains("p.txt"), "{vues:?}");
}

#[test]
fn un_menu_ouvert_laisse_la_liste_ou_elle_est() {
    // Les menus rendent les touches qu'ils ne prennent pas. Ici Retour reviendrait au dossier d'avant, et Suppr
    // mettrait « plage.jpg » à la corbeille.
    let entrer = [r#"{ choisir = "Photos" }"#, ENTREE, BAS];
    for (quoi, ouvrir) in [
        ("le menu d'actions", r#"{ touche = "Menu" }"#),
        // Le chevron entre les deux derniers dossiers : le début du chemin est toujours abrégé.
        ("le menu du chemin", &clic(327, 64)),
    ] {
        let ouvert = [&entrer[..], &[ouvrir]].concat();
        let (image, _) = rendre(&ouvert);
        assert!(
            image.pixels != rendre(&entrer).0.pixels,
            "{quoi} ne s'est pas ouvert"
        );
        for touche in [r#"{ touche = "Retour" }"#, SUPPR, &taper("p")] {
            let (apres, journal) = rendre(&[&ouvert[..], &[touche]].concat());
            assert!(apres.pixels == image.pixels, "{quoi} a laissé {touche}");
            assert!(operations(&journal).is_empty(), "{journal}");
        }
    }
}

#[test]
fn un_caractere_d_altgr_n_ouvre_pas_la_recherche() {
    // Slint rend « é » sans dire Ctrl ni Alt : seul Windows sait qu'AltGr est tenue.
    let altgr = r#"{ touche = "é", ctrl = true, alt = true }"#;
    pareils(&[altgr], &[r#"{ attendre = 0 }"#]);
    pareils(&[r#"{ touche = "é" }"#], &[CTRL_F, &taper("é")]);
}

#[test]
fn chaque_panneau_filtre_le_sien() {
    const LARGE: (u32, u32) = (1920, 1030);
    let cartes = |gestes: &[&str]| {
        let (image, _) = rendre_de(LARGE, gestes);
        [(221, 1033), (1099, 1911)].map(|(gauche, droite)| image.zone(44, 960, gauche, droite))
    };
    let tab = r#"{ touche = "Tab" }"#;
    let vide = clic(1500, 600);
    let [gauche_ph, droite_entiere] = cartes(&[F10, &taper("ph"), &vide]);
    let [gauche_entiere, droite_not] = cartes(&[F10, tab, CTRL_F, &taper("not")]);
    assert!(gauche_ph != gauche_entiere && droite_not != droite_entiere);
    // Chacun le sien, à la suite ; la recherche d'en face reste ouverte.
    let deux = [F10, &*taper("ph"), &vide, &taper("not")];
    assert!(cartes(&deux) == [gauche_ph.clone(), droite_not.clone()]);
    // Le côté est celui de la frappe, même si elle suit Tab dans le même tour.
    let vite = [
        F10,
        &aussitot("Tab"),
        &aussitot("n"),
        &aussitot("o"),
        &aussitot("t"),
    ];
    assert!(cartes(&vite)[1] == droite_not);
    // Échap ne ferme que celle de l'actif.
    let ferme = cartes(&[&deux[..], &[ECHAP]].concat());
    assert!(ferme[0] == gauche_ph, "l'autre recherche s'est fermée");
    assert!(ferme[1] != droite_not);
}
