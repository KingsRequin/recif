//! Le rectangle de sélection à la souris (R831 à R835).
//!
//! À 640 × 400, barre latérale en rail, les lignes vont de 73 à 623 px, la première de 122 à 152 px ; le
//! nom commence à 111 px. Six fichiers laissent le fond à partir de 302 px, jusque vers 355 px.

mod interrompu;
mod sans_choix;

use super::double::F10;
use super::*;

const SELECTION: u32 = 0x282B31;
const TRAIT: u32 = 0xC6CCD4;

/// `n` fichiers, `f0.txt`, `f1.txt`…
fn fichiers(n: usize) -> String {
    let noms: Vec<String> = (0..n).map(|i| format!("\"f{i}.txt:2048\"")).collect();
    format!("fichiers = [{}]\n", noms.join(", "))
}

/// Un geste du pointeur (`appui`, `survol`, `relache`) à cette place.
fn a(geste: &str, x: u32, y: u32) -> String {
    format!("{{ {geste} = [{x}.0, {y}.0] }}")
}

fn avec(geste: &str, x: u32, y: u32, touche: &str) -> String {
    format!("{{ {geste} = [{x}.0, {y}.0], {touche} = true }}")
}

fn choisir(noms: &[&str]) -> String {
    let gestes = noms.iter().enumerate().map(|(i, nom)| {
        let geste = if i == 0 { "choisir" } else { "ajouter" };
        format!("{{ {geste} = \"{nom}\" }}")
    });
    gestes.collect::<Vec<_>>().join(", ")
}

/// Le rendu de `contenu` après `gestes` : l'image et le journal.
fn rendre(nom: &str, contenu: &str, gestes: &[&str]) -> (Image, String) {
    let essai = Essai::nouveau();
    let contenu = format!("{contenu}gestes = [{}]", gestes.join(", "));
    let rendu = essai.rendre(&essai.scenario(nom, &contenu), &format!("{nom}.png"), &[]);
    rendu.reussi();
    (Image::lire(&rendu.image), rendu.journal)
}

/// Les lignes choisies à l'écran : au bord droit, là où aucun texte ni rectangle ne va.
fn lignes(image: &Image) -> Vec<u32> {
    (0..7)
        .filter(|i| image.pixel(619, 128 + 30 * i) == SELECTION)
        .collect()
}

/// Les lignes choisies de six fichiers, après `gestes`.
fn choix(nom: &str, gestes: &[&str]) -> Vec<u32> {
    lignes(&rendre(nom, &fichiers(6), gestes).0)
}

fn glisse(journal: &str) -> bool {
    journal.contains("Glisser fictif, rien ne part")
}

#[test]
fn tirer_du_fond_choisit() {
    let (depart, bout) = (a("appui", 400, 330), a("survol", 300, 200));
    let (image, _) = rendre("fond-tire", &fichiers(6), &[&depart, &bout]);
    assert_eq!(lignes(&image), [2, 3, 4, 5]);
    assert!(image.pixel(300, 320) == TRAIT && image.pixel(350, 200) == TRAIT);
    // Au relâché, le choix reste et le tracé part.
    let lache = a("relache", 300, 200);
    let (image, journal) = rendre("fond-lache", &fichiers(6), &[&depart, &bout, &lache]);
    assert_eq!(lignes(&image), [2, 3, 4, 5]);
    assert_ne!(image.pixel(300, 320), TRAIT);
    assert!(!glisse(&journal));
    // Reculer rend les lignes ; sous le seuil, rien ne part.
    let recule = a("survol", 300, 290);
    assert_eq!(choix("fond-recule", &[&depart, &bout, &recule]), [5]);
    let presque = a("survol", 397, 327);
    let (image, _) = rendre("fond-presque", &fichiers(6), &[&depart, &presque]);
    assert_ne!(image.pixel(398, 327), TRAIT);
}

