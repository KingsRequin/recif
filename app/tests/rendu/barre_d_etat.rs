//! La barre d'état : les avis, abrégés au milieu du nom cité (R167), et la ligne d'une opération.
//! Ce qui cède quand la largeur change est dans `largeurs`, ce qu'il y mesure dans `mesures`.

use super::*;

mod balayage;
mod garde;
mod largeurs;
mod mesures;

/// La fin de l'avis d'un renommage abandonné, qui cite le nom (R167).
const FIN_DE_L_AVIS: &str = " a changé pendant le renommage : rien n'a été renommé.";

/// Le geste qui donne à la fenêtre `largeur` × `hauteur`, la barre latérale dépliée : la carte
/// fait toujours la fenêtre moins 228 px, et descend jusqu'à 412 px (à 640 px).
fn taille(largeur: u32, hauteur: u32) -> String {
    let deplier = if largeur < 1400 {
        format!(", {DEPLIER}")
    } else {
        String::new()
    };
    format!("{{ taille = [{largeur}.0, {hauteur}.0] }}{deplier}")
}

/// Les gestes d'une fenêtre de `largeur` × 400, `notes.txt` choisi, qui montre `avis`.
fn avis_a(largeur: u32, avis: &str) -> String {
    format!(
        r#"{}, {{ choisir = "notes.txt" }}, {{ avis = "{avis}" }}"#,
        taille(largeur, 400)
    )
}

#[test]
fn un_long_nom_s_abrege_au_milieu_et_la_fin_de_l_avis_reste_entiere() {
    // Sur une ligne (1280 px), l'avis d'un nom trop long pour la place finit au même pixel que
    // celui d'un nom court, entier : à droite du nom, la barre est la même (R167).
    let essai = Essai::nouveau();
    let long = essai.apres(
        "long",
        &avis_a(1280, &format!("{}{FIN_DE_L_AVIS}", cite(NOM_LONG))),
    );
    let court = essai.apres(
        "court",
        &avis_a(1280, &format!("{}{FIN_DE_L_AVIS}", cite("notes.txt"))),
    );
    assert!(
        long.barre_depuis(704) == court.barre_depuis(704),
        "la fin de l'avis est coupée, ou a bougé"
    );
    // Le nom montre ce qui tient : plus que sa fin seule.
    let au_plus_court = essai.apres(
        "au-plus-court",
        &avis_a(1280, &format!("« …nitive.docx »{FIN_DE_L_AVIS}")),
    );
    assert!(
        long.barre_d_etat() != au_plus_court.barre_d_etat(),
        "le nom est réduit à sa fin alors que la place suffit"
    );
    // Un nom qui tient se montre entier, comme un texte qui ne cite rien (la forme entière peut
    // être plus étroite que des abrégés : « … » est plus large que « xt »).
    let plat = essai.apres(
        "plat",
        &avis_a(1280, &format!("« notes.txt »{FIN_DE_L_AVIS}")),
    );
    assert!(
        court.barre_d_etat() == plat.barre_d_etat(),
        "un nom qui tient est abrégé"
    );
}

#[test]
fn dans_la_fenetre_etroite_l_avis_passe_sur_deux_lignes_et_n_abrege_que_le_nom() {
    // À 640 px, l'avis prend les deux lignes de l'état, coupées entre deux mots : le nom s'y
    // abrège au milieu, et la fin de l'avis se lit. La forme attendue est celle des rendus de
    // R167 (à revoir si la police ou la barre changent).
    let essai = Essai::nouveau();
    let long = essai.apres(
        "long",
        &avis_a(640, &format!("{}{FIN_DE_L_AVIS}", cite(NOM_LONG))),
    );
    let attendu = essai.apres(
        "attendu",
        &avis_a(
            640,
            &format!(
                "« Rapport annuel de la directi…nitive.docx »\
                 {FIN_DE_L_AVIS}"
            ),
        ),
    );
    assert!(
        long.barre_d_etat() == attendu.barre_d_etat(),
        "l'avis n'est pas à sa forme attendue"
    );
    // Le même texte, sans nom cité, ne s'abrège pas : coupé à sa fin.
    let plat = essai.apres(
        "plat",
        &avis_a(640, &format!("« {NOM_LONG} »{FIN_DE_L_AVIS}")),
    );
    assert!(
        long.barre_d_etat() != plat.barre_d_etat(),
        "le nom n'est pas abrégé"
    );
}

