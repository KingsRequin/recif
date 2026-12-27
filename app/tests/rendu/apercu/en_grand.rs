//! La vue en grand (R286, R292, dessin B) : Espace l'ouvre, les flèches passent au fichier voisin,
//! Échap en revient ; une lecture par vue, le zoom, un GIF qui bouge, et rien derrière elle.

use super::*;

const TAILLE: (u32, u32) = (1280, 800);
/// Le média de la vue à cette taille : la grille 56 | 1fr | 56, la marge 0 8 16, sous la tête.
const MEDIA: (u32, u32, u32, u32) = (64, 1280 - 64, 40, 800 - 16);
const TEXTE_SOMBRE: u32 = 0xE1E5EA;

const ESPACE: &str = r#", { touche = "Espace" }"#;
const ECHAP: &str = r#", { touche = "Echap" }"#;
const ENTREE: &str = r#", { touche = "Entree" }"#;
const DROITE: &str = r#", { touche = "Droite" }"#;

/// Le dossier montré : `Captures/`, puis `notes.txt`, `photo.jpg` et `portrait.jpg`.
const PHOTOS: [(&str, &str); 2] = [("photo.jpg", "photo.jpg"), ("portrait.jpg", "portrait.jpg")];

/// Rend à [`TAILLE`] le dossier des photos, `choisi` choisi, puis `gestes`, dans un essai à lui :
/// le journal ne porte que ce rendu.
fn rendre(essai: &Essai, choisi: &str, gestes: &str) -> (Image, String) {
    let gestes = format!("{{ choisir = \"{choisi}\" }}{gestes}");
    let rendu = rendre_les_medias(essai, "en-grand", TAILLE, &PHOTOS, &gestes);
    assert!(alertes(&rendu.journal).is_empty(), "{}", rendu.journal);
    (Image::lire(&rendu.image), rendu.journal)
}

fn rendu(choisi: &str, gestes: &str) -> (Image, String) {
    rendre(&Essai::avec_apercu(), choisi, gestes)
}

fn lectures(journal: &str, nom: &str) -> usize {
    journal
        .matches(&format!("aperçu : image « {nom} » lue en "))
        .count()
}

/// Combien de fois `nom` s'est ouvert avec son appli (le fictif le note).
fn ouverts(journal: &str, nom: &str) -> usize {
    journal
        .lines()
        .filter(|l| l.contains("Lancement fictif") && l.contains(nom))
        .count()
}

/// Vrai si `image` montre la vue en grand : sa tête sur toute la largeur, jusqu'au trait.
fn montre_la_vue(image: &Image) -> bool {
    (0..image.largeur).all(|x| {
        image.pixel(x, 2) == BOITIER_SOMBRE
            && image.pixel(x, 39) == TRAIT_SOMBRE
            && image.pixel(x, image.hauteur - 4) == ECRAN_SOMBRE
    })
}

/// Le rectangle dessiné dans [`MEDIA`] : gauche, droite, haut et bas, bords compris.
fn dessine(image: &Image) -> (u32, u32, u32, u32) {
    let (gauche, droite, haut, bas) = MEDIA;
    let colonne = |x: u32| (haut..bas).any(|y| image.pixel(x, y) != ECRAN_SOMBRE);
    let ligne = |y: u32| (gauche..droite).any(|x| image.pixel(x, y) != ECRAN_SOMBRE);
    (
        (gauche..droite).find(|&x| colonne(x)).unwrap(),
        (gauche..droite).rfind(|&x| colonne(x)).unwrap(),
        (haut..bas).find(|&y| ligne(y)).unwrap(),
        (haut..bas).rfind(|&y| ligne(y)).unwrap(),
    )
}

