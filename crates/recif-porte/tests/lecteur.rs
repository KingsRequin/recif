//! La DLL du lecteur vidéo dans le dossier d'installation (`scripts/lecteur-mpv.ps1`), avec de faux fichiers.

use std::fs;
use std::path::Path;
use std::process::Command;

/// Lance ces commandes, le script chargé, dans `$env:ICI` ; l'empreinte attendue est celle de `source.dll`.
fn lancer(ici: &Path, commandes: &str) -> String {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/lecteur-mpv.ps1");
    let commandes = format!(
        "$ErrorActionPreference = 'Stop'; . $env:SCRIPT; $ici = $env:ICI; \
         $EmpreinteMpv = (Get-FileHash -LiteralPath \"$ici\\source.dll\").Hash; {commandes}"
    );
    let rendu = Command::new("pwsh.exe")
        .args(["-NoLogo", "-NoProfile", "-Command", &commandes])
        .env("SCRIPT", script)
        .env("ICI", ici)
        .output()
        .unwrap();
    assert!(rendu.status.success(), "{rendu:?}");
    String::from_utf8_lossy(&rendu.stdout).trim().to_owned()
}

/// La licence de mpv laisse l'utilisateur remplacer la DLL : une mise à jour ne défait pas son choix.
#[test]
fn une_dll_remplacee_par_l_utilisateur_reste() {
    let racine = tempfile::tempdir().unwrap();
    let ici = racine.path();
    fs::write(ici.join("source.dll"), "la nôtre").unwrap();
    let poser = "Copy-LecteurMpv \"$ici\\source.dll\" \"$ici\\posee\"";
    assert_eq!(lancer(ici, poser), "True");
    let nom = lancer(ici, "$NomMpv");
    assert!(
        nom.starts_with("libmpv-") && nom.len() == "libmpv-.dll".len() + 12,
        "{nom}"
    );
    let posee = ici.join("posee").join(&nom);
    assert_eq!(fs::read_to_string(&posee).unwrap(), "la nôtre");
    fs::write(&posee, "la sienne").unwrap();
    assert!(lancer(ici, poser).ends_with("False"));
    assert_eq!(fs::read_to_string(&posee).unwrap(), "la sienne");
    // `just mpv`, lui, refait celle du dépôt.
    assert_eq!(lancer(ici, &format!("{poser} -Remplacer")), "True");
    assert_eq!(fs::read_to_string(&posee).unwrap(), "la nôtre");
}

/// Sa licence demande que ses textes la suivent : avec elle, ou après si elle était déjà là.
#[test]
fn ses_licences_viennent_avec_elle() {
    let racine = tempfile::tempdir().unwrap();
    let ici = racine.path();
    fs::write(ici.join("source.dll"), "la nôtre").unwrap();
    let poser = "Copy-LecteurMpv \"$ici\\source.dll\" \"$ici\\posee\"";
    assert_eq!(lancer(ici, poser), "True");
    let textes = lancer(ici, "$TextesMpv");
    assert!(textes.ends_with("-licences.txt"), "{textes}");
    let posee = ici.join("posee").join(&textes);
    assert!(!posee.exists());
    fs::write(ici.join(&textes), "ses licences").unwrap();
    assert_eq!(lancer(ici, poser), "False");
    assert_eq!(fs::read_to_string(posee).unwrap(), "ses licences");
}

/// Une DLL qui n'est pas celle de Récif, abîmée ou choisie, reste, et cela se dit.
#[test]
fn une_dll_differente_est_annoncee() {
    let racine = tempfile::tempdir().unwrap();
    let ici = racine.path();
    fs::write(ici.join("source.dll"), "la nôtre").unwrap();
    let nom = lancer(ici, "$NomMpv");
    fs::create_dir(ici.join("posee")).unwrap();
    fs::write(ici.join("posee").join(nom), "abîmée").unwrap();
    let poser = "Copy-LecteurMpv \"$ici\\source.dll\" \"$ici\\posee\" 3>&1";
    let dit = lancer(ici, poser);
    assert!(
        dit.contains("-Remplacer") && dit.ends_with("False"),
        "{dit}"
    );
}

/// La bonne DLL se reprend où elle est, même sous un autre nom.
#[test]
fn la_dll_se_retrouve_par_son_empreinte() {
    let racine = tempfile::tempdir().unwrap();
    let ici = racine.path();
    fs::write(ici.join("source.dll"), "la nôtre").unwrap();
    fs::create_dir(ici.join("installe")).unwrap();
    fs::write(ici.join("installe/libmpv-0123456789ab.dll"), "une autre").unwrap();
    let chercher = "Find-LecteurMpv \"$ici\\absent\", \"$ici\\installe\"";
    assert_eq!(lancer(ici, chercher), "");
    fs::write(ici.join("installe/libmpv-2.dll"), "la nôtre").unwrap();
    assert!(lancer(ici, chercher).ends_with("libmpv-2.dll"));
}

/// Une version publiée donne sa DLL avec ses sources, ou se passe d'elle : ni DLL privée, ni adresse oubliée.
#[test]
fn une_dll_sans_release_ne_se_publie_pas() {
    let racine = tempfile::tempdir().unwrap();
    let ici = racine.path();
    fs::write(ici.join("source.dll"), "la nôtre").unwrap();
    let publier = |raison: &str, release: &str| {
        let essai = format!(
            "$MpvNonPubliable = '{raison}'; $ReleaseMpv = '{release}'; \
             try {{ Assert-LecteurPubliable; 'oui' }} catch {{ 'non' }}"
        );
        lancer(ici, &essai)
    };
    let release = "https://example.org/releases/download/lecteur-2026-12-27";
    assert_eq!(publier("", ""), "non");
    assert_eq!(publier("sous GPL", release), "non");
    assert_eq!(publier("", "http://example.org/lecteur"), "non");
    assert_eq!(publier("", release), "oui");
    assert_eq!(publier("aucune", ""), "oui");
}