#[test]
fn un_avis_abrege_se_lit_entier_au_survol() {
    // Le pointeur sur l'avis, 600 ms : abrégé, il paraît entier dans une infobulle au-dessus de
    // la barre ; entier, rien ne paraît (R167).
    let essai = Essai::nouveau();
    const SURVOL: &str = r#"{ survol = [700.0, 380.0] }, { attendre = 600 }"#;
    let au_dessus = |image: &Image| {
        image
            .bande(image.hauteur - 140, image.hauteur - 40)
            .to_vec()
    };
    for (nom, cite_ici, bulle) in [("long", NOM_LONG, true), ("court", "notes.txt", false)] {
        let gestes = avis_a(1280, &format!("{}{FIN_DE_L_AVIS}", cite(cite_ici)));
        let sans = essai.apres(nom, &gestes);
        let survole = essai.apres(&format!("{nom}-survol"), &format!("{gestes}, {SURVOL}"));
        assert_eq!(
            au_dessus(&survole) != au_dessus(&sans),
            bulle,
            "{nom} : infobulle attendue : {bulle}"
        );
    }
}

#[test]
fn un_avis_trop_long_meme_abrege_garde_son_debut() {
    // À 640 px, un avis trop long pour deux lignes, même son nom réduit à sa fin (un long message
    // de Windows), se coupe à sa fin : ses deux premières lignes se lisent, et ce qui vient
    // après n'y change rien (R167 ; centré, il en montrerait le milieu).
    let essai = Essai::nouveau();
    let message = "Le processus ne peut pas accéder au fichier car ce fichier est utilisé par un \
                   autre processus.";
    let avis = |suite: &str| {
        avis_a(
            640,
            &format!(
                "1 élément n'a pas pu être copié : {} : {message}{suite}",
                cite(NOM_LONG)
            ),
        )
    };
    let coupe = essai.apres("trop-long", &avis(""));
    let plus = essai.apres(
        "trop-long-encore",
        &avis(" Fermez le programme qui l'utilise, puis recommencez la copie."),
    );
    assert!(
        coupe.barre_d_etat() == plus.barre_d_etat(),
        "l'avis coupé ne montre pas son début"
    );
}

#[test]
fn la_barre_d_etat_suit_la_carte_quand_l_apercu_est_ouvert() {
    // 1920 × 500, l'aperçu ouvert à droite (535 px, R263 ; sous 450 px de haut, son média aurait
    // moins de 160 px et il se cacherait, R329) : la carte de la liste fait 1149 px, comme dans
    // une fenêtre de 1377 px aperçu fermé. Sa barre du bas, de 220 à 1369, est la même pixel
    // pour pixel : elle suit la carte, pas la fenêtre.
    let avis = format!("{}{FIN_DE_L_AVIS}", cite(NOM_LONG));
    let a = |largeur: u32| {
        format!(
            r#"{}, {{ choisir = "notes.txt" }}, {{ avis = "{avis}" }}"#,
            taille(largeur, 500)
        )
    };
    let ouvert = Essai::avec_apercu().apres("ouvert", &a(1920));
    let ferme = Essai::nouveau().apres("ferme", &a(1377));
    let barre = |image: &Image| image.zone(image.hauteur - 40, image.hauteur, 220, 1369);
    assert!(
        barre(&ouvert) == barre(&ferme),
        "la barre du bas ne suit pas la carte"
    );
}

