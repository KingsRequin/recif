//! Un document Office dans l'aperçu (R279) : ce que son gestionnaire recevrait, et ce qui se voit
//! sans lui. Office n'est pas là (R297), et le document n'a que l'en-tête d'un vrai : Windows n'en fait pas
//! de vignette.

use super::*;

/// Rend, à 1920 × 1030, « compte rendu.docx » choisi, puis `gestes`. Windows l'a marqué comme venu
/// d'Internet.
fn rendre_le_document(nom: &str, gestes: &str) -> (Image, String) {
    let essai = Essai::avec_apercu();
    let source = essai.dossier.path().join("telecharge.docx");
    let mut octets = b"PK\x03\x04".to_vec();
    octets.resize(18_432, 0);
    std::fs::write(&source, octets).unwrap();
    let marque = essai.dossier.path().join("telecharge.docx:Zone.Identifier");
    std::fs::write(marque, "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
    let rendu = rendre_le_media(
        &essai,
        nom,
        (1920, 1030),
        ("compte rendu.docx", source.to_str().unwrap()),
        &format!(", {{ attendre = 200 }}{gestes}"),
    );
    assert!(alertes(&rendu.journal).is_empty(), "{}", rendu.journal);
    (Image::lire(&rendu.image), rendu.journal)
}

/// Les ordres donnés au gestionnaire, tels que le journal les dit.
fn ordres(journal: &str) -> Vec<&str> {
    journal
        .lines()
        .filter_map(|l| l.split_once("rien ne se montre : "))
        .map(|(_, ordre)| ordre)
        .collect()
}

/// Les bandes dessinées dans le média.
fn dessine(image: &Image) -> Vec<(u32, u32)> {
    bandes(image, video::MEDIA, (110, 640))
}

#[test]
fn un_document_attend_son_gestionnaire_sous_son_pictogramme() {
    let (image, journal) = rendre_le_document("office", "");
    let ordres = ordres(&journal);
    assert_eq!(ordres.len(), 1, "{journal}");
    assert!(ordres[0].starts_with("Montrer {"), "{ordres:?}");
    assert!(ordres[0].contains("hwnd: None"), "{ordres:?}");
    // Le pictogramme seul, au milieu : jamais un vide, et rien d'écrit encore.
    let vues = dessine(&image);
    assert_eq!(vues.len(), 1, "{vues:?}");
}

#[test]
fn un_document_d_internet_refuse_dit_pourquoi() {
    let (image, journal) = rendre_le_document(
        "office-refuse",
        r#", { office = "echec" }, { attendre = 200 }"#,
    );
    assert_eq!(ordres(&journal).len(), 1, "il n'insiste pas : {journal}");
    let vues = dessine(&image);
    assert!(
        vues.len() > 1,
        "le pictogramme, et le nom dessous : {vues:?}"
    );
}

#[test]
fn quitter_le_document_le_retire() {
    let (_, journal) = rendre_le_document(
        "office-quitte",
        r#", { office = "montre" }, { choisir = "notes.txt" }, { attendre = 200 }"#,
    );
    let ordres = ordres(&journal);
    assert_eq!(ordres.len(), 2, "{journal}");
    assert_eq!(ordres[1], "Retirer");
}

#[test]
fn un_coup_a_vide_ne_fait_pas_defiler_le_document() {
    // Ctrl+molette : un coup d'aucune hauteur, puis le vrai (R886).
    let (_, journal) = rendre_le_document(
        "office-molette",
        r#", { office = "montre" }, { molette = [1640.0, 400.0, -60.0], ctrl = true }"#,
    );
    let ordres = ordres(&journal);
    let defilements = ordres.iter().filter(|o| o.starts_with("Defiler"));
    assert_eq!(defilements.count(), 1, "{ordres:?}");
}

/// Après `gestes`, le nombre d'opérations faites 900 ms plus tard, puis 100 ms encore après : le temps
/// qu'elles laissent aux aperçus.
fn faites(nom: &str, gestes: &str) -> [usize; 2] {
    const FAITE: &str = "Opération fictive, rien n'est fait : Corbeille";
    let gestes = format!("{gestes}, {{ attendre = 900 }}, {{ attendre = 100 }}");
    let (_, journal) = rendre_le_document(nom, &gestes);
    // Ce qui suit l'attente de 900 ms, et celle de 100.
    let (avant, apres) = journal.split_once("Attendu : 100 ms").expect("attendu");
    let retire = avant.find("rien ne se montre : Retirer").expect("retiré");
    if let Some(faite) = journal.find(FAITE) {
        assert!(retire < faite, "{journal}");
    }
    let avant = avant.matches(FAITE).count();
    [avant, avant + apres.matches(FAITE).count()]
}

const MONTRE: &str = r#", { office = "montre" }"#;
const SUPPR: &str = r#", { touche = "Suppr" }"#;
const RETIRE: &str = r#", { office = "retire" }"#;
/// Une seconde fenêtre montre le même document.
const DANS_L_AUTRE: &str = r#", { fenetre = "autre" }, { choisir = "compte rendu.docx" }, { attendre = 200 }, { office = "montre" }"#;

#[test]
fn une_suppression_part_des_que_le_document_est_lache() {
    assert_eq!(
        faites("office-lache", &format!("{MONTRE}{SUPPR}{RETIRE}")),
        [1, 1]
    );
}

#[test]
fn une_suppression_part_au_bout_d_une_seconde_sans_reponse() {
    assert_eq!(faites("office-muet", &format!("{MONTRE}{SUPPR}")), [0, 1]);
}

#[test]
fn une_suppression_attend_les_deux_fenetres() {
    let debut = format!("{MONTRE}{DANS_L_AUTRE}{SUPPR}{RETIRE}");
    assert_eq!(faites("office-une-sur-deux", &debut), [0, 1]);
    let fin = format!(r#"{debut}, {{ fenetre = "premiere" }}{RETIRE}"#);
    assert_eq!(faites("office-deux", &fin), [1, 1]);
}

#[test]
fn une_fenetre_fermee_ne_retient_plus_la_suppression() {
    // Celle qui la demande, son document pas encore lâché.
    let gestes = format!(
        r#"{MONTRE}{DANS_L_AUTRE}{SUPPR}, {{ fenetre = "premiere" }}{RETIRE}, {{ fenetre = "fermee" }}"#
    );
    assert_eq!(faites("office-fermee", &gestes), [1, 1]);
}

#[test]
fn le_document_revient_apres_l_operation() {
    let gestes = format!("{MONTRE}{SUPPR}{RETIRE}, {{ attendre = 300 }}, {{ attendre = 200 }}");
    let (_, journal) = rendre_le_document("office-revient", &gestes);
    let ordres = ordres(&journal);
    assert_eq!(ordres.len(), 3, "{journal}");
    assert!(ordres[2].starts_with("Montrer {"));
}
