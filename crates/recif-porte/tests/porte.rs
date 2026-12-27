//! La porte telle qu'un script la lance, et `Copy-FichierRecif`, qui pose `recif.exe`.

use std::fs::{self, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::process::{Command, Output};

use recif_lien::choix;

const PORTE: &str = env!("CARGO_BIN_EXE_recif-porte");

fn porte(arguments: &[&str]) -> Output {
    Command::new(PORTE).args(arguments).output().unwrap()
}

#[test]
fn les_choix_se_lisent_sur_la_sortie() {
    let rendu = porte(&["--choix"]);
    assert!(rendu.status.success());
    assert_eq!(String::from_utf8(rendu.stdout).unwrap(), choix::lignes());
    assert!(choix::lignes().contains("ASSISTANTS_AU_PREMIER_NIVEAU=oui\n"));
}

#[test]
fn un_refus_se_dit_au_script() {
    // Mal écrite, puis lancée hors du dossier de la porte.
    for arguments in [&["--poser-claude", "--essai"][..], &["--poser-claude"]] {
        let rendu = porte(arguments);
        assert_eq!(rendu.status.code(), Some(1), "{arguments:?}");
        assert!(!rendu.stderr.is_empty(), "{arguments:?}");
    }
}

/// La porte que `cargo test` construit n'ouvre rien : ni programme, ni boîte.
#[test]
fn la_porte_d_un_essai_n_ouvre_rien() {
    let dossier = tempfile::tempdir().unwrap();
    let ici = dossier.path().to_str().unwrap();
    for arguments in [
        &[][..],
        &[ici],
        &["--claude", ici],
        &["--codex", ici],
        &["--codex", "rien"],
    ] {
        let rendu = porte(arguments);
        assert_eq!(rendu.status.code(), Some(101), "{arguments:?}");
        let dit = String::from_utf8_lossy(&rendu.stderr).into_owned();
        assert!(dit.contains("garde-fou de la porte"), "{dit}");
    }
}

/// `Copy-FichierRecif`, qui pose `recif.exe`, dans un dossier temporaire.
#[test]
fn une_copie_coupee_laisse_l_ancien_entier() {
    let racine = tempfile::tempdir().unwrap();
    let dossier = racine.path().join("à moi [1]");
    fs::create_dir(&dossier).unwrap();
    let (source, cible) = (racine.path().join("neuf.exe"), dossier.join("r.exe"));
    let ancien = dossier.join("r.exe.old");
    let copier_apres = |avant: &str| {
        let versions = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/versions.ps1");
        let commande = format!(
            "$ErrorActionPreference = 'Stop'; . $env:VERSIONS; {avant}; Copy-FichierRecif $env:SOURCE $env:CIBLE"
        );
        let rendu = Command::new("pwsh.exe")
            .args(["-NoLogo", "-NoProfile", "-Command", &commande])
            .env("VERSIONS", versions)
            .env("SOURCE", &source)
            .env("CIBLE", &cible)
            .output()
            .unwrap();
        rendu.status.success()
    };
    let copier = || copier_apres("");
    let fichiers = || fs::read_dir(&dossier).unwrap().count();
    fs::write(&source, vec![b'n'; 3 << 20]).unwrap();

    // La source s'ouvre, mais ne se lit pas : la copie échoue en route.
    let verrou = fs::File::open(&source).unwrap();
    verrou.lock().unwrap();
    fs::write(&cible, "ancienne").unwrap();
    assert!(!copier());
    assert_eq!(fs::read(&cible).unwrap(), b"ancienne");
    assert_eq!(fichiers(), 1);
    // Cible disparue : l'ancien mis de côté est tout ce qui reste.
    fs::rename(&cible, &ancien).unwrap();
    assert!(!copier());
    assert_eq!(fs::read(&ancien).unwrap(), b"ancienne");
    assert_eq!(fichiers(), 1);
    drop(verrou);
    // La copie se relit, puis ne peut plus prendre sa place : quelqu'un la tient (un antivirus).
    let tenue = "function Get-FileHash($LiteralPath) { \
        if ($LiteralPath -like '*.neuf') { $global:tenue = [IO.File]::Open($LiteralPath, 'Open', 'Read', 'Read') }; \
        Microsoft.PowerShell.Utility\\Get-FileHash -LiteralPath $LiteralPath }";
    assert!(!copier_apres(tenue));
    assert_eq!(fs::read(&ancien).unwrap(), b"ancienne");
    assert!(!cible.exists());

    assert!(copier());
    assert_eq!(fs::read(&cible).unwrap(), fs::read(&source).unwrap());
    assert_eq!(fichiers(), 1);
}

/// Une cible tenue se remplace d'un seul geste : à aucun moment son nom ne manque, ni n'est à moitié écrit.
#[test]
fn une_porte_qui_tourne_ne_disparait_pas_pendant_sa_mise_a_jour() {
    let racine = tempfile::tempdir().unwrap();
    let (source, cible) = (
        racine.path().join("neuf.exe"),
        racine.path().join("porte.exe"),
    );
    fs::write(&source, "neuve").unwrap();
    fs::write(&cible, "ancienne").unwrap();
    const LIRE_ET_RENOMMER: u32 = 1 | 4;
    let _tenue = OpenOptions::new()
        .read(true)
        .share_mode(LIRE_ET_RENOMMER)
        .open(&cible)
        .unwrap();
    let versions = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/versions.ps1");
    // Renommer la cible, c'est la faire manquer.
    let commande = "$ErrorActionPreference = 'Stop'; . $env:VERSIONS; \
        function Rename-Item { throw 'la cible manquerait' }; Copy-FichierRecif $env:SOURCE $env:CIBLE";
    let rendu = Command::new("pwsh.exe")
        .args(["-NoLogo", "-NoProfile", "-Command", commande])
        .env("VERSIONS", versions)
        .env("SOURCE", &source)
        .env("CIBLE", &cible)
        .output()
        .unwrap();
    assert!(rendu.status.success(), "{rendu:?}");
    assert_eq!(fs::read(&cible).unwrap(), b"neuve");
    let ancien = racine.path().join("porte.exe.old");
    assert_eq!(fs::read(ancien).unwrap(), b"ancienne");
}