#[test]
fn espace_ouvre_la_vue_en_grand() {
    let (image, journal) = rendu("photo.jpg", ESPACE);
    assert!(montre_la_vue(&image), "la tête de la vue");
    // La photo, 1200 × 800, ajustée au média de 1152 × 744 : 1116 × 744, centrée.
    let (gauche, droite, haut, bas) = dessine(&image);
    assert_eq!((haut, bas), (40, 783), "toute la hauteur");
    assert!(
        gauche.abs_diff(82) <= 1 && droite.abs_diff(1197) <= 1,
        "de {gauche} à {droite}"
    );
    // À côté d'elle, la liste et la barre latérale ne se voient plus : l'écran, et les flèches à
    // mi-hauteur.
    for x in (0..80).chain(1200..1280) {
        for y in (41..380).chain(440..784) {
            assert_eq!(image.pixel(x, y), ECRAN_SOMBRE, "({x}, {y})");
        }
    }
    for x in [20..52, 1228..1260] {
        assert!(
            x.clone().any(|x| image.pixel(x, 412) != ECRAN_SOMBRE),
            "la flèche en {x:?}"
        );
    }
    // Lue une fois pour le panneau, une fois pour la vue.
    assert_eq!(lectures(&journal, "photo.jpg"), 2, "{journal}");
}

#[test]
fn echap_revient_au_panneau_avec_une_relecture() {
    let essai = Essai::avec_apercu();
    let (sans, _) = rendre(&essai, "photo.jpg", "");
    let essai_ouvert = Essai::avec_apercu();
    let (retour, journal) = rendre(&essai_ouvert, "photo.jpg", &format!("{ESPACE}{ECHAP}"));
    assert_eq!(lectures(&journal, "photo.jpg"), 3, "{journal}");
    // Tout est comme avant, sauf l'emplacement, qui dit le dossier de chaque essai : la barre de
    // titre, la liste (sans anneau du clavier) et le média.
    assert!(
        sans.zone(0, 40, 600, 1280) == retour.zone(0, 40, 600, 1280),
        "la barre de titre"
    );
    assert!(
        sans.zone(90, 500, 0, 1280) == retour.zone(90, 500, 0, 1280),
        "la liste et le média"
    );
}

#[test]
fn fleche_droite_passe_au_voisin_et_echap_revient() {
    // Le même essai et le même scénario : le même emplacement dans les infos.
    let essai = Essai::avec_apercu();
    let (revenu, journal) = rendre(&essai, "photo.jpg", &format!("{ESPACE}{DROITE}{ECHAP}"));
    assert_eq!(lectures(&journal, "photo.jpg"), 2, "{journal}");
    assert_eq!(
        lectures(&journal, "portrait.jpg"),
        2,
        "le voisin : une fois en grand, une fois au retour\n{journal}"
    );
    let (direct, _) = rendre(&essai, "portrait.jpg", "");
    assert!(
        revenu.pixels == direct.pixels,
        "au retour, le voisin est choisi dans la liste et montré par le panneau"
    );
    // Le clavier est à la liste : Haut y remonte d'une ligne, avec l'anneau du clavier.
    let haut = r#", { touche = "Haut" }"#;
    let (revenu, _) = rendre(
        &essai,
        "photo.jpg",
        &format!("{ESPACE}{DROITE}{ECHAP}{haut}"),
    );
    let (direct, _) = rendre(&essai, "portrait.jpg", haut);
    assert!(revenu.pixels == direct.pixels, "la liste a le clavier");
}

#[test]
fn les_fleches_sautent_les_dossiers_et_bouclent() {
    // Après le dernier fichier vient le premier, « notes.txt », pas le dossier « Captures ».
    let essai = Essai::avec_apercu();
    let (boucle, _) = rendre(&essai, "portrait.jpg", &format!("{ESPACE}{DROITE}{ECHAP}"));
    let (direct, _) = rendre(&essai, "notes.txt", "");
    assert!(boucle.pixels == direct.pixels, "→ après le dernier");
    let gauche = r#", { touche = "Gauche" }"#;
    let (boucle, _) = rendre(&essai, "notes.txt", &format!("{ESPACE}{gauche}{ECHAP}"));
    let (direct, _) = rendre(&essai, "portrait.jpg", "");
    assert!(boucle.pixels == direct.pixels, "← avant le premier");
    // Les boutons font de même.
    let (clic, _) = rendre(
        &essai,
        "photo.jpg",
        &format!("{ESPACE}, {{ clic = [1244.0, 412.0] }}, {{ clic = [1256.0, 20.0] }}"),
    );
    assert!(
        clic.zone(90, 700, 240, 900) == direct.zone(90, 700, 240, 900),
        "[›] puis la croix"
    );
}

