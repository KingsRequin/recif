//! `LICENCES-TIERCES.md` cite tout ce que portent les trois programmes, et `scripts/licences.ps1` refuse le reste.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn depot() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn cite() -> String {
    let lu = fs::read_to_string(depot().join("LICENCES-TIERCES.md")).expect("LICENCES-TIERCES.md");
    lu.replace('\r', "")
}

/// Lance `scripts/licences.ps1` ; rend s'il réussit, et ce qu'il dit, espaces et retours à la ligne ôtés : pwsh coupe
/// ses erreurs à la largeur de la console.
fn script(arguments: &[&str]) -> (bool, String) {
    let rendu = Command::new("pwsh.exe")
        .args(["-NoLogo", "-NoProfile", "-File"])
        .arg(depot().join("scripts/licences.ps1"))
        .args(arguments)
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    let dit = String::from_utf8_lossy(&[rendu.stdout, rendu.stderr].concat()).into_owned();
    let colle = dit
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '|')
        .collect();
    (rendu.status.success(), colle)
}

/// La liste se refait ici, sans le script : une erreur chez lui ne se cache pas.
#[test]
fn chaque_paquet_lie_est_dans_les_licences() {
    let rendu = Command::new(env!("CARGO"))
        .args(["tree", "--offline", "--locked", "--prefix", "none"])
        .args(["--target", "x86_64-pc-windows-msvc"])
        .args(["-e", "normal,no-proc-macro", "-f", "{p}"])
        .args(["-p", "recif", "-p", "recif-porte", "-p", "recif-menu"])
        .current_dir(depot())
        .output()
        .unwrap();
    assert!(rendu.status.success(), "{rendu:?}");
    let arbre = String::from_utf8(rendu.stdout).unwrap();
    let lies: BTreeSet<(&str, &str)> = arbre
        .lines()
        .filter_map(|l| {
            let mut mots = l.split(' ');
            Some((mots.next()?, mots.next()?.strip_prefix('v')?))
        })
        .filter(|(nom, _)| *nom != "recif" && !nom.starts_with("recif-"))
        .collect();
    assert!(lies.len() > 200, "{}", lies.len());
    assert!(lies.iter().any(|(nom, _)| *nom == "unrar_sys"));
    let cite = cite();
    let manque: Vec<_> = lies
        .iter()
        .filter(|(nom, version)| {
            !cite.contains(&format!("\n| `{nom}` | {version} | "))
                || !cite.lines().any(|l| {
                    l.strip_prefix("### ")
                        .is_some_and(|l| l.split(", ").any(|p| p == format!("{nom} {version}")))
                })
        })
        .collect();
    assert_eq!(
        manque,
        Vec::<&(&str, &str)>::new(),
        "lancer scripts/licences.ps1"
    );
}

/// Ni ligne en trop, ni texte changé à la main.
#[test]
fn le_fichier_est_celui_du_script() {
    let (reussi, dit) = script(&["-Verifier"]);
    assert!(reussi, "{dit}");
}

#[test]
fn une_licence_inconnue_fait_echouer() {
    let dossier = tempfile::tempdir().unwrap();
    let (arbre, sortie) = (dossier.path().join("a.txt"), dossier.path().join("l.md"));
    let essayer = |lignes: &str| {
        fs::write(&arbre, lignes).unwrap();
        script(&[
            "-Arbre",
            arbre.to_str().unwrap(),
            "-Sortie",
            sortie.to_str().unwrap(),
        ])
    };
    let refusees = [
        "GPL-3.0-only",
        "MIT AND GPL-2.0-or-later",
        "(MIT OR ISC) AND SSPL-1.0",
        "Apache-2.0 WITH LLVM-exception",
        "",
    ];
    for licence in refusees {
        let (reussi, dit) = essayer(&format!("log v0.4.35|{licence}\n"));
        assert!(!reussi, "{licence}");
        assert!(dit.contains("log0.4.35:licenceinconnue"), "{dit}");
        assert!(!sortie.exists(), "rien n'est écrit");
    }
    // Un paquet admis, mais que rien ne montre : son texte manque.
    let (reussi, dit) = essayer("personne v1.0.0|MIT\n");
    assert!(!reussi && dit.contains("personne1.0.0:letexte"), "{dit}");
    // Une licence de rechange suffit.
    let connue = cite()
        .lines()
        .find_map(|l| Some(l.strip_prefix("| `log` | ")?.split(' ').next()?.to_owned()))
        .unwrap();
    let (reussi, dit) = essayer(&format!("log v{connue}|GPL-3.0-only OR MIT\n"));
    assert!(reussi, "{dit}");
}

/// La licence d'UnRAR veut que son deuxième paragraphe suive le programme ; la MPL, qu'on dise où sont les sources.
#[test]
fn unrar_symphonia_et_lucide_sont_cites() {
    let cite = cite();
    for texte in [
        "cannot be\n      used to develop RAR (WinRAR) compatible archiver",
        "Copyright (c) 2004-2006 Intel Corporation",
        "Slint Royalty-free Desktop, Mobile, and Web Applications License",
        "Cole Bemis 2013-2022 as part of Feather",
        "Mozilla Public License Version 2.0",
    ] {
        assert!(cite.contains(texte), "{texte}");
    }
    let symphonia = cite.lines().filter(|l| {
        l.starts_with("| `symphonia") && l.contains("https://crates.io/crates/symphonia")
    });
    assert_eq!(symphonia.count(), 14);
}

