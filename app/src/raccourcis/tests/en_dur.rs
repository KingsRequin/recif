//! Aucune touche qui se change n'est écrite en dur : ce qui se lit dans Récif la prend à la table.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

/// Les touches qui ne se changent pas (R2820), et les gestes de la souris.
const FIXES: [&str; 19] = [
    "Ctrl+C",
    "Ctrl+X",
    "Ctrl+V",
    "Ctrl+A",
    "Ctrl+Z",
    "Ctrl+Entrée",
    "Alt+Entrée",
    "Maj+Entrée",
    "Ctrl+Tab",
    "Ctrl+Maj+Tab",
    "Maj+Tab",
    "Alt+←",
    "Alt+→",
    "Alt+↑",
    "Maj+F10",
    "Win+E",
    "Ctrl+molette",
    "Ctrl+clic",
    "Maj+clic",
];

/// La table et ses noms de touches ; ce que presse un scénario du rendu hors écran.
const EXEMPTS: [&str; 3] = [
    "crates/recif-core/src/raccourcis.rs",
    "crates/recif-core/src/raccourcis/touche.rs",
    "app/src/rendu/scenario/touches.rs",
];

/// Une touche fixe là, qui se change ailleurs : dans la page de réglages, Suppr remet d'origine.
const FIXES_ICI: [(&str, &str); 2] = [
    ("app/ui/reglages/lignes.slint", "Suppr"),
    ("app/src/liaison/reglages/raccourcis/saisie.rs", "Suppr"),
];

fn sources(dossier: &Path, trouves: &mut Vec<PathBuf>) {
    for entree in fs::read_dir(dossier).unwrap() {
        let chemin = entree.unwrap().path();
        let nom = chemin.file_name().unwrap_or_default();
        if chemin.is_dir() {
            if nom != "tests" {
                sources(&chemin, trouves);
            }
        } else if nom != "tests.rs"
            && matches!(
                chemin.extension().and_then(OsStr::to_str),
                Some("rs" | "slint")
            )
        {
            trouves.push(chemin);
        }
    }
}

/// Les textes entre guillemets de `source`, avec leur ligne, sans les commentaires.
fn textes(source: &str) -> Vec<(usize, String)> {
    let mut textes = Vec::new();
    let mut reste = source.char_indices().peekable();
    let ligne = |ou: usize| source[..ou].matches('\n').count() + 1;
    while let Some((ou, c)) = reste.next() {
        match c {
            '/' if source[ou..].starts_with("//") => {
                while reste.next_if(|(_, c)| *c != '\n').is_some() {}
            }
            // Un guillemet seul entre apostrophes.
            '\'' if source[ou..].starts_with("'\"'") => {
                reste.nth(1);
            }
            '"' => {
                // « r#"…"# » : ni échappement, ni fin avant le même nombre de dièses.
                let avant = source[..ou].trim_end_matches('#');
                let dieses = ou - avant.len();
                let brut = avant.ends_with('r');
                let fin = format!("\"{}", "#".repeat(if brut { dieses } else { 0 }));
                let mut texte = String::new();
                while let Some((ici, c)) = reste.next() {
                    if source[ici..].starts_with(&fin) {
                        break;
                    }
                    texte.push(c);
                    if c == '\\'
                        && !brut
                        && let Some((_, echappe)) = reste.next()
                    {
                        texte.push(echappe);
                    }
                }
                textes.push((ligne(ou), texte));
            }
            _ => {}
        }
    }
    textes
}

/// Les touches que dit `texte`, hors celles qui ne se changent pas.
fn touches(texte: &str) -> Vec<&str> {
    let dans_une_touche = |c: char| c.is_alphanumeric() || "+←→↑↓".contains(c);
    let mots = texte.split(|c| !dans_une_touche(c));
    let de_fonction = |mot: &str| {
        let numero = mot.strip_prefix('F').and_then(|n| n.parse::<u8>().ok());
        numero.is_some_and(|n| (1..=24).contains(&n))
    };
    let modifiee = |mot: &str| {
        let suite = ["Ctrl+", "Maj+", "Alt+", "Win+"];
        suite.into_iter().any(|tenue| mot.contains(tenue))
    };
    mots.filter(|mot| de_fonction(mot) || modifiee(mot) || matches!(*mot, "Suppr" | "Inser"))
        .filter(|mot| !FIXES.contains(mot))
        .collect()
}

#[test]
fn les_touches_d_un_texte_se_trouvent() {
    let source = r##"
        // « Ctrl+W » en commentaire
        let a = "Fermer (Ctrl+W)"; let b = '"'; let c = "sans \" fin : F5.";
        let d = r#"brut "Suppr" "#; let e = "Supprimer, Ctrl+Z, 2F5A, Maj+Tab";
    "##;
    let dites: Vec<_> = textes(source)
        .iter()
        .flat_map(|(ligne, texte)| touches(texte).into_iter().map(|t| (*ligne, t.to_owned())))
        .collect();
    let attendues = [(3, "Ctrl+W"), (3, "F5"), (4, "Suppr")];
    assert_eq!(dites, attendues.map(|(l, t)| (l, t.to_owned())));
}

#[test]
fn aucun_raccourci_ecrit_en_dur() {
    let racine = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut fichiers = Vec::new();
    sources(&racine.join("app/src"), &mut fichiers);
    sources(&racine.join("app/ui"), &mut fichiers);
    for paquet in fs::read_dir(racine.join("crates")).unwrap() {
        sources(&paquet.unwrap().path().join("src"), &mut fichiers);
    }
    assert!(fichiers.len() > 300, "{}", fichiers.len());
    let mut en_dur = Vec::new();
    for fichier in fichiers {
        let nom = fichier.strip_prefix(racine).unwrap().display().to_string();
        let nom = nom.replace('\\', "/");
        if EXEMPTS.contains(&&*nom) {
            continue;
        }
        let source = fs::read_to_string(&fichier).unwrap();
        // Les essais d'un fichier sont à sa fin.
        let source = source.split("\nmod tests {").next().unwrap();
        for (ligne, texte) in textes(source) {
            for touche in touches(&texte) {
                if FIXES_ICI.contains(&(&*nom, touche)) {
                    continue;
                }
                en_dur.push(format!("{nom}:{ligne} : {touche}"));
            }
        }
    }
    assert!(en_dur.is_empty(), "{en_dur:#?}");
}
