//! Un script n'en nomme pas un autre qui n'existe plus.

use std::fs;
use std::path::{Path, PathBuf};

/// Ceux que nomme une ligne qui s'exécute, messages compris : l'utilisateur les lancera.
fn nommes(texte: &str) -> impl Iterator<Item = PathBuf> + '_ {
    let lignes = texte.lines().filter(|ligne| !ligne.trim().starts_with('#'));
    let mots = lignes.flat_map(|ligne| {
        ligne.split(|lettre: char| !lettre.is_alphanumeric() && !"-_./\\$".contains(lettre))
    });
    mots.filter(|mot| mot.ends_with(".ps1") && !mot.ends_with("\\.ps1") && *mot != ".ps1")
        .map(|mot| match mot.split_once(['/', '\\']) {
            Some(("$racine" | "$depot" | ".", suite)) => PathBuf::from(suite),
            Some(("$PSScriptRoot", suite)) => Path::new("scripts").join(suite),
            Some(_) => PathBuf::from(mot),
            None => Path::new("scripts").join(mot),
        })
}

#[test]
fn chaque_script_nomme_existe() {
    let racine = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let scripts = racine.join("scripts");
    let mut lus = vec![racine.join("justfile")];
    let entrees = fs::read_dir(&scripts).unwrap().map(|e| e.unwrap().path());
    lus.extend(entrees.filter(|e| e.extension().is_some_and(|suite| suite == "ps1")));
    assert!(lus.len() > 10);
    let mut absents = Vec::new();
    for fichier in lus {
        let texte = fs::read_to_string(&fichier).unwrap();
        for nom in nommes(&texte).filter(|nom| !racine.join(nom).is_file()) {
            let lui = fichier.file_name().unwrap().to_string_lossy();
            absents.push(format!("{lui} : {}", nom.display()));
        }
    }
    assert!(absents.is_empty(), "{absents:#?}");
}

#[test]
fn un_appel_se_voit_un_commentaire_non() {
    let texte = "# vieux.ps1\n& (Join-Path $PSScriptRoot 'un.ps1') -Rendre\n    .\\scripts\\deux-b.ps1 -Tout\n";
    let vus: Vec<_> = nommes(texte).collect();
    assert_eq!(
        vus,
        ["scripts/un.ps1", "scripts/deux-b.ps1"].map(PathBuf::from)
    );
    assert_eq!(
        nommes(r#"& "$depot/outils/banc/essai.ps1" "$racine/outils/autre/essai.ps1""#)
            .collect::<Vec<_>>(),
        ["outils/banc/essai.ps1", "outils/autre/essai.ps1"].map(PathBuf::from)
    );
}
