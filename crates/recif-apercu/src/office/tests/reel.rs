//! Les essais avec le vrai Office, à la main : `RECIF_ESSAI_REEL=1` et `RECIF_ESSAI_OFFICE`, un dossier de
//! documents fabriqués. Le parent n'est jamais montré ; Word, Excel ou PowerPoint ne doivent pas être ouverts.

use std::env;
use std::fs;
use std::path::PathBuf;

use recif_sys::essais::{ParentCache, jamais_au_premier_plan, pomper};
use recif_sys::fenetre_enfant::FenetreEnfant;

use super::*;

/// Bien plus que ce que Word met à finir.
const DEPART_DE_WORD: Duration = Duration::from_secs(12);

fn dossier() -> PathBuf {
    env::var_os("RECIF_ESSAI_OFFICE")
        .expect("RECIF_ESSAI_OFFICE : le dossier des documents d'essai")
        .into()
}

/// La prochaine nouvelle de l'hôte, la fenêtre servie en attendant, comme par la boucle de Récif.
pub fn attendre(recus: &Receiver<EvenementOffice>) -> (EvenementOffice, Duration) {
    let debut = Instant::now();
    while debut.elapsed() < GARDE_FOU {
        if let Ok(evenement) = recus.recv_timeout(Duration::from_millis(5)) {
            return (evenement, debut.elapsed());
        }
        pomper();
    }
    panic!("l'hôte ne répond pas");
}

pub fn finir(hote: HoteOffice, recus: &Receiver<EvenementOffice>, enfant: FenetreEnfant) {
    hote.liberer();
    let (evenement, duree) = attendre(recus);
    assert_eq!(evenement, EvenementOffice::Libere);
    println!("libéré en {duree:?}");
    let debut = Instant::now();
    drop(enfant);
    let duree = debut.elapsed();
    println!("fenêtre enfant détruite en {duree:?}");
    assert!(duree < Duration::from_millis(50));
    assert!(hote.finir(GARDE_FOU));
}

#[test]
#[ignore = "lance Word, Excel et PowerPoint : RECIF_ESSAI_REEL=1"]
fn essai_office_reel() {
    let parent = ParentCache::nouveau();
    let enfant = FenetreEnfant::creer(parent.hwnd(), 0x10_1113).unwrap();
    enfant.placer(0, 0, 300, 200);
    let (hote, recus) = hote(gestionnaire_de);
    for nom in [
        "compte rendu.docx",
        "second.docx",
        "budget.xlsx",
        "presentation.pptx",
        "compte rendu.docx",
    ] {
        hote.montrer(&dossier().join(nom), enfant.hwnd(), PLACE, TEINTES);
        let (evenement, duree) = attendre(&recus);
        println!("{nom} : {evenement:?} en {duree:?}");
        assert!(matches!(
            evenement,
            EvenementOffice::Montre | EvenementOffice::Aucun
        ));
        jamais_au_premier_plan(nom);
        hote.deplacer((0, 0, 200, 150));
        hote.retirer();
        let (evenement, duree) = attendre(&recus);
        println!("retiré en {duree:?}");
        assert_eq!(evenement, EvenementOffice::Retire);
    }
    // Libéré, puis demandé aussitôt : le Word qui s'en va ne sert pas le suivant.
    hote.liberer();
    hote.montrer(
        &dossier().join("second.docx"),
        enfant.hwnd(),
        PLACE,
        TEINTES,
    );
    assert_eq!(attendre(&recus).0, EvenementOffice::Libere);
    let (evenement, duree) = attendre(&recus);
    println!("après une libération : {evenement:?} en {duree:?}");
    assert_eq!(evenement, EvenementOffice::Montre);
    finir(hote, &recus, enfant);
}

/// Excel demande le mot de passe dans une vraie fenêtre : la garde la referme, et le document suivant se
/// montre. La fenêtre se voit quelques secondes à l'écran.
#[test]
#[ignore = "montre une boîte d'Excel quelques secondes : RECIF_ESSAI_REEL=1"]
fn essai_d_un_gestionnaire_coince() {
    let parent = ParentCache::nouveau();
    let enfant = FenetreEnfant::creer(parent.hwnd(), 0x10_1113).unwrap();
    enfant.placer(0, 0, 300, 200);
    let (hote, recus) = hote(gestionnaire_de);
    hote.montrer(
        &dossier().join("protege.xlsx"),
        enfant.hwnd(),
        PLACE,
        TEINTES,
    );
    // Qu'il soit vraiment coincé avant que le suivant n'arrive.
    let debut = Instant::now();
    while debut.elapsed() < Duration::from_secs(2) {
        pomper();
    }
    hote.montrer(
        &dossier().join("budget.xlsx"),
        enfant.hwnd(),
        PLACE,
        TEINTES,
    );
    for attendu in [EvenementOffice::Echec, EvenementOffice::Montre] {
        let (evenement, duree) = attendre(&recus);
        println!("{evenement:?} en {duree:?}");
        assert_eq!(evenement, attendu);
    }
    finir(hote, &recus, enfant);
}