#[test]
fn tirer_le_nom_glisse_le_fichier() {
    let gestes = [a("appui", 120, 137), a("survol", 120, 200)];
    let gestes = gestes.each_ref().map(String::as_str);
    let (image, journal) = rendre("nom-tire", &fichiers(6), &gestes);
    assert!(glisse(&journal), "journal :\n{journal}");
    assert_eq!(lignes(&image), [0]);
}

#[test]
fn tirer_la_date_d_une_ligne_non_choisie_choisit() {
    let depart = a("appui", 300, 137);
    // Dès l'appui, la ligne est choisie.
    assert_eq!(choix("date-appui", &[&depart]), [0]);
    let bout = a("survol", 320, 200);
    let (image, journal) = rendre("date-tiree", &fichiers(6), &[&depart, &bout]);
    assert!(!glisse(&journal), "journal :\n{journal}");
    assert_eq!(lignes(&image), [0, 1, 2]);
    // La liste compacte, au-delà du nom.
    let compacte = r#"{ touche = "3", ctrl = true, maj = true }"#;
    let gestes = [compacte, &a("appui", 200, 137), &a("survol", 210, 170)];
    let (_, journal) = rendre("compacte-tiree", &fichiers(6), &gestes);
    assert!(!glisse(&journal), "journal :\n{journal}");
}

#[test]
fn tirer_une_ligne_choisie_glisse_tout() {
    let deux = choisir(&["f0.txt", "f2.txt"]);
    let gestes = [&*deux, &a("appui", 300, 137), &a("survol", 300, 230)];
    let (image, journal) = rendre("choisie-tiree", &fichiers(6), &gestes);
    let parti = journal.lines().find(|l| glisse(l)).expect("un glisser");
    assert!(parti.contains("f0.txt") && parti.contains("f2.txt"));
    assert_eq!(lignes(&image), [0, 2]);
}

#[test]
fn ctrl_part_du_choix_d_avant_l_appui() {
    let deux = choisir(&["f1.txt", "f3.txt"]);
    let appui = avec("appui", 300, 137, "ctrl");
    // L'appui attend le relâché, ou le rectangle.
    assert_eq!(choix("ctrl-appui", &[&deux, &appui]), [1, 3]);
    let lache = a("relache", 300, 137);
    assert_eq!(choix("ctrl-clic", &[&deux, &appui, &lache]), [0, 1, 3]);
    let bout = avec("survol", 320, 200, "ctrl");
    assert_eq!(choix("ctrl-tire", &[&deux, &appui, &bout]), [0, 2, 3]);
    // Maj ajoute.
    let maj = avec("appui", 300, 137, "maj");
    let bout = a("survol", 320, 200);
    assert_eq!(choix("maj-tire", &[&deux, &maj, &bout]), [0, 1, 2, 3]);
}

