//! Un dossier, un programme et un raccourci dans l'aperçu (dessin F, R283, R285) : le pied
//! (les assistants, « Aller à la cible »), une seule lecture, et la grande icône à ses pixels.

use super::texte::{lancements, onglet};
use super::*;

/// Le pied du panneau à 1920 × 1030 : « Aller à la cible » d'un raccourci, « Claude Code » et « Codex »
/// d'un dossier.
const ALLER_A_LA_CIBLE: &str = "{ clic = [1542, 1002] }";
const CLAUDE_CODE: &str = "{ clic = [1670, 1002] }";
const CODEX: &str = "{ clic = [1810, 1002] }";

/// Rend `medias` (TOML, sans crochets) après `gestes`.
fn rendre_ceux_ci(medias: &str, gestes: &[&str]) -> (Image, String) {
    let essai = Essai::avec_apercu();
    let contenu = format!(
        "fichiers = [\"Photos/\", \"Photos/Sous/a.txt:5\", \"notes.txt:2048\"]\n\
         medias = [{medias}]\ngestes = [{}]",
        gestes.join(", ")
    );
    let scenario = essai.scenario_de("elements", (1920, 1030), &contenu);
    let rendu = essai.rendre(&scenario, "elements.png", &[]);
    rendu.reussi();
    assert!(alertes(&rendu.journal).is_empty(), "{}", rendu.journal);
    (Image::lire(&rendu.image), rendu.journal)
}

/// Le raccourci « a.lnk » vers `cible`, et le programme « Applis/Récif.exe ».
fn raccourci(cible: &str) -> String {
    format!(
        r#"{{ nom = "Applis/Récif.exe", source = "@recif" }}, {{ nom = "a.lnk", raccourci = "{cible}" }}"#
    )
}

/// Le fond de l'icône de Récif (`outils/icone`).
const TUILE: u32 = 0xE3E7EC;

const LNK: &str = r#"{ choisir = "a.lnk" }"#;

#[test]
fn aller_a_la_cible_montre_le_dossier_et_choisit() {
    let medias = raccourci("Applis/Récif.exe");
    let (image, journal) = rendre_ceux_ci(&medias, &[LNK, ALLER_A_LA_CIBLE]);
    assert!(onglet(&journal).ends_with(r"\Applis"), "{journal}");
    assert!(
        lancements(&journal).is_empty(),
        "rien ne se lance\n{journal}"
    );
    // Le programme est choisi : l'aperçu l'a lu.
    assert!(
        journal.contains("aperçu : programme « Récif.exe » lu"),
        "{journal}"
    );
    assert_ne!(image.pixel(700, 130), ECRAN_SOMBRE, "sa ligne est choisie");
}

#[test]
fn une_cible_absente_se_dit_sans_changer_de_dossier() {
    for cible in ["parti.exe", "Parti/outil.exe"] {
        let medias = raccourci(cible);
        let (avant, _) = rendre_ceux_ci(&medias, &[LNK]);
        let (apres, journal) = rendre_ceux_ci(&medias, &[LNK, ALLER_A_LA_CIBLE]);
        assert!(onglet(&journal).ends_with(r"\elements"), "{journal}");
        assert!(lancements(&journal).is_empty(), "{journal}");
        // La barre d'état porte l'avis, la liste n'a pas bougé.
        // Sans le pied du panneau, à la même hauteur, que le pointeur survole.
        let barre = |i: &Image| i.zone(984, 1020, 230, 1360);
        let liste = |i: &Image| i.zone(100, 300, 300, 1300);
        assert!(barre(&avant) != barre(&apres), "{cible} : aucun avis");
        assert!(
            liste(&avant) == liste(&apres),
            "{cible} : la liste a changé"
        );
    }
}

