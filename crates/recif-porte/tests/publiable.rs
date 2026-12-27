//! `scripts/publiable.ps1` refuse tout envoi où il reste quelque chose de personnel (R3027) : ses essais, écrits en
//! PowerShell à côté de lui, sur des motifs inventés et un dépôt temporaire.

use std::path::Path;
use std::process::Command;

#[test]
fn la_garde_trouve_tout_et_ne_dit_rien() {
    let essais = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/publiable/essais.ps1");
    let rendu = Command::new("pwsh.exe")
        .args(["-NoLogo", "-NoProfile", "-File"])
        .arg(essais)
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    let dit = String::from_utf8_lossy(&[rendu.stdout, rendu.stderr].concat()).into_owned();
    assert!(rendu.status.success(), "{dit}");
    assert!(dit.contains(" essais, 0 ratés"), "{dit}");
}