#[test]
fn le_nom_de_l_operation_cede_avant_l_etat() {
    // À 1280 px, une opération qui cite un long nom l'abrège plutôt que de serrer l'état : celui-ci
    // est le même qu'avec un nom court. Avec de la place en trop, la ligne de l'opération ne
    // grandit pas : elle est la même à 1280 et 1300 px (R167).
    let essai = Essai::nouveau();
    let operation = |largeur: u32, nom: &str| {
        format!(
            r#"{}, {{ choisir = "notes.txt" }}, {{ operation = "Renommage de {}", genre = "copie", part = 0.45 }}"#,
            taille(largeur, 400),
            cite(nom)
        )
    };
    let long = essai.apres("op-long", &operation(1280, NOM_LONG));
    let court = essai.apres("op-court", &operation(1280, "notes.txt"));
    assert!(
        long.barre_depuis(884) == court.barre_depuis(884),
        "l'état a cédé avant le nom de l'opération"
    );
    assert!(
        long.barre_d_etat() != court.barre_d_etat(),
        "la ligne de l'opération ne montre pas le nom"
    );
    let large = essai.apres("op-court-large", &operation(1300, "notes.txt"));
    let ligne = |image: &Image| image.zone(image.hauteur - 40, image.hauteur, 470, 814);
    assert!(
        ligne(&court) == ligne(&large),
        "la ligne de l'opération grandit avec la place"
    );
    // Plus serrée (1266 px), même la forme la plus courte du nom ne tient plus : c'est elle qui
    // se coupe à sa fin, comme ce libellé écrit tel quel, et non le libellé entier (son nom
    // n'aurait pas raccourci). L'état reste entier
    // (`la_ligne_de_l_operation_cede_avant_l_etat_a_toute_largeur`).
    let serree = essai.apres("op-long-serree", &operation(1266, NOM_LONG));
    let plus_court = essai.apres(
        "op-plus-court-serree",
        &operation(1266, "x").replace(&cite("x"), "« …nitive.docx »"),
    );
    assert!(
        serree.barre_d_etat() == plus_court.barre_d_etat(),
        "serré, le libellé n'est pas sa forme la plus courte coupée à sa fin"
    );
    let entier = essai.apres(
        "op-entier-serree",
        &operation(1266, "x").replace(&cite("x"), &format!("« {NOM_LONG} »")),
    );
    assert!(
        serree.barre_d_etat() != entier.barre_d_etat(),
        "serré, le libellé est coupé à sa fin sans que son nom raccourcisse"
    );
}

#[test]
fn ctrl_z_pendant_une_operation_dit_pourquoi_il_attend() {
    const REFUS: &str = "Une opération est en cours : Ctrl+Z après sa fin.";
    const Z: &str = r#"{ touche = "z", ctrl = true }"#;
    const SUPPRIMER: &str = r#"{ choisir = "notes.txt" }, { touche = "Suppr" }"#;
    // La mise à la corbeille ne finit pas : le journal d'annulation est encore vide (R117, R960).
    let retenue = |gestes: &str| {
        let essai = Essai::nouveau();
        let contenu = format!("{PHOTOS_ET_NOTES}operations = \"retenues\"\ngestes = [{gestes}]");
        let rendu = essai.rendre(&essai.scenario("z", &contenu), "z.png", &[]);
        rendu.reussi();
        rendu.journal
    };
    let journal = retenue(&format!("{SUPPRIMER}, {Z}"));
    assert_eq!(operations(&journal).len(), 1, "{journal}");
    assert!(journal.contains(&format!("Avis : {REFUS}")), "{journal}");

    // Un second Ctrl+Z pendant que le premier annule n'attend pas son tour, même s'il reste à annuler.
    let photos = r#"{ choisir = "Photos" }, { touche = "Suppr" }"#;
    let vite = r#"{ touche = "z", ctrl = true, aussitot = true }"#;
    let (_, journal) = rendu_seul("z-deux", &format!("{SUPPRIMER}, {photos}, {Z}, {vite}"));
    assert_eq!(operations(&journal).len(), 3, "{journal}");
    // Rien en cours : Ctrl+Z sans rien à annuler se tait, comme avant.
    let (_, journal) = rendu_seul("z-vide", Z);
    assert!(!journal.contains("Avis :"), "{journal}");
}