#[test]
fn espace_sur_un_dossier_ne_fait_rien() {
    let essai = Essai::avec_apercu();
    let (sans, _) = rendre(&essai, "Captures", "");
    let (avec, _) = rendre(&essai, "Captures", ESPACE);
    assert!(sans.pixels == avec.pixels);
}

#[test]
fn espace_ouvre_en_grand_meme_apercu_ferme() {
    let ouvert = rendu("photo.jpg", ESPACE).0;
    let (ferme, journal) = rendu("photo.jpg", &format!(", {ALT_P}{ESPACE}"));
    assert!(montre_la_vue(&ferme));
    assert!(ouvert.pixels == ferme.pixels);
    assert_eq!(lectures(&journal, "photo.jpg"), 2, "{journal}");
    // Fermée, l'aperçu fermé ne relit rien.
    let (_, journal) = rendu("photo.jpg", &format!(", {ALT_P}{ESPACE}{ECHAP}"));
    assert_eq!(lectures(&journal, "photo.jpg"), 2, "{journal}");
}

#[test]
fn espace_tenu_ouvre_la_vue_et_la_laisse_ouverte() {
    let (image, _) = rendu("photo.jpg", r#", { touche = "Espace", repetitions = 3 }"#);
    assert!(montre_la_vue(&image));
    let (image, _) = rendu("photo.jpg", &format!("{ESPACE}{ESPACE}"));
    assert!(!montre_la_vue(&image), "Espace la referme");
}

#[test]
fn seul_fichier_sans_fleches() {
    let essai = Essai::avec_apercu();
    let scenario = essai.scenario_de(
        "seul",
        TAILLE,
        &format!(
            "fichiers = [\"Captures/\", \"x.bin:1234\"]\n\
             gestes = [{{ choisir = \"x.bin\" }}{ESPACE}]"
        ),
    );
    let image = essai.image(&scenario, "seul.png");
    assert!(montre_la_vue(&image));
    for x in (20..52).chain(1228..1260) {
        assert_eq!(image.pixel(x, 412), ECRAN_SOMBRE, "aucune flèche en {x}");
    }
}

#[test]
fn le_zoom_marche_en_grand() {
    let (image, journal) = rendu(
        "photo.jpg",
        &format!("{ESPACE}, {{ molette = [640.0, 412.0, 360.0] }}"),
    );
    assert!(
        journal.contains("aperçu : région de l'image « photo.jpg » lue en "),
        "{journal}"
    );
    assert_eq!(dessine(&image), (64, 1215, 40, 783), "tout le média");
    // La pastille, à 12 px du coin bas droit du média.
    let (_, droite, _, bas) = MEDIA;
    assert_eq!(image.pixel(droite - 13, bas - 21), TRAIT_NET_SOMBRE);
    assert_eq!(image.pixel(droite - 18, bas - 21), BOITIER_SOMBRE);
    // Échap et une autre ouverture : à l'ajusté.
    let (rouverte, _) = rendu(
        "photo.jpg",
        &format!("{ESPACE}, {{ molette = [640.0, 412.0, 360.0] }}{ECHAP}{ESPACE}"),
    );
    assert!(rouverte.zone(40, 800, 0, 1280) == rendu("photo.jpg", ESPACE).0.zone(40, 800, 0, 1280));
}

#[test]
fn rien_ne_se_fait_derriere_la_vue() {
    // Un clic, la molette, une touche de la liste, un dépôt sur une ligne qu'elle cache : au
    // retour, tout est comme avant.
    let essai = Essai::avec_apercu();
    let (sans, _) = rendre(&essai, "photo.jpg", "");
    let (avec, journal) = rendre(
        &essai,
        "photo.jpg",
        &format!(
            "{ESPACE}, {{ clic = [400.0, 200.0] }}, {{ molette = [400.0, 200.0, -120.0] }}, \
             {{ touche = \"Suppr\" }}, {{ touche = \"Bas\" }}, {{ touche = \"w\", ctrl = true }}, \
             {{ depot = [400.0, 145.0] }}, {{ attendre = 300 }}{ECHAP}, {{ survol = [2.0, 60.0] }}"
        ),
    );
    assert!(operations(&journal).is_empty(), "{journal}");
    assert!(sans.pixels == avec.pixels);
}

#[test]
fn la_vue_garde_le_clavier_au_retour_sur_la_fenetre() {
    let (image, journal) = rendu(
        "photo.jpg",
        &format!("{ESPACE}, {{ active = false }}, {{ active = true }}{DROITE}"),
    );
    assert!(montre_la_vue(&image));
    assert_eq!(lectures(&journal, "portrait.jpg"), 1, "{journal}");
}

#[test]
fn la_vue_se_ferme_quand_son_fichier_disparait() {
    let (image, _) = rendu(
        "photo.jpg",
        &format!("{ESPACE}, {{ disparait = \"photo.jpg\" }}"),
    );
    assert!(!montre_la_vue(&image));
}

#[test]
fn la_tete_deplace_la_fenetre_sauf_la_croix() {
    let zones = |gestes: &str| {
        let journal = rendu("photo.jpg", gestes).1;
        let derniere = journal
            .lines()
            .rev()
            .find_map(|l| l.split_once("zones du titre : ").map(|(_, z)| z.to_owned()));
        derniere.unwrap_or_else(|| panic!("aucune annonce :\n{journal}"))
    };
    assert_eq!(zones(ESPACE), "agrandir 0..0, actives 1240..1272");
    assert_eq!(
        zones(&format!("{ESPACE}{ECHAP}")),
        zones(""),
        "au retour, celles de la barre de titre"
    );
}

#[test]
fn le_nom_et_l_aide_dans_la_tete() {
    let (image, _) = rendu("photo.jpg", ESPACE);
    let claire = |x: u32| (8..34).any(|y| image.pixel(x, y) != BOITIER_SOMBRE);
    assert!((16..32).any(claire), "le pictogramme");
    assert!(
        (44..130).any(|x| (8..34).any(|y| image.pixel(x, y) == TEXTE_SOMBRE)),
        "le nom, en texte"
    );
    // L'aide finit 12 px avant la croix.
    let fin = (900..1238).rfind(|&x| claire(x)).unwrap();
    assert!((1220..=1228).contains(&fin), "l'aide finit en {fin}");
}

#[test]
fn gif_en_grand_bouge_panneau_ferme() {
    let rendu = |gestes: &str| {
        let essai = Essai::avec_apercu();
        let rendu = rendre_le_media(
            &essai,
            "gif-en-grand",
            TAILLE,
            ("bille.gif", "anime.gif"),
            &format!(", {ALT_P}{ESPACE}{gestes}"),
        );
        Image::lire(&rendu.image)
    };
    let [debut, plus_tard, un_tour] =
        ["", ", { attendre = 80 }", ", { attendre = 960 }"].map(rendu);
    // 160 × 120, à sa taille, au milieu.
    assert_eq!(dessine(&debut), (560, 719, 352, 471));
    assert!(debut.pixels != plus_tard.pixels, "80 ms : l'image suivante");
    assert!(debut.pixels == un_tour.pixels, "un tour : la même");
}

#[test]
fn gif_qui_bouge_dans_le_panneau_bouge_en_grand() {
    // 800 × 600 en 100 images : 11 Mio dans le panneau (326 × 245), 183 Mio à sa taille, au-delà
    // du budget de 128. En grand, au fil de l'eau, à sa taille et sans pastille.
    let essai = Essai::avec_apercu();
    let gif = animation::gif_qui_clignote(essai.dossier.path(), (800, 600), 100);
    let rendu = rendre_le_media(
        &essai,
        "gif-lourd-en-grand",
        TAILLE,
        ("grand.gif", &gif.display().to_string()),
        ESPACE,
    );
    let image = Image::lire(&rendu.image);
    let (gauche, droite, haut, bas) = dessine(&image);
    assert_eq!((droite + 1 - gauche, bas + 1 - haut), (800, 600));
    assert_eq!(
        image.pixel(gauche + 10, haut + 10),
        0x2850DC,
        "sa deuxième image"
    );
    assert!((gauche + droite + 1).abs_diff(1280) <= 2, "centré");
    assert_eq!(
        image.pixel(MEDIA.0 + 17, MEDIA.3 - 21),
        ECRAN_SOMBRE,
        "« trop lourde » ne se dit pas"
    );
}

#[test]
fn svg_remplit_la_vue_et_se_redessine_au_zoom() {
    let rendu = |gestes: &str| {
        let essai = Essai::avec_apercu();
        let rendu = rendre_le_media(
            &essai,
            "svg-en-grand",
            TAILLE,
            ("logo.svg", "logo.svg"),
            &format!("{ESPACE}{gestes}"),
        );
        (Image::lire(&rendu.image), rendu.journal)
    };
    let (_, journal) = rendu("");
    let lu = "aperçu : dessin vectoriel « logo.svg » lu en ";
    assert_eq!(journal.matches(lu).count(), 2, "{journal}");
    assert!(!journal.contains("région du dessin"), "{journal}");
    let (zoome, journal) = rendu(
        ", { molette = [640.0, 412.0, 360.0] }, { appui = [640.0, 412.0] }, { survol = [500.0, 412.0] }",
    );
    assert!(
        journal.contains("aperçu : région du dessin « logo.svg » lue en "),
        "{journal}"
    );
    assert!(montre_la_vue(&zoome));
}

#[test]
fn un_element_colle_qui_arrive_ne_change_pas_la_vue() {
    let colle = r#", { presse_papiers = ["Captures/arrivee.jpg"] }, { touche = "v", ctrl = true }"#;
    let arrive = r#", { apparait = "arrivee.jpg" }"#;
    // Sans la vue, l'élément collé est choisi à son arrivée : la barre de titre et la liste
    // changent.
    let (_, journal) = rendu("photo.jpg", &format!("{colle}{arrive}{ESPACE}{ENTREE}"));
    assert!(ouverts(&journal, "arrivee.jpg") == 1, "{journal}");
    // Ouvrir la vue est un geste : l'utilisateur est passé à autre chose.
    let (image, journal) = rendu("photo.jpg", &format!("{colle}{ESPACE}{arrive}{ENTREE}"));
    assert!(montre_la_vue(&image));
    assert_eq!(ouverts(&journal, "photo.jpg"), 1, "{journal}");
    assert_eq!(ouverts(&journal, "arrivee.jpg"), 0, "{journal}");
}

#[test]
fn entree_ouvre_le_fichier_et_laisse_la_vue() {
    let (image, journal) = rendu("photo.jpg", &format!("{ESPACE}{ENTREE}"));
    assert_eq!(ouverts(&journal, "photo.jpg"), 1, "{journal}");
    assert!(montre_la_vue(&image));
    let (_, journal) = rendu("photo.jpg", &format!("{ESPACE}{DROITE}{ENTREE}"));
    assert_eq!(ouverts(&journal, "portrait.jpg"), 1, "{journal}");
}

#[test]
fn les_boutons_de_la_souris_ne_naviguent_pas_en_grand() {
    // Un aller-retour dans « Captures » : le bouton Suivant y ramènerait.
    let aller_retour = format!(
        r#", {{ choisir = "Captures" }}{ENTREE}, {{ montre = "Captures" }}, {{ souris = "precedent" }}, {{ choisir = "photo.jpg" }}"#
    );
    let suivant = r#", { souris = "suivant" }"#;
    rendu(
        "photo.jpg",
        &format!(r#"{aller_retour}{suivant}, {{ montre = "Captures" }}"#),
    );
    let (image, journal) = rendu(
        "photo.jpg",
        &format!(r#"{aller_retour}{ESPACE}{suivant}, {{ souris = "precedent" }}{ENTREE}"#),
    );
    assert!(montre_la_vue(&image));
    assert_eq!(ouverts(&journal, "photo.jpg"), 1, "{journal}");
}

#[test]
fn la_vue_se_ferme_quand_la_fenetre_se_cache() {
    let (image, _) = rendu("photo.jpg", &format!("{ESPACE}, {{ suspendre = true }}"));
    assert!(!montre_la_vue(&image));
}