/// Ce qu'un paquet reprend d'un autre projet ne se voit pas à sa racine : un sous-dossier, ou un en-tête.
#[test]
fn le_code_repris_dans_un_paquet_est_cite() {
    let cite = cite();
    for texte in [
        "Copyright 2014 The Flutter Authors. All rights reserved.\n\nRedistribution and use",
        "Copyright (C) 2010 The Android Open Source Project",
        "UNICODE, INC. LICENSE AGREEMENT - DATA FILES AND SOFTWARE",
        "Copyright (c) 1994 Anthony Dekker",
        "the Independent JPEG Group",
        "Copyright (c) 2014 Mathijs van de Nes",
        "Copyright (c) 2013-2023 Cole Bemis",
        "THIS WORK IS PROVIDED \"AS IS,\" AND COPYRIGHT HOLDERS MAKE NO REPRESENTATIONS",
    ] {
        assert!(cite.contains(texte), "{texte}");
    }
}

/// Un auteur qu'aucune règle ne connaît arrête le script ; une règle, ou le texte du paquet, le laisse passer.
#[test]
fn un_avis_inconnu_fait_echouer() {
    let dossier = tempfile::tempdir().unwrap();
    let ici = dossier.path();
    let paquet = ici.join("faux-1.0.0");
    fs::create_dir_all(paquet.join("src/dedans")).unwrap();
    fs::create_dir_all(paquet.join("tests")).unwrap();
    let mit = "Copyright (c) 2020 Alice\nPermission is hereby granted, free of charge";
    fs::write(paquet.join("LICENSE"), mit).unwrap();
    fs::write(ici.join("arbre.txt"), "faux v1.0.0|MIT\n").unwrap();
    let regles = ici.join("avis.tsv");
    let sortie = ici.join("l.md");
    let essayer = |regle: &str| {
        fs::write(
            &regles,
            format!("paquet\ttitulaire\tsuite\tpourquoi\n{regle}"),
        )
        .unwrap();
        let _ = fs::remove_file(&sortie);
        let (reussi, dit) = script(&[
            "-Arbre",
            ici.join("arbre.txt").to_str().unwrap(),
            "-Paquets",
            ici.to_str().unwrap(),
            "-Avis",
            regles.to_str().unwrap(),
            "-Sortie",
            sortie.to_str().unwrap(),
        ]);
        (reussi, dit, fs::read_to_string(&sortie).unwrap_or_default())
    };
    let source = paquet.join("src/dedans/a.rs");
    // L'auteur du paquet, et ce qui ne se compile pas, ne demandent rien.
    fs::write(&source, "// Copyright 2021 Alice. All rights reserved.\n").unwrap();
    fs::write(paquet.join("tests/b.rs"), "// Copyright 2021 Bob\n").unwrap();
    let (reussi, dit, _) = essayer("");
    assert!(reussi, "{dit}");
    fs::write(
        &source,
        "// Repris ailleurs.\n// Copyright (C) 2019 Bob\n// Tous droits donnés.\n\nfn a() {}\n",
    )
    .unwrap();
    let (reussi, dit, ecrit) = essayer("");
    assert!(!reussi && ecrit.is_empty(), "{dit}");
    assert!(
        dit.contains("faux1.0.0:src/dedans/a.rsnommeunauteur"),
        "{dit}"
    );
    // Une règle sans raison n'en est pas une.
    assert!(!essayer("faux\tBob\tligne\t\n").0);
    let (reussi, dit, ecrit) = essayer("faux\tBob\tligne\tmême licence\n");
    assert!(reussi && ecrit.contains("Copyright (C) 2019 Bob"), "{dit}");
    assert!(!ecrit.contains("Tous droits donnés"));
    // `en-tête` cite tout le commentaire.
    let (reussi, dit, ecrit) = essayer("faux\tBob\ten-tête\tsa licence y est\n");
    assert!(
        reussi && ecrit.contains("Repris ailleurs.\nCopyright (C) 2019 Bob\nTous droits donnés.\n"),
        "{dit}"
    );
    // Un fichier de licence rangé plus bas se cite de lui-même.
    fs::write(&source, "").unwrap();
    fs::write(paquet.join("src/dedans/LICENSE"), "Texte de Carole").unwrap();
    let (reussi, dit, ecrit) = essayer("");
    assert!(reussi && ecrit.contains("Texte de Carole"), "{dit}");
}

/// Le texte ne promet que ce qui est : notre lecteur publié, aucun, ou une DLL qui ne se distribue pas.
#[test]
fn le_texte_du_lecteur_dit_vrai() {
    let dossier = tempfile::tempdir().unwrap();
    let ici = dossier.path();
    fs::create_dir(ici.join("faux-1.0.0")).unwrap();
    let mit = "Permission is hereby granted, free of charge";
    fs::write(ici.join("faux-1.0.0/LICENSE"), mit).unwrap();
    fs::write(ici.join("arbre.txt"), "faux v1.0.0|MIT\n").unwrap();
    let ecrire = |non_publiable: &str| {
        let sortie = ici.join("l.md");
        let (reussi, dit) = script(&[
            "-Arbre",
            ici.join("arbre.txt").to_str().unwrap(),
            "-Paquets",
            ici.to_str().unwrap(),
            "-Sortie",
            sortie.to_str().unwrap(),
            "-NonPubliable",
            non_publiable,
        ]);
        assert!(reussi, "{dit}");
        fs::read_to_string(sortie).unwrap()
    };
    let (promesse, lgpl) = (
        "publiée sous la LGPL",
        "GNU LESSER GENERAL PUBLIC LICENSE\n                       Version 2.1",
    );
    let notre = ecrire("");
    assert!(notre.contains(promesse) && notre.contains(lgpl));
    for sans in ["aucune", "elle est sous GPL"] {
        let texte = ecrire(sans);
        assert!(!texte.contains(promesse) && !texte.contains(lgpl), "{sans}");
        assert!(texte.contains("sans lecteur vidéo"), "{sans}");
        assert_eq!(texte.contains("elle est sous GPL"), sans != "aucune");
    }
}
