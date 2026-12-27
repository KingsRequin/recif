//! Le temps et la mémoire d'un modèle de 1 000, 10 000, 200 000 et 2 000 000 de triangles, dans chaque
//! format, chacun dans un processus à part. À lancer à la main :
//! `cargo test -p recif-apercu --release -j 1 -- --ignored mesures_des_modeles --nocapture`
//! (ou `dix_modeles_de_suite`).

use std::fmt::Write as _;
use std::io::{BufWriter, Write as _};
use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

use super::*;
use crate::image::tests::mesures::memoire;

const MESURE: &str = "modele3d::tests::mesures::mesurer_un_modele";

/// Un tore bosselé de `2 × n × m` triangles ; ses sommets sont tous différents.
fn point(i: usize, j: usize, (n, m): (usize, usize)) -> [f32; 3] {
    let (u, v) = (
        (i % n) as f32 / n as f32 * std::f32::consts::TAU,
        (j % m) as f32 / m as f32 * std::f32::consts::TAU,
    );
    let petit = 10.0 + 0.6 * (9.0 * u).sin() * (7.0 * v).cos();
    let r = 30.0 + petit * v.cos();
    [r * u.cos(), r * u.sin(), petit * v.sin()]
}

fn ecrire(chemin: &Path, triangles: usize) {
    let m = ((triangles / 8) as f64).sqrt() as usize;
    let n = triangles / 2 / m;
    let taille = (n, m);
    let mut sortie = BufWriter::new(std::fs::File::create(chemin).unwrap());
    let nom = chemin.file_name().unwrap().to_string_lossy().into_owned();
    if nom.ends_with(".obj") {
        let mut texte = String::new();
        for i in 0..n {
            for j in 0..m {
                let [x, y, z] = point(i, j, taille);
                writeln!(texte, "v {x} {y} {z}").unwrap();
            }
        }
        for i in 0..n {
            for j in 0..m {
                let s = |i: usize, j: usize| (i % n) * m + j % m + 1;
                let (a, b, c, d) = (s(i, j), s(i + 1, j), s(i + 1, j + 1), s(i, j + 1));
                writeln!(texte, "f {a} {b} {c} {d}").unwrap();
            }
        }
        sortie.write_all(texte.as_bytes()).unwrap();
        return;
    }
    // « soupe » : aucun sommet partagé, le pire de la table des sommets.
    let soupe = nom.starts_with("soupe");
    sortie.write_all(&[b' '; 80]).unwrap();
    sortie
        .write_all(&((2 * n * m) as u32).to_le_bytes())
        .unwrap();
    let mut rang = 0;
    for i in 0..n {
        for j in 0..m {
            let s = |i, j| point(i, j, taille);
            let (a, b, c, d) = (s(i, j), s(i + 1, j), s(i + 1, j + 1), s(i, j + 1));
            for mut triangle in [[a, b, c], [a, c, d]] {
                if soupe {
                    for sommet in &mut triangle {
                        rang += 1;
                        sommet[0] += rang as f32 * 1e-5;
                    }
                }
                let mut fiche = [0; 50];
                let octets = triangle.iter().flatten().flat_map(|c| c.to_le_bytes());
                for (case, octet) in fiche[12..48].iter_mut().zip(octets) {
                    *case = octet;
                }
                sortie.write_all(&fiche).unwrap();
            }
        }
    }
}

#[test]
#[ignore = "une mesure : à lancer à la main, en release"]
fn mesures_des_modeles() {
    let dossier = tempfile::tempdir().unwrap();
    for (nom, triangles) in [
        // Autant que le tore des rendus.
        ("tore.stl", 1_024),
        ("a.stl", 10_000),
        ("b.stl", 200_000),
        ("c.stl", 1_999_998),
        ("soupe.stl", 1_999_998),
        ("d.obj", 1_999_998),
    ] {
        let chemin = dossier.path().join(nom);
        ecrire(&chemin, triangles);
        let sortie = Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", MESURE, "--nocapture"])
            .env("RECIF_MODELE", &chemin)
            .output()
            .unwrap();
        let texte = String::from_utf8_lossy(&sortie.stdout);
        assert!(sortie.status.success(), "{texte}");
        for ligne in texte.lines().filter(|l| l.starts_with("mesure")) {
            println!("{ligne}");
        }
    }
}