#[test]
fn une_cible_cachee_se_dit_dans_son_dossier() {
    let medias = |cache| {
        format!(
            r#"{{ nom = "Applis/a.exe", source = "@recif", cache = {cache} }}, {{ nom = "a.lnk", raccourci = "Applis/a.exe" }}, {{ nom = "Applis/b.txt", source = "@recif" }}"#
        )
    };
    let (_, journal) = rendre_ceux_ci(&medias(false), &[LNK, ALLER_A_LA_CIBLE]);
    assert!(!journal.contains("Avis :"), "{journal}");
    let (_, journal) = rendre_ceux_ci(&medias(true), &[LNK, ALLER_A_LA_CIBLE]);
    assert!(onglet(&journal).ends_with(r"\Applis"), "{journal}");
    let avis = journal.lines().find(|l| l.contains("Avis :"));
    let avis = avis.unwrap_or_else(|| panic!("aucun avis\n{journal}"));
    assert!(avis.contains("a.exe") && avis.contains("caché"), "{avis}");
}

#[test]
fn la_cible_d_un_raccourci_internet_s_ouvre_a_son_adresse() {
    let url = Path::new(env!("CARGO_MANIFEST_DIR")).join("../outils/rendus/medias/site.url");
    let medias = format!("{{ nom = \"a.url\", source = '{}' }}", url.display());
    let (_, journal) = rendre_ceux_ci(&medias, &[r#"{ choisir = "a.url" }"#, ALLER_A_LA_CIBLE]);
    let vus = lancements(&journal);
    assert_eq!(vus.len(), 1, "{journal}");
    assert!(vus[0].contains("https://slint.dev/"), "{journal}");
}

#[test]
fn chaque_assistant_s_ouvre_dans_le_dossier_montre() {
    for (bouton, nom) in [(CLAUDE_CODE, "ClaudeCode("), (CODEX, "Codex(")] {
        let (_, journal) = rendre_ceux_ci("", &[r#"{ choisir = "Photos" }"#, bouton]);
        let vus = lancements(&journal);
        assert_eq!(vus.len(), 1, "{journal}");
        assert!(
            vus[0].contains(nom) && vus[0].contains("Photos"),
            "{journal}"
        );
    }
}

#[test]
fn un_dossier_ne_se_parcourt_qu_une_fois() {
    let gestes = [
        r#"{ choisir = "Photos" }"#,
        "{ taille = [1500, 900] }",
        "{ taille = [1920, 1030] }",
    ];
    let (_, journal) = rendre_ceux_ci("", &gestes);
    for lue in [
        "aperçu : dossier « Photos » lu",
        "aperçu : taille du dossier « Photos » lue",
    ] {
        assert_eq!(journal.matches(lue).count(), 1, "{lue}\n{journal}");
    }
}

#[test]
fn la_grande_icone_a_les_memes_pixels_en_grand() {
    let choisir = r#"{ choisir = "Récif.exe" }"#;
    let medias = r#"{ nom = "Récif.exe", source = "@recif" }"#;
    let (panneau, _) = rendre_ceux_ci(medias, &[choisir]);
    let (en_grand, _) = rendre_ceux_ci(medias, &[choisir, r#"{ touche = "Espace" }"#]);
    // Le centre du média de la vue en grand (1792 × 974 à 64, 40).
    let vue = en_grand.zone(479, 575, 912, 1008);
    assert_eq!(
        en_grand.pixel(960, 487),
        TUILE,
        "l'icône, pas le pictogramme"
    );
    // Ses coins laissent voir le fond : la tuile seule se dessine.
    assert_eq!(en_grand.pixel(912, 479), en_grand.pixel(911, 478));
    // Dans le panneau, l'icône est centrée en largeur (507 px à 1391), sa hauteur suit les infos.
    let trouvee = (101..700).any(|y| panneau.zone(y, y + 96, 1596, 1692) == vue);
    assert!(trouvee, "l'icône de 96 px, sans agrandissement");
}

#[test]
fn version_de_recif_avec_ses_accents() {
    let fiche = recif_apercu::programme::fiche_programme(Path::new(env!("CARGO_BIN_EXE_recif")));
    let fiche = fiche.expect("Récif a une version");
    assert_eq!(fiche.produit.as_deref(), Some("Récif"));
    assert_eq!(fiche.editeur.as_deref(), Some("Récif"));
    assert_eq!(
        fiche.description.as_deref(),
        Some("Récif, explorateur de fichiers")
    );
    assert_eq!(fiche.version.as_deref(), Some(env!("CARGO_PKG_VERSION")));
}
