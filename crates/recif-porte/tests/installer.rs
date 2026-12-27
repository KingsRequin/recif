//! `scripts/install.ps1`, entouré de faux : ce qu'il écrit dans Windows se note, et rien ne s'écrit, ne se lance ni ne
//! se compile.

use std::fs;
use std::path::Path;
use std::process::Command;

/// Prend la place de `versions.ps1`, que le script charge en dernier : ses fonctions passent devant les commandes de
/// PowerShell du même nom.
const FAUX: &str = r#"
$Precedent = '.precedent'
function Note([string]$Fait) { [IO.File]::AppendAllText($env:RECIF_NOTES, "$Fait`n") }
function cargo { "{""target_directory"": $(ConvertTo-Json $env:RECIF_CIBLE)}" }
function Start-Process([string]$FilePath, [string[]]$ArgumentList, [switch]$Wait, [switch]$PassThru) {
    if (-not ($Wait -and $PassThru)) { throw 'pas attendu' }
    Note "$(Split-Path -Leaf $FilePath) $ArgumentList"
    [pscustomobject]@{ ExitCode = [int]$env:RECIF_CODE }
}
function Set-MarqueInstallation([string]$DossierPorte) { Note 'marque' }
function Remove-MarqueInstallation([string]$DossierPorte) { Note 'fin de la marque' }
function Test-ConnaitLaPorte([string]$Exe) { $false }
function Test-SaitPoser { $true }
function Invoke-Veilleur([string]$Exe, [string[]]$Arguments) { Note "veilleur $($Arguments[2])"; if ($Arguments -contains '--fichiers') { $Arguments[3..99] | Split-Path -Leaf | ForEach-Object { Note $_ } }; -not $env:RECIF_REFUSE }
function Invoke-Rendre([string]$Porte) { Note "rendre $(Split-Path -Leaf $Porte)"; if ($env:RECIF_CLES_TENUES) { throw 'cles tenues' } }
function Resume-Recif { Note 'relance' }
function Stop-InstanceRecif { if ($env:RECIF_FIGE) { throw 'trop fige' }; Note 'arrêt' }
function Stop-CopiesRecif { Note 'fin des copies' }
"#;

/// Ce que note l'installation, lancée avec ces options, et ce qu'elle dit.
fn installer(options: &[&str]) -> Vec<String> {
    let (reussi, notes, dit) = lancer(options, &[]);
    assert!(reussi, "{options:?} : {dit}");
    notes
}

/// De même, avec ces variables ; et si elle a réussi.
fn lancer(options: &[&str], variables: &[(&str, &str)]) -> (bool, Vec<String>, String) {
    let banc = tempfile::tempdir().unwrap();
    let ici = banc.path();
    let vrais = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts");
    let scripts = ici.join("scripts");
    let compilee = ici.join("cible").join("release");
    let installee = ici.join("Programs").join("Recif");
    let emballage = ici.join("packaging");
    for dossier in [&scripts, &compilee, &installee, &emballage] {
        fs::create_dir_all(dossier).unwrap();
    }
    fs::copy(vrais.join("install.ps1"), scripts.join("install.ps1")).unwrap();
    fs::write(scripts.join("versions.ps1"), format!("\u{feff}{FAUX}")).unwrap();
    fs::write(scripts.join("copies.ps1"), "").unwrap();
    fs::write(
        scripts.join("lecteur-mpv.ps1"),
        "$NomMpv = 'mpv.dll'; function Get-LecteurDe { $NomMpv }; function Find-LecteurMpv { }",
    )
    .unwrap();
    fs::write(scripts.join("rendre-windows.ps1"), "").unwrap();
    for nom in ["recif.exe", "recif-porte.exe", "recif_menu.dll"] {
        fs::write(compilee.join(nom), "").unwrap();
    }
    for nom in ["AppxManifest.xml", "AppxManifest-Codex.xml", "recif.png"] {
        fs::write(emballage.join(nom), "").unwrap();
    }
    for nom in ["recif.exe", "recif.exe.precedent"] {
        fs::write(installee.join(nom), "").unwrap();
    }
    let notes = ici.join("notes.txt");
    let rendu = Command::new("pwsh.exe")
        .args(["-NoLogo", "-NoProfile", "-File"])
        .arg(scripts.join("install.ps1"))
        .args(options)
        .env("LOCALAPPDATA", ici)
        .env("RECIF_NOTES", &notes)
        .env("RECIF_CIBLE", ici.join("cible"))
        .envs(variables.iter().copied())
        .output()
        .unwrap();
    let dit = [rendu.stdout, rendu.stderr].concat();
    let dit = String::from_utf8_lossy(&dit).into_owned();
    let notes = fs::read_to_string(notes).unwrap();
    let notes = notes.lines().map(str::to_owned).collect();
    (rendu.status.success(), notes, dit)
}

