//! Le rendu lui-même : l'échelle, le thème, une image identique d'une fois à l'autre, ni fenêtre
//! ni état, le dossier d'essai retiré, un scénario illisible.

use super::*;

#[test]
fn rendu_a_l_echelle_1_puis_1_5() {
    let essai = Essai::nouveau();
    let scenario = essai.scenario("rendu-echelles", PHOTOS_ET_NOTES);
    for (echelle, nom, largeur, hauteur) in
        [("1", "a-100.png", 640, 400), ("1.5", "a-150.png", 960, 600)]
    {
        let rendu = essai.rendre(&scenario, nom, &["--echelle", echelle]);
        rendu.reussi();
        let image = Image::lire(&rendu.image);
        assert_eq!(
            (image.largeur, image.hauteur),
            (largeur, hauteur),
            "{echelle}"
        );
        // La bande de titre au-dessus de la barre latérale : seul le fond de la fenêtre s'y
        // voit (le bouton de la barre latérale commence à 12 px, barre-titre.slint).
        assert_eq!(
            image.pixel(1, 1),
            BOITIER_SOMBRE,
            "{echelle} : {:06X}",
            image.pixel(1, 1)
        );
    }
}

#[test]
fn rendu_clair() {
    let essai = Essai::nouveau();
    let scenario = essai.scenario("rendu-clair", PHOTOS_ET_NOTES);
    let rendu = essai.rendre(&scenario, "clair.png", &["--theme", "clair"]);
    rendu.reussi();
    let image = Image::lire(&rendu.image);
    assert_eq!((image.largeur, image.hauteur), (640, 400));
    assert_eq!(
        image.pixel(1, 1),
        BOITIER_CLAIR,
        "{:06X}",
        image.pixel(1, 1)
    );
}

#[test]
fn rendu_identique_d_une_fois_a_l_autre() {
    // Un fichier choisi : la barre d'état le dit, la ligne change de fond.
    let essai = Essai::nouveau();
    let scenario = essai.scenario(
        "rendu-identique",
        &format!("{PHOTOS_ET_NOTES}gestes = [{{ choisir = \"notes.txt\" }}]"),
    );
    let premier = essai.rendre(&scenario, "premier.png", &[]);
    premier.reussi();
    let second = essai.rendre(&scenario, "second.png", &[]);
    second.reussi();
    let (a, b) = (
        std::fs::read(&premier.image).unwrap(),
        std::fs::read(&second.image).unwrap(),
    );
    assert!(a == b, "les deux images diffèrent");
}

#[test]
fn rendu_sans_fenetre_ni_etat() {
    let essai = Essai::nouveau();
    let scenario = essai.scenario("rendu-sans-fenetre", PHOTOS_ET_NOTES);
    let rendu = essai.rendre(&scenario, "image.png", &[]);
    rendu.reussi();
    for absent in ["recif.log", "reglages.toml", "etat.json"] {
        assert!(
            !rendu.donnees.join(absent).exists(),
            "{absent} ne doit pas être écrit"
        );
    }
    assert!(
        rendu.journal.contains("0 fenêtre visible"),
        "{}",
        rendu.journal
    );
}

#[test]
fn dossier_d_essai_supprime_apres_le_rendu_reussi_ou_non() {
    let essai = Essai::nouveau();
    let reussi = essai.scenario("rendu-menage", PHOTOS_ET_NOTES);
    essai.rendre(&reussi, "reussi.png", &[]).reussi();
    // Le rendu a retiré son dossier d'essai et son verrou, puis son dossier `recif-rendu`, vide
    // (R248) : plus rien ne reste dans le dossier temporaire.
    assert!(!essai.recif_rendu().exists(), "dossier temporaire du rendu");

    // En erreur (un geste sur une ligne absente), le ménage se fait aussi.
    let echec = essai.scenario(
        "rendu-menage-echec",
        &format!("{PHOTOS_ET_NOTES}gestes = [{{ choisir = \"absent.txt\" }}]"),
    );
    let rendu = essai.rendre(&echec, "echec.png", &[]);
    let statut = rendu.sortie.expect("le rendu devait sortir seul");
    assert!(!statut.success(), "code {statut:?}");
    assert!(
        rendu
            .erreurs
            .contains("« absent.txt » n'est pas dans la liste"),
        "{}",
        rendu.erreurs
    );
    assert!(!essai.recif_rendu().exists(), "dossier temporaire du rendu");
    assert!(!rendu.journal.contains("non supprimé"), "{}", rendu.journal);
}

#[test]
fn scenario_illisible() {
    let essai = Essai::nouveau();
    let scenario = essai.scenario(
        "rendu-illisible",
        &format!("{PHOTOS_ET_NOTES}couleur = \"rouge\"\n"),
    );
    let rendu = essai.rendre(&scenario, "image.png", &[]);
    let statut = rendu.sortie.expect("le rendu devait sortir seul");
    assert!(!statut.success(), "code {statut:?}");
    assert!(!rendu.image.exists(), "aucune image");
    for (ou, texte) in [
        ("sortie d'erreur", &rendu.erreurs),
        ("journal", &rendu.journal),
    ] {
        assert!(
            texte.contains("Scénario illisible") && texte.contains("couleur"),
            "{ou} :\n{texte}"
        );
    }
}
