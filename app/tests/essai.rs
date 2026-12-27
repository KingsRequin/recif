//! L'essai de défilement (`--essai-defilement`) sur un dossier qu'il ne peut pas mesurer : il
//! sort vite, avec un code non nul et une ligne au journal, au lieu d'attendre ou de tourner
//! sans fin, et avant d'ouvrir sa fenêtre (les tests tournent pendant que l'utilisateur
//! travaille : rien ne se montre ni ne prend le premier plan). Les données de l'essai vont dans
//! un dossier temporaire, et l'instance installée n'en sait rien (l'essai ne prend pas le
//! mutex). L'essai écrit son propre journal, `recif-essai.log`, et pas l'état.

use std::path::Path;
use std::process::{Command, ExitStatus};
use std::time::{Duration, Instant};

/// Lance l'essai de défilement sur `dossier` (voir [`essayer_avec`]).
fn essayer(dossier: &Path) -> (Option<ExitStatus>, Duration, String) {
    essayer_avec("--essai-defilement", dossier, &[])
}

/// Lance l'essai `option` sur `dossier`, attend au plus 30 s, rend sa sortie, sa durée et son journal.
fn essayer_avec(
    option: &str,
    dossier: &Path,
    suite: &[&str],
) -> (Option<ExitStatus>, Duration, String) {
    let donnees = tempfile::tempdir().unwrap();
    let debut = Instant::now();
    let mut enfant = Command::new(env!("CARGO_BIN_EXE_recif"))
        .arg(option)
        .arg(dossier)
        .args(suite)
        .env("APPDATA", donnees.path())
        .spawn()
        .unwrap();
    let sortie = loop {
        if let Some(statut) = enfant.try_wait().unwrap() {
            break Some(statut);
        }
        if debut.elapsed() > Duration::from_secs(30) {
            enfant.kill().unwrap();
            let _ = enfant.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let duree = debut.elapsed();
    let recif = donnees.path().join("Recif");
    let journal = std::fs::read_to_string(recif.join("recif-essai.log")).unwrap_or_default();
    assert!(
        !recif.join("recif.log").exists(),
        "le journal de l'instance n'est pas touché"
    );
    assert!(
        !recif.join("etat.json").exists(),
        "l'essai n'écrit pas l'état"
    );
    // L'interface annonce son démarrage avant toute fenêtre : l'essai s'est arrêté avant.
    assert!(
        !journal.contains("démarre"),
        "aucune fenêtre ouverte :\n{journal}"
    );
    (sortie, duree, journal)
}

#[test]
fn dossier_absent_sort_vite_avec_un_code_non_nul() {
    let temporaire = tempfile::tempdir().unwrap();
    let absent = temporaire.path().join("n'existe pas");
    let (sortie, duree, journal) = essayer(&absent);
    let statut = sortie.expect("l'essai devait sortir seul");
    assert!(!statut.success(), "code {statut:?}, journal :\n{journal}");
    assert!(duree < Duration::from_secs(15), "{duree:?}");
    assert!(journal.contains("ESSAI impossible"), "{journal}");
}

/// Ni fenêtre, ni question à Everything.
#[test]
fn recherche_dans_un_dossier_absent_sort_vite_avec_un_code_non_nul() {
    let temporaire = tempfile::tempdir().unwrap();
    let absent = temporaire.path().join("n'existe pas");
    let (sortie, _, journal) = essayer_avec("--essai-recherche", &absent, &["plan"]);
    let statut = sortie.expect("l'essai devait sortir seul");
    assert!(!statut.success(), "code {statut:?}, journal :\n{journal}");
    assert!(journal.contains("ESSAI impossible"), "{journal}");
}

/// Ni fenêtre, ni dossier fabriqué.
#[test]
fn gros_lot_dans_un_dossier_absent_sort_vite_avec_un_code_non_nul() {
    let temporaire = tempfile::tempdir().unwrap();
    let absent = temporaire.path().join("n'existe pas");
    let (sortie, _, journal) = essayer_avec("--essai-lot", &absent, &[]);
    let statut = sortie.expect("l'essai devait sortir seul");
    assert!(!statut.success(), "code {statut:?}, journal :\n{journal}");
    assert!(!absent.exists());
}

/// Ni fenêtre, ni élément fabriqué, ni recherche des jeux.
#[test]
fn page_inconnue_sort_vite_avec_un_code_non_nul() {
    let (sortie, _, journal) = essayer_avec("--essai-page", Path::new("musique"), &[]);
    let statut = sortie.expect("l'essai devait sortir seul");
    assert!(!statut.success(), "code {statut:?}, journal :\n{journal}");
}

#[test]
fn dossier_vide_sort_vite_avec_un_code_non_nul() {
    let vide = tempfile::tempdir().unwrap();
    let (sortie, duree, journal) = essayer(vide.path());
    let statut = sortie.expect("l'essai devait sortir seul");
    assert!(!statut.success(), "code {statut:?}, journal :\n{journal}");
    assert!(duree < Duration::from_secs(15), "{duree:?}");
    assert!(journal.contains("ESSAI impossible"), "{journal}");
}

/// Le vrai moteur de chaque outil, sur peu de fichiers : il mesure, efface les siens, et n'en nomme aucun au journal.
#[test]
fn chaque_outil_se_mesure_sans_fenetre() {
    for outil in ["lot", "archives", "doublons", "etiquettes"] {
        let temporaire = tempfile::tempdir().unwrap();
        let donnees = tempfile::tempdir().unwrap();
        let statut = Command::new(env!("CARGO_BIN_EXE_recif"))
            .args(["--essai-outils", outil])
            .env("APPDATA", donnees.path())
            .env("RECIF_MESURE_NOMBRE", "200")
            .envs(["TMP", "TEMP"].map(|nom| (nom, temporaire.path())))
            .status()
            .unwrap();
        let recif = donnees.path().join("Recif");
        let journal = std::fs::read_to_string(recif.join("recif-essai.log")).unwrap_or_default();
        assert!(statut.success(), "{outil}, code {statut:?} :\n{journal}");
        assert!(
            journal.contains(&format!("ESSAI outils {outil} : ")),
            "{journal}"
        );
        assert!(!journal.contains("démarre"), "aucune fenêtre :\n{journal}");
        for nom in [
            "element-",
            "recif-essai-outils",
            temporaire.path().to_str().unwrap(),
        ] {
            assert!(!journal.contains(nom), "{nom} au journal :\n{journal}");
        }
        assert_eq!(
            std::fs::read_dir(temporaire.path()).unwrap().count(),
            0,
            "{outil}"
        );
        for etat in ["etat.json", "etiquettes.json", "recif.log"] {
            assert!(!recif.join(etat).exists(), "{outil} : {etat}");
        }
    }
}

#[test]
fn outil_inconnu_sort_vite_avec_un_code_non_nul() {
    let (sortie, _, journal) = essayer_avec("--essai-outils", Path::new("musique"), &[]);
    let statut = sortie.expect("l'essai devait sortir seul");
    assert!(!statut.success(), "code {statut:?}, journal :\n{journal}");
}