/// L'échange, avec tout ce que `recif_lien` attend à côté de Récif.
fn echange() -> Vec<String> {
    let mut notes = vec!["veilleur --fichiers".to_owned(), "recif.exe".into()];
    notes.extend(recif_lien::paquets::COMPAGNONS.map(str::to_owned));
    notes
}

#[test]
fn sans_lien_ni_le_clic_droit_ni_l_interrupteur_ne_changent() {
    let suite = |debut: &[&str], fin: &[&str]| {
        let mots = |mots: &[&str]| mots.iter().map(|mot| mot.to_string()).collect::<Vec<_>>();
        [mots(debut), echange(), mots(fin)].concat()
    };
    let avec = ["relance", "recif.exe --installer", "fin de la marque"];
    assert_eq!(installer(&["-NoBuild"]), suite(&["marque"], &avec));
    // La même chose, moins le lien : ni posé, ni retiré.
    let sans = [
        "relance",
        "recif.exe --installer --sans-lien",
        "fin de la marque",
    ];
    let notes = installer(&["-NoBuild", "-SansLien"]);
    assert_eq!(notes, suite(&["marque"], &sans));
    // De force, Récif s'arrête avant le veilleur.
    let force = ["marque", "arrêt", "fin des copies"];
    let notes = installer(&["-NoBuild", "-SansLien", "-Forcer"]);
    assert_eq!(notes, suite(&force, &sans));
}

/// Récif est installé, et le dit : un lien incomplet n'est qu'un avertissement.
#[test]
fn un_lien_incomplet_ne_defait_pas_l_installation() {
    let (reussi, _, dit) = lancer(&["-NoBuild"], &[("RECIF_CODE", "1")]);
    assert!(reussi && dit.contains("recif-installation.log"), "{dit}");
}

/// Un échange refusé : Windows ne change pas, et Récif tourne.
#[test]
fn un_echange_refuse_n_ecrit_rien_dans_windows() {
    let (reussi, notes, dit) = lancer(&["-NoBuild"], &[("RECIF_REFUSE", "1")]);
    assert!(!reussi && dit.contains("raison ci-dessus"), "{dit}");
    let fin = ["relance", "fin de la marque"].map(str::to_owned);
    assert_eq!(
        notes,
        [vec!["marque".into()], echange(), fin.into()].concat()
    );
}

#[test]
fn la_version_d_avant_non_plus_sans_lien() {
    let fin = ["veilleur --retour", "relance", "fin de la marque"];
    // pwsh écrit dans un tube avec la page de code de la console : seuls des mots sans accents s'y cherchent.
    let (reussi, notes, dit) = lancer(&["-Precedente"], &[]);
    assert!(reussi, "{dit}");
    assert_eq!(
        notes,
        [&["marque", "arrêt", "rendre recif-porte.exe"], &fin[..]].concat()
    );
    assert!(dit.contains("Ouvrir les dossiers de Windows dans"), "{dit}");
    let sans = installer(&["-Precedente", "-SansLien"]);
    assert_eq!(sans, [&["marque"], &fin[..]].concat());
}

/// Récif ne s'arrête pas : l'interrupteur reste comme il est, avec la version qui le connaît.
#[test]
fn une_version_d_avant_refusee_ne_touche_pas_a_l_interrupteur() {
    let (reussi, notes, dit) = lancer(&["-Precedente"], &[("RECIF_FIGE", "1")]);
    assert!(!reussi && dit.contains("trop fige"), "{dit}");
    assert_eq!(notes, ["marque", "relance", "fin de la marque"]);
    // Des clés qui ne se rendent pas : la version qui tourne reste, et repart.
    let (reussi, notes, dit) = lancer(&["-Precedente"], &[("RECIF_CLES_TENUES", "1")]);
    assert!(!reussi && dit.contains("cles tenues"), "{dit}");
    let attendues = [
        "marque",
        "arrêt",
        "rendre recif-porte.exe",
        "relance",
        "fin de la marque",
    ];
    assert_eq!(notes, attendues);
}