#[test]
fn echap_rend_le_choix() {
    let un = choisir(&["f1.txt"]);
    let (depart, bout) = (a("appui", 400, 330), a("survol", 300, 200));
    let echap = r#"{ touche = "Echap" }"#;
    let (image, _) = rendre("echap", &fichiers(6), &[&un, &depart, &bout, echap]);
    assert_eq!(lignes(&image), [1]);
    assert_ne!(image.pixel(300, 320), TRAIT);
    // Rien ne reprend avant un autre appui, et le relâché n'est pas un clic sur le fond.
    let suite = [&*un, &depart, &bout, echap, &a("survol", 300, 140)];
    assert_eq!(choix("echap-suite", &suite), [1]);
    let lache = [&*un, &depart, &bout, echap, &a("relache", 300, 200)];
    assert_eq!(choix("echap-lache", &lache), [1]);
    // Le choix d'une ligne dès son appui se rend aussi.
    let ligne = [&*un, &a("appui", 300, 230), &a("survol", 300, 200), echap];
    assert_eq!(choix("echap-ligne", &ligne), [1]);
    // Toute autre touche est prise : Fin choisirait la dernière ligne.
    let fin = [&*un, &depart, &bout, r#"{ touche = "Fin" }"#];
    assert_eq!(choix("rectangle-touche", &fin), [2, 3, 4, 5]);
}

#[test]
fn un_clic_sur_le_fond_vide_le_choix() {
    let un = choisir(&["f1.txt"]);
    assert!(choix("fond-clic", &[&un, &a("clic", 400, 330)]).is_empty());
    for touche in ["ctrl", "maj"] {
        let appui = avec("appui", 400, 330, touche);
        let lache = a("relache", 400, 330);
        let nom = format!("fond-clic-{touche}");
        assert_eq!(choix(&nom, &[&un, &appui, &lache]), [1], "{touche}");
    }
}

#[test]
fn le_rectangle_suit_les_arrivees() {
    // f1 choisie, puis Ctrl et un rectangle sur les deux dernières lignes. Un fichier arrive au-dessus :
    // le rectangle reste où il est à l'écran, et touche une ligne de plus.
    let debut = [
        choisir(&["f1.txt"]),
        avec("appui", 400, 330, "ctrl"),
        a("survol", 300, 280),
    ];
    let arrivee = r#"{ apparait = "e.txt" }"#;
    let debut = debut.each_ref().map(String::as_str);
    assert_eq!(choix("avant-l-arrivee", &debut), [1, 5]);
    let apres = [&debut[..], &[arrivee]].concat();
    assert_eq!(choix("arrivee", &apres), [2, 5, 6]);
    let rendu = [&apres[..], &[r#"{ touche = "Echap" }"#]].concat();
    assert_eq!(choix("arrivee-echap", &rendu), [2]);
}

/// Trente fichiers, puis le pointeur mené d'une date jusque dans la bande du bas.
const TRENTE: usize = 30;

#[test]
fn la_minuterie_s_arrete_au_relache() {
    const ARMEE: &str = "un minuteur reste armé";
    let debut = [a("appui", 300, 137), a("survol", 320, 345)];
    let debut = debut.each_ref().map(String::as_str);
    let rendre =
        |nom: &str, suite: &[&str]| rendre(nom, &fichiers(TRENTE), &[&debut[..], suite].concat());
    let liste = |image: &Image| image.zone(122, 350, 230, 623);
    let (tenue, journal) = rendre("bord", &[]);
    assert!(journal.contains(ARMEE), "journal :\n{journal}");
    let (defilee, _) = rendre("bord-attendu", &["{ attendre = 500 }"]);
    assert!(liste(&defilee) != liste(&tenue), "rien n'a défilé");
    // Relâché, plus rien ne bouge.
    let lache = a("relache", 320, 345);
    let (arretee, journal) = rendre("bord-lache", &[&lache]);
    assert!(!journal.contains(ARMEE), "journal :\n{journal}");
    let (plus_tard, _) = rendre("bord-lache-attendu", &[&lache, "{ attendre = 500 }"]);
    assert!(liste(&arretee) == liste(&plus_tard));
    // Hors de la bande, ou au bout de la liste : arrêtée aussi, le bouton tenu.
    let (_, journal) = rendre("bord-quitte", &[&a("survol", 320, 250)]);
    assert!(!journal.contains(ARMEE), "journal :\n{journal}");
    let (_, journal) = rendre("bord-au-bout", &["{ molette = [320.0, 345.0, -2000.0] }"]);
    assert!(!journal.contains(ARMEE), "journal :\n{journal}");
}

#[test]
fn la_molette_defile_sous_le_rectangle() {
    // Défilée d'une ligne, avec Ctrl aussi : le rectangle en touche une de plus, celle du départ
    // comprise, qui n'est plus dans la vue.
    let debut = [a("appui", 300, 137), a("survol", 320, 230)];
    let debut = debut.each_ref().map(String::as_str);
    let compter = |nom: &str, suite: &[&str]| {
        let (image, _) = rendre(nom, &fichiers(TRENTE), &[&debut[..], suite].concat());
        lignes(&image)
    };
    assert_eq!(compter("sans-molette", &[]), [0, 1, 2, 3]);
    let tournee = "{ molette = [320.0, 230.0, -30.0] }";
    assert_eq!(compter("molette", &[tournee]), [0, 1, 2, 3]);
    let lache = a("relache", 320, 230);
    let retour = "{ molette = [320.0, 230.0, 30.0] }";
    let revenue = [tournee, &lache, retour];
    assert_eq!(compter("molette-lachee", &revenue), [0, 1, 2, 3, 4]);
    let ctrl = "{ molette = [320.0, 230.0, -30.0], ctrl = true }";
    let revenue = [ctrl, &lache, retour];
    assert_eq!(compter("molette-ctrl", &revenue), [0, 1, 2, 3, 4]);
}

#[test]
fn un_nom_refuse_retient_le_rectangle() {
    const SAISI: &str = r#"{ choisir = "f0.txt" }, { touche = "F2" }, { saisie = "F3" }"#;
    let (depart, bout) = (a("appui", 400, 330), a("survol", 300, 200));
    let (appui, _) = rendre("refus-appui", &fichiers(6), &[SAISI, &depart]);
    let (tire, _) = rendre("refus-tire", &fichiers(6), &[SAISI, &depart, &bout]);
    assert!(appui.sous_l_adresse() == tire.sous_l_adresse());
    // Un nom accepté se valide dès l'appui, dans le panneau déjà actif aussi.
    const LIBRE: &str = r#"{ choisir = "f0.txt" }, { touche = "F2" }, { saisie = "neuf" }"#;
    let (_, journal) = rendre("nom-valide", &fichiers(6), &[LIBRE, &depart]);
    let renommages = operations(&journal);
    assert!(
        renommages.len() == 1 && renommages[0].contains("neuf.txt"),
        "journal :\n{journal}"
    );
}

#[test]
fn l_apercu_attend_le_relache() {
    // À 1920 px, l'aperçu à droite : il garde f1 tant que le bouton est tenu, comme les boutons d'action.
    let essai = Essai::avec_apercu();
    let rendre = |nom: &str, gestes: &[&str]| {
        let contenu = format!("{}gestes = [{}]", fichiers(6), gestes.join(", "));
        essai.image(
            &essai.scenario_de(nom, (1920, 1030), &contenu),
            &format!("{nom}.png"),
        )
    };
    let apercu = |image: &Image| image.zone(100, 940, 1420, 1900);
    let un = choisir(&["f1.txt"]);
    let (depart, bout) = (a("appui", 700, 600), a("survol", 600, 200));
    let avant = rendre("apercu-avant", &[&un]);
    let tenu = rendre("apercu-tenu", &[&un, &depart, &bout]);
    assert!(apercu(&avant) == apercu(&tenu), "l'aperçu n'a pas attendu");
    assert!(
        avant.barre_depuis(1000) != tenu.barre_depuis(1000),
        "la barre d'état attend"
    );
    let lache = rendre(
        "apercu-lache",
        &[&un, &depart, &bout, &a("relache", 600, 200)],
    );
    assert!(apercu(&avant) != apercu(&lache), "l'aperçu n'a pas suivi");
}

#[test]
fn le_rectangle_active_son_panneau() {
    let essai = Essai::nouveau();
    let gestes = [
        F10.to_owned(),
        a("clic", 400, 500),
        a("appui", 1400, 500),
        a("survol", 1300, 140),
    ];
    let contenu = format!("{}gestes = [{}]", fichiers(6), gestes.join(", "));
    let scenario = essai.scenario_de("rectangle-droite", (1920, 1030), &contenu);
    let rendu = essai.rendre(&scenario, "rectangle-droite.png", &[]);
    let image = Image::lire(&rendu.reussi().image);
    assert_eq!(image.pixel(1300, 450), TRAIT);
    assert_ne!(image.pixel(424, 450), TRAIT);
    assert!(
        rendu.journal.contains("du second panneau (actif)"),
        "journal :\n{}",
        rendu.journal
    );
}

#[test]
fn une_relecture_garde_le_rectangle() {
    // Le dossier montré change de nom pendant qu'une ligne tient la souris : il se relit, toutes ses
    // lignes se refont, et le rectangle suit encore le pointeur.
    let fichiers: Vec<String> = (0..6).map(|i| format!("\"D/f{i}.txt:2048\"")).collect();
    let contenu = format!("fichiers = [\"D/\", {}]\n", fichiers.join(", "));
    let gestes = [
        r#"{ choisir = "D" }, { touche = "Entree" }, { montre = "D" }"#,
        &a("appui", 300, 137),
        &a("survol", 320, 170),
        r#"{ renomme = ["D", "E"] }, { montre = "E" }"#,
        &a("survol", 320, 200),
    ];
    let (image, _) = rendre("relecture", &contenu, &gestes);
    assert_eq!(lignes(&image), [0, 1, 2]);
    let fin = a("relache", 320, 200);
    let lache = [&gestes[..], &[&fin]].concat();
    let (image, _) = rendre("relecture-lachee", &contenu, &lache);
    assert_eq!(lignes(&image), [0, 1, 2]);
    assert_ne!(image.pixel(320, 180), TRAIT);
}

#[test]
fn rien_n_est_survole_sous_un_geste_ou_un_menu() {
    let ligne = a("survol", 300, 230);
    // Le bout de la ligne, à droite d'un menu ouvert sous la première.
    let nue = |image: &Image| image.zone(215, 240, 560, 623);
    let rendre = |nom: &str, gestes: &[&str]| nue(&rendre(nom, &fichiers(6), gestes).0);
    let jamais = rendre("sans-survol", &[]);
    assert!(rendre("survolee", &[&ligne]) != jamais);
    // Le fond tenu, du bouton droit, ou une autre ligne, du bouton du milieu.
    let droit = r#"{ appui = [400.0, 330.0], bouton = "droit" }"#;
    assert!(rendre("fond-tenu", &[droit, &ligne]) == jamais);
    let milieu = r#"{ appui = [300.0, 137.0], bouton = "milieu" }"#;
    assert!(rendre("milieu-tenu", &[milieu, &ligne]) == jamais);
    // Un menu ouvert au clavier, loin de la ligne ; fermé, elle est de nouveau survolée.
    let ouvert = [&*choisir(&["f0.txt"]), &ligne, r#"{ touche = "Menu" }"#];
    assert!(rendre("sous-un-menu", &ouvert) == jamais);
    let ferme = [&ouvert[..], &[r#"{ touche = "Echap" }"#]].concat();
    assert!(rendre("menu-ferme", &ferme) != jamais);
}

#[test]
fn perdre_le_clavier_vaut_un_relache() {
    // Le relâché ne viendra jamais : le choix reste, et le pointeur n'emmène plus rien.
    let (depart, bout) = (a("appui", 400, 330), a("survol", 300, 260));
    let (loin, ailleurs) = (a("survol", 320, 168), a("survol", 320, 330));
    let gestes = [&*depart, &bout, "{ active = false }", &loin];
    let (image, _) = rendre("clavier-perdu", &fichiers(6), &gestes);
    assert_eq!(lignes(&image), [4, 5]);
    let nue = |image: &Image| image.zone(155, 180, 73, 623);
    let suite = [&gestes[..], &[&ailleurs]].concat();
    let (sans, _) = rendre("clavier-perdu-ailleurs", &fichiers(6), &suite);
    assert!(nue(&image) != nue(&sans), "la ligne n'est pas survolée");
}