pub fn enfant_de(parent: &ParentCache) -> FenetreEnfant {
    let enfant = FenetreEnfant::creer(parent.hwnd(), 0x10_1113).unwrap();
    enfant.placer(0, 0, 300, 200);
    enfant
}

/// Word arrêté sous un document montré : il l'apprend, et se montre de nouveau.
#[test]
#[ignore = "lance Word : RECIF_ESSAI_REEL=1"]
fn essai_un_document_perdu_se_remontre() {
    let parent = ParentCache::nouveau();
    let enfant = enfant_de(&parent);
    let (hote, recus) = hote(gestionnaire_de);
    let docx = dossier().join("compte rendu.docx");
    hote.montrer(&docx, enfant.hwnd(), PLACE, TEINTES);
    assert_eq!(attendre(&recus).0, EvenementOffice::Montre);
    serveurs::arreter("winword.exe");
    assert_eq!(attendre(&recus).0, EvenementOffice::Perdu);
    hote.montrer(&docx, enfant.hwnd(), PLACE, TEINTES);
    let (evenement, duree) = attendre(&recus);
    println!("de nouveau {evenement:?} en {duree:?}");
    assert_eq!(evenement, EvenementOffice::Montre);
    finir(hote, &recus, enfant);
}

/// Un document s'ouvre par Récif : Word n'est congédié que 30 s plus tard, même l'hôte parti.
#[test]
#[ignore = "lance Word, et dure 40 s : RECIF_ESSAI_REEL=1"]
fn essai_un_conge_remis_se_fait_plus_tard() {
    let parent = ParentCache::nouveau();
    let enfant = enfant_de(&parent);
    let (hote, recus) = hote(gestionnaire_de);
    let docx = dossier().join("compte rendu.docx");
    hote.montrer(&docx, enfant.hwnd(), PLACE, TEINTES);
    assert_eq!(attendre(&recus).0, EvenementOffice::Montre);
    un_fichier_s_ouvre(&docx);
    let debut = Instant::now();
    finir(hote, &recus, enfant);
    while serveurs::vit("winword.exe") {
        assert!(debut.elapsed() < GARDE_FOU * 2, "Word reste");
        thread::sleep(Duration::from_millis(50));
    }
    println!("Word parti {:?} après l'ouverture", debut.elapsed());
    assert!(debut.elapsed() >= gestes::REPIT);
}

/// Chaque fichier du dossier `faux`, abîmé ou d'un autre format que son nom, donné tout droit à Office :
/// lâché, il ne laisse aucun Word derrière lui, visible ou non.
#[test]
#[ignore = "lance Word, qui peut se montrer un instant : RECIF_ESSAI_REEL=1"]
fn essai_un_faux_document_ne_laisse_pas_word_ouvert() {
    let parent = ParentCache::nouveau();
    let enfant = enfant_de(&parent);
    let (hote, recus) = hote(gestionnaire_de);
    let mut fichiers: Vec<_> = fs::read_dir(dossier().join("faux"))
        .expect("le dossier `faux`")
        .map(|f| f.unwrap().path())
        .collect();
    fichiers.sort();
    let mut restes = Vec::new();
    for fichier in &fichiers {
        let nom = fichier.file_name().unwrap().to_string_lossy();
        hote.montrer(fichier, enfant.hwnd(), PLACE, TEINTES);
        let (evenement, duree) = attendre(&recus);
        println!("{nom} : {evenement:?} en {duree:?}");
        hote.liberer();
        assert_eq!(attendre(&recus).0, EvenementOffice::Libere);
        let debut = Instant::now();
        while serveurs::vit("winword.exe") && debut.elapsed() < DEPART_DE_WORD {
            thread::sleep(Duration::from_millis(50));
        }
        println!("    {:?} après", debut.elapsed());
        if serveurs::vit("winword.exe") {
            restes.push(nom.into_owned());
        }
    }
    finir(hote, &recus, enfant);
    assert!(restes.is_empty(), "Word est resté : {restes:?}");
}
