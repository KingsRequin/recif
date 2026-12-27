//! Ce que chaque langage coûte aux syntaxes gardées (R508), à lancer seul et à la main :
//! `cargo test -j 1 -p recif-apercu --release --lib -- --ignored --nocapture memoire_des_langages`.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::*;
use crate::memoire::du_processus;

/// Des langages courants : ceux de `outils/mesures`, et quelques lignes de chacun des autres.
fn fichiers(dossier: &TempDir) -> Vec<PathBuf> {
    let mesures = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../outils/mesures"));
    let mut fichiers: Vec<PathBuf> = [
        "bouton.tsx",
        "moteur.cpp",
        "page.html",
        "script.js",
        "style.css",
    ]
    .map(|nom| mesures.join(nom))
    .into();
    let court = [
        (
            "a.py",
            "import os\n\nclass A:\n    def b(self, c=1):\n        return f\"{c} {os.name}\"  # d\n",
        ),
        (
            "a.rs",
            "/// d\nfn b(c: &str) -> u32 { println!(\"{c}\"); 0x1F }\n",
        ),
        (
            "a.cs",
            "using System;\nclass A { public int B(string c) => c.Length + 1; // d\n}\n",
        ),
        (
            "a.java",
            "import java.util.*;\npublic class A { int b(String c) { return 1; } }\n",
        ),
        (
            "a.ps1",
            "param([int]$B)\nGet-ChildItem -Path $B | Where-Object { $_.Name -eq 'c' } # d\n",
        ),
        (
            "a.sh",
            "#!/bin/bash\nfor b in *; do echo \"$b\" | grep c; done # d\n",
        ),
        ("a.toml", "[a]\nb = \"c\" # d\n"),
        ("a.yaml", "a:\n  - b: \"c\" # d\n"),
        ("a.json", "{ \"a\": [1, true, \"b\"] }\n"),
        (
            "a.php",
            "<?php function b($c) { return \"$c\" . 1; } // d\n?>\n<p>e</p>\n",
        ),
        ("a.sql", "SELECT b, count(*) FROM c WHERE d = 'e'; -- f\n"),
        (
            "a.xml",
            "<?xml version=\"1.0\"?>\n<a b=\"c\"><!-- d --></a>\n",
        ),
    ];
    let minifie = "function a(b){var c=b+1;return c>2?\"d\":[c,/e/g,`f${c}`]};".repeat(4000);
    let poser = |nom: &str, texte: &str| {
        let chemin = dossier.path().join(nom);
        fs::write(&chemin, texte).unwrap();
        chemin
    };
    fichiers.extend(court.map(|(nom, texte)| poser(nom, texte)));
    fichiers.push(poser("minifie.js", &minifie));
    fichiers
}

fn mo() -> f64 {
    du_processus().unwrap().0 as f64 / f64::from(1 << 20)
}

fn lire_en(chemin: &Path) -> Duration {
    let debut = Instant::now();
    lire_texte(chemin, Genre::Code, &valable()).unwrap();
    debut.elapsed()
}

#[test]
#[ignore = "mesure : à lancer à la main, seule, en release"]
fn memoire_des_langages() {
    let dossier = TempDir::new().unwrap();
    let fichiers = fichiers(&dossier);
    println!("un langage à la fois : après un lâcher, puis de nouveau ; mémoire prise ; lâcher");
    for chemin in &fichiers {
        lacher_les_syntaxes();
        let avant = mo();
        let (froid, chaud) = (lire_en(chemin), lire_en(chemin));
        let prise = mo() - avant;
        let debut = Instant::now();
        lacher_les_syntaxes();
        println!(
            "{:12} {froid:>9.1?} {chaud:>9.1?} {prise:6.1} Mo {:>9.1?}",
            chemin.file_name().unwrap().display(),
            debut.elapsed()
        );
    }
    println!("tous à la suite ; au-delà de 100 Mo, un langage de plus lâche les autres");
    let depart = mo();
    for chemin in &fichiers {
        let duree = lire_en(chemin);
        println!(
            "{:12} {duree:>9.1?} {:6.1} Mo",
            chemin.file_name().unwrap().display(),
            mo() - depart
        );
    }
    let debut = Instant::now();
    lacher_les_syntaxes();
    println!(
        "lâcher : {:.1?}, reste {:.1} Mo",
        debut.elapsed(),
        mo() - depart
    );
}

/// Un Markdown qui alterne le TSX et d'autres langages, à froid, puis après d'autres fichiers.
#[test]
#[ignore = "mesure : à lancer à la main, seule, en release"]
fn memoire_d_un_markdown_qui_alterne() {
    let dossier = TempDir::new().unwrap();
    let fichiers = fichiers(&dossier);
    let bloc = |rang: usize| {
        let chemin = &fichiers[rang];
        let langage = chemin.extension().unwrap().display();
        let code = fs::read_to_string(chemin).unwrap();
        let debut: Vec<&str> = code.lines().take(60).collect();
        format!("```{langage}\n{}\n```\n\n", debut.join("\n"))
    };
    let alterne: String = [0, 4, 0, 2, 0, 3, 0, 1, 0].map(bloc).concat();
    let chemin = dossier.path().join("alterne.md");
    fs::write(&chemin, &alterne).unwrap();
    let lire = |quand: &str| {
        let debut = Instant::now();
        lire_markdown(&chemin, &valable()).unwrap();
        println!("{quand:28} {:>9.1?} {:6.1} Mo", debut.elapsed(), mo());
    };
    println!(
        "TSX, CSS, TSX, HTML, TSX, JavaScript, TSX, C++, TSX : {} octets",
        alterne.len()
    );
    lacher_les_syntaxes();
    println!("au départ {:.1} Mo", mo());
    lire("à froid");
    lire("de nouveau");
    lacher_les_syntaxes();
    for chemin in &fichiers[1..4] {
        lire_en(chemin);
    }
    println!("après C++, HTML et JavaScript {:.1} Mo", mo());
    lire("après eux");
    println!(
        "au plus haut {:.1} Mo",
        du_processus().unwrap().1 as f64 / f64::from(1 << 20)
    );
}