#[test]
#[ignore = "lancé par mesures_des_modeles"]
fn mesurer_un_modele() {
    let Some(chemin) = std::env::var_os("RECIF_MODELE").map(PathBuf::from) else {
        return;
    };
    let (avant, _) = memoire();
    let debut = Instant::now();
    let modele = lire_modele(&chemin, &jeton()).unwrap();
    let lecture = debut.elapsed().as_millis();
    let (garde, pointe) = memoire();
    let nom = chemin.file_name().unwrap().to_string_lossy();
    println!(
        "mesure : {nom}, {modele:?} lu en {lecture} ms ; mémoire {avant} Mo avant, {pointe} au plus \
         haut, {garde} gardés"
    );
    let teintes = Teintes {
        matiere: [172, 200, 50],
    };
    for (cadre, zoom) in [
        ((1000, 1000), 1.0),
        ((1000, 1000), 4.0),
        ((3700, 2000), 1.0),
    ] {
        for finesse in [Finesse::Nette, Finesse::Rapide] {
            let mut durees: Vec<f64> = (0..12)
                .map(|i| {
                    let pose = Pose {
                        lacet_deg: 30.0 * i as f32,
                        tangage_deg: 20.0,
                        zoom,
                    };
                    let debut = Instant::now();
                    dessiner(&modele, pose, cadre, finesse, teintes, &jeton()).unwrap();
                    debut.elapsed().as_secs_f64() * 1000.0
                })
                .collect();
            durees.sort_by(f64::total_cmp);
            println!(
                "mesure :   {cadre:?} zoom {zoom} {finesse:?} : {:.1} ms (médiane), {:.1} au pire",
                durees[6], durees[11]
            );
        }
    }
    let (_, pointe) = memoire();
    drop(modele);
    let (reste, _) = memoire();
    println!("mesure :   au plus haut {pointe} Mo, {reste} Mo une fois lâché");
}

/// Dix gros modèles l'un après l'autre dans le même processus, comme on parcourt un dossier : ce qui
/// reste une fois chacun lâché ne doit pas grossir.
#[test]
#[ignore = "une mesure : à lancer à la main, seule, en release"]
fn dix_modeles_de_suite() {
    let dossier = tempfile::tempdir().unwrap();
    let noms = ["c.stl", "soupe.stl", "d.obj"].map(|nom| dossier.path().join(nom));
    for nom in &noms {
        ecrire(nom, 1_999_998);
    }
    let teintes = Teintes {
        matiere: [172, 200, 50],
    };
    println!("mesure : {} Mo avant", memoire().0);
    for (rang, chemin) in noms.iter().cycle().take(10).enumerate() {
        // Un fil neuf chaque fois serait trop favorable : le pilote garde les siens.
        let modele = lire_modele(chemin, &jeton()).unwrap();
        for i in 0..5 {
            let pose = Pose {
                lacet_deg: 30.0 * i as f32,
                tangage_deg: 20.0,
                zoom: 1.0,
            };
            for finesse in [Finesse::Nette, Finesse::Rapide] {
                dessiner(&modele, pose, (1000, 1000), finesse, teintes, &jeton()).unwrap();
            }
        }
        let tenu = memoire().0;
        drop(modele);
        let nom = chemin.file_name().unwrap().to_string_lossy();
        let reste = memoire().0;
        println!(
            "mesure : {} {nom} : {tenu} Mo montré, {reste} Mo une fois lâché",
            rang + 1
        );
    }
}
