//! Le glisser sortant : le seuil, le choix emporté, les relâchés perdus.

use super::*;

/// Les glisser que le fictif a notés au journal, sans rien glisser.
fn glisses(journal: &str) -> Vec<&str> {
    journal
        .lines()
        .filter(|l| l.contains("Glisser fictif, rien ne part"))
        .collect()
}

#[test]
fn glisser_une_ligne_au_dela_du_seuil_la_glisse_seule() {
    // notes.txt appuyée, puis le pointeur à 3 px : sous le seuil (4 px du fictif), rien ne part ;
    // à 6 px, le glisser part avec notes.txt seule, que le fictif note sans rien glisser. Après
    // lui, Slint voit le bouton relâché hors de toute ligne et la souris sortie : aucune ligne ne
    // reste enfoncée ni survolée, notes.txt reste choisie, comme après un clic suivi d'une
    // souris partie.
    let essai = Essai::nouveau();
    let scenario = essai.scenario(
        "glisser-notes",
        &format!(
            "{PHOTOS_ET_NOTES}gestes = [{}]",
            r#"{ appui = [120.0, 167.0] }, { survol = [123.0, 167.0] },
               { survol = [126.0, 167.0] }"#
        ),
    );
    let rendu = essai.rendre(&scenario, "glisser-notes.png", &[]);
    rendu.reussi();
    let partis = glisses(&rendu.journal);
    assert_eq!(partis.len(), 1, "journal :\n{}", rendu.journal);
    assert!(
        partis[0].contains(r#"glisser-notes\\notes.txt"]"#) && !partis[0].contains("Photos"),
        "{}",
        partis[0]
    );
    assert!(
        rendu.journal.contains(
            "Glisser de 1 élément(s) fini : rien de déposé ; Récif, source, n'efface rien"
        ),
        "journal :\n{}",
        rendu.journal
    );
    let glisse = Image::lire(&rendu.image);
    let clic = essai.apres(
        "clic-notes",
        r#"{ clic = [120.0, 167.0] }, { survol = [-1.0, -1.0] }"#,
    );
    assert!(
        glisse.sous_l_adresse() == clic.sous_l_adresse(),
        "une ligne reste enfoncée ou survolée, ou le choix a changé"
    );
    let sous_le_seuil = journal_apres(
        "glisser-sous-le-seuil",
        r#"{ appui = [120.0, 167.0] }, { survol = [123.0, 167.0] }, { survol = [120.0, 170.0] }"#,
    );
    assert!(
        glisses(&sous_le_seuil).is_empty(),
        "journal :\n{sous_le_seuil}"
    );
}

#[test]
fn apres_le_glisser_le_clavier_est_a_la_liste() {
    // notes.txt choisie, puis le clavier dans la recherche (Ctrl+F), puis notes.txt glissée :
    // l'appui sur une ligne choisie ne choisit rien (R226), donc ne rend pas le clavier à la
    // liste ; au retour du glisser, il y est (R164), et Haut y choisit Photos, comme après un
    // clic sur notes.txt. Sans ce retour, Haut irait au champ de recherche, qui l'ignore.
    let essai = Essai::nouveau();
    const RECHERCHE: &str = r#"{ choisir = "notes.txt" }, { touche = "f", ctrl = true }"#;
    let glisse_haut = essai.apres(
        "glisser-puis-haut",
        &format!(
            r#"{RECHERCHE}, {{ appui = [120.0, 207.0] }}, {{ survol = [120.0, 220.0] }},
               {{ touche = "Haut" }}"#
        ),
    );
    let glisse = essai.apres(
        "glisser-sans-haut",
        &format!(r#"{RECHERCHE}, {{ appui = [120.0, 207.0] }}, {{ survol = [120.0, 220.0] }}"#),
    );
    let clic_haut = essai.apres(
        "clic-puis-haut",
        &format!(
            r#"{RECHERCHE}, {{ clic = [120.0, 207.0] }}, {{ survol = [-1.0, -1.0] }},
               {{ touche = "Haut" }}"#
        ),
    );
    assert!(
        glisse_haut.barre_d_etat() != glisse.barre_d_etat(),
        "Haut n'a rien fait après le glisser"
    );
    assert!(
        glisse_haut.sous_l_adresse() == clic_haut.sous_l_adresse(),
        "après le glisser, Haut n'a pas agi sur la liste comme après un clic"
    );
}

#[test]
fn un_appui_dont_le_relache_s_est_perdu_ne_mange_pas_le_suivant() {
    // Photos et notes.txt choisies (l'ancre sur notes.txt), un appui sur Photos dont le relâché
    // n'arrive jamais (pris par la boucle d'un autre), puis, une seconde après (pas un
    // double-clic), Maj+clic sur Photos : le nouvel appui du même bouton repart de zéro et fait
    // son Maj+clic, de l'ancre à Photos (les deux restent choisies). Ignoré, son relâché ferait
    // le clic de l'appui perdu : Photos seule.
    let essai = Essai::nouveau();
    const DEUX: &str = r#"{ choisir = "Photos" }, { ajouter = "notes.txt" }"#;
    let maj_clic = essai.apres(
        "appui-perdu-puis-maj-clic",
        &format!(
            r#"{DEUX}, {{ appui = [120.0, 137.0] }}, {{ attendre = 1000 }},
               {{ clic = [120.0, 137.0], maj = true }}"#
        ),
    );
    let deux = essai.apres("deux-choisies", DEUX);
    assert!(
        maj_clic.barre_d_etat() == deux.barre_d_etat(),
        "le Maj+clic qui suit un relâché perdu n'a pas été fait"
    );
}

#[test]
fn apres_un_relache_gauche_perdu_le_clic_droit_ouvre_le_menu() {
    // Un appui gauche sur notes.txt dont le relâché n'arrive jamais, puis, une seconde après,
    // Maj+clic droit sur notes.txt : l'appui droit repart de zéro avec son bouton (R226) et
    // ouvre au relâché le menu de Windows de notes.txt, que l'extérieur fictif note au journal.
    // Ignoré, il ne laisserait aucun menu.
    let journal = journal_apres(
        "gauche-perdu-puis-clic-droit",
        r#"{ appui = [120.0, 167.0] }, { attendre = 1000 },
           { clic = [120.0, 167.0], bouton = "droit", maj = true }"#,
    );
    let menus = menus_de_windows(&journal);
    assert!(
        menus.len() == 1 && menus[0].contains(r#"\\notes.txt"])"#),
        "journal :\n{journal}"
    );
}

#[test]
fn apres_un_relache_droit_perdu_le_clic_gauche_choisit() {
    // Photos et notes.txt choisies, un appui droit sur notes.txt dont le relâché n'arrive jamais,
    // puis, une seconde après, un clic gauche sur notes.txt : l'appui gauche repart de zéro avec
    // son bouton (R226) et choisit notes.txt seule au relâché, sans menu. Ignoré, il laisserait
    // les deux choisies.
    let essai = Essai::nouveau();
    const DEUX: &str = r#"{ choisir = "Photos" }, { ajouter = "notes.txt" }"#;
    let clic = essai.apres(
        "droit-perdu-puis-clic",
        &format!(
            r#"{DEUX}, {{ appui = [120.0, 167.0], bouton = "droit" }}, {{ attendre = 1000 }},
               {{ clic = [120.0, 167.0] }}"#
        ),
    );
    let seule = essai.apres("notes-seule", r#"{ choisir = "notes.txt" }"#);
    let deux = essai.apres("deux-choisies", DEUX);
    assert!(
        clic.barre_d_etat() == seule.barre_d_etat() && clic.barre_d_etat() != deux.barre_d_etat(),
        "le clic gauche qui suit un relâché droit perdu n'a pas choisi notes.txt seule"
    );
}

#[test]
fn glisser_l_element_en_renommage_valide_son_nom_sans_glisser() {
    // notes.txt en renommage, « carnet » saisi (un nom libre) : le glisser de notes.txt, saisie
    // hors de son champ (dans la colonne Taille), valide le renommage (R150) et ne part pas cette fois
    // (R227). Celui de Photos, une autre ligne, valide le renommage puis part avec Photos.
    const SAISI: &str = r#"{ choisir = "notes.txt" }, { touche = "F2" }, { saisie = "carnet" }"#;
    let journal = journal_apres(
        "glisser-renomme",
        &format!(r#"{SAISI}, {{ appui = [560.0, 167.0] }}, {{ survol = [560.0, 180.0] }}"#),
    );
    assert!(
        glisses(&journal).is_empty() && journal.contains("Glisser laissé"),
        "journal :\n{journal}"
    );
    let renommages = operations(&journal);
    assert!(
        renommages.len() == 1
            && renommages[0].contains("Renommer")
            && renommages[0].contains("carnet.txt"),
        "journal :\n{journal}"
    );

    let journal = journal_apres(
        "glisser-autre",
        &format!(r#"{SAISI}, {{ appui = [120.0, 137.0] }}, {{ survol = [120.0, 150.0] }}"#),
    );
    let partis = glisses(&journal);
    assert!(
        partis.len() == 1 && partis[0].contains(r#"glisser-autre\\Photos"]"#),
        "journal :\n{journal}"
    );
    let renommages = operations(&journal);
    assert!(
        renommages.len() == 1 && renommages[0].contains("carnet.txt"),
        "journal :\n{journal}"
    );
}

#[test]
fn glisser_une_ligne_choisie_emporte_tout_le_choix() {
    // Photos et notes.txt choisies : l'appui sur notes.txt ne change pas le choix (il attend le
    // relâché, R226), et le glisser emporte les deux ; le choix reste. Sans glisser, le relâché
    // choisit notes.txt seule, comme dans l'Explorateur.
    let essai = Essai::nouveau();
    const DEUX: &str = r#"{ choisir = "notes.txt" }, { ajouter = "Photos" }"#;
    let (image, journal) = rendu_seul(
        "glisser-deux",
        &format!(r#"{DEUX}, {{ appui = [120.0, 167.0] }}, {{ survol = [120.0, 180.0] }}"#),
    );
    let partis = glisses(&journal);
    assert_eq!(partis.len(), 1, "journal :\n{journal}");
    assert!(
        partis[0].contains(r#"glisser-deux\\Photos", "#)
            && partis[0].contains(r#"glisser-deux\\notes.txt"]"#),
        "{}",
        partis[0]
    );
    let deux = essai.apres("deux-choisis", DEUX);
    assert!(
        image.barre_d_etat() == deux.barre_d_etat(),
        "le choix a changé pendant le glisser"
    );
    let relache = essai.apres(
        "deux-puis-clic",
        &format!(r#"{DEUX}, {{ clic = [120.0, 167.0] }}"#),
    );
    let seule = essai.apres("notes-seule", r#"{ choisir = "notes.txt" }"#);
    assert!(
        relache.barre_d_etat() == seule.barre_d_etat(),
        "le clic sans glisser n'a pas choisi notes.txt seule"
    );
}

#[test]
fn glisser_du_bouton_droit_n_ouvre_pas_le_menu() {
    // Le bouton droit tenu sur notes.txt, puis le pointeur au-delà du seuil : le glisser part
    // (notes.txt choisie seule dès l'appui), et le menu, qui s'ouvre au relâché d'un clic droit
    // sans glisser (R226), ne s'ouvre pas. L'appui seul choisit notes.txt seule, comme dans
    // l'explorateur, sans rien ouvrir.
    let essai = Essai::nouveau();
    let (image, journal) = rendu_seul(
        "glisser-droit",
        r#"{ appui = [120.0, 167.0], bouton = "droit" }, { survol = [120.0, 180.0] }"#,
    );
    let partis = glisses(&journal);
    assert_eq!(partis.len(), 1, "journal :\n{journal}");
    assert!(
        partis[0].contains(r#"glisser-droit\\notes.txt"]"#),
        "{}",
        partis[0]
    );
    let clic = essai.apres(
        "clic-notes-droit",
        r#"{ clic = [120.0, 167.0] }, { survol = [-1.0, -1.0] }"#,
    );
    assert!(
        image.sous_l_adresse() == clic.sous_l_adresse(),
        "un menu s'est ouvert, ou une ligne reste enfoncée"
    );
    let appui = essai.apres(
        "appui-droit",
        r#"{ choisir = "Photos" }, { appui = [120.0, 167.0], bouton = "droit" }"#,
    );
    let choisie = essai.apres(
        "notes-choisie-survolee",
        r#"{ choisir = "notes.txt" }, { survol = [120.0, 167.0] }"#,
    );
    assert!(
        appui.sous_l_adresse() == choisie.sous_l_adresse(),
        "l'appui du bouton droit n'a pas choisi notes.txt seule, ou a ouvert quelque chose"
    );
}

#[test]
fn un_nom_refuse_ne_laisse_partir_aucun_glisser() {
    // Photos en renommage, « NOTES.TXT » saisi (déjà pris) : l'appui sur notes.txt est refusé
    // (R150), et le glisser qui suit aussi : rien ne part, la bulle reste et le champ garde le
    // clavier, comme après l'appui seul.
    const APPUI: &str = r#"{ choisir = "Photos" }, { touche = "F2" }, { saisie = "NOTES.TXT" },
                           { appui = [120.0, 167.0] }"#;
    let essai = Essai::nouveau();
    let scenario = essai.scenario(
        "glisser-refuse",
        &format!("{PHOTOS_ET_NOTES}gestes = [{APPUI}, {{ survol = [120.0, 175.0] }}]"),
    );
    let rendu = essai.rendre(&scenario, "glisser-refuse.png", &[]);
    rendu.reussi();
    assert!(
        glisses(&rendu.journal).is_empty(),
        "journal :\n{}",
        rendu.journal
    );
    let appui = essai.apres("appui-refuse", APPUI);
    assert!(
        Image::lire(&rendu.image).sous_l_adresse() == appui.sous_l_adresse(),
        "le glisser refusé a changé la liste ou pris le clavier au champ"
    );
}

#[test]
fn le_seuil_du_glisser_suit_l_echelle() {
    // Le seuil se pose à la composition, puis se recalcule quand l'échelle change (ici, celle
    // du rendu, posée après la composition ; en vrai, la fenêtre passée sur un autre écran).
    let essai = Essai::nouveau();
    let scenario = essai.scenario("seuil", PHOTOS_ET_NOTES);
    let rendu = essai.rendre(&scenario, "seuil.png", &["--echelle", "1.5"]);
    rendu.reussi();
    for echelle in ["1,00", "1,50"] {
        assert!(
            rendu.journal.contains(&format!(
                "Seuil du glisser : 4,00 px logiques à l'échelle {echelle}"
            )),
            "journal :\n{}",
            rendu.journal
        );
    }
}
