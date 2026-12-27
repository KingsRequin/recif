//! Le petit Récif de `tests/petits_exes.rs`. Son caractère est le mot écrit à la fin de son fichier :
//!
//! - `tient` : il prend la main, dit qu'il vit et attend qu'on l'arrête ;
//! - `meurt` : il sort en erreur aussitôt ;
//! - `tombe` : il dit qu'il vit, puis sort en erreur ;
//! - `muet` : il attend sans rien dire ;
//! - `casse` : il n'arrive même pas à se montrer.
//!
//! `--poser <recif.exe neuf>` en fait un veilleur, `--revenir` aussi, et `--reprendre` fait ce que fait un vrai Récif au
//! départ ; `--relire`, ce qu'il fait pour les scripts de publication. Quand il a la main, il écrit le fichier `ne`. `PETIT_RECIF` est la racine de son installation, `PETIT_RECIF_INSTANCE` le nom de son instance.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::mpsc;
use std::time::Duration;

use recif_pose::cles::CLES;
use recif_pose::epreuve;
use recif_pose::monde::{Comment, SAIT_POSER, Windows};
use recif_pose::veilleur::Chute;
use recif_pose::{Etats, Issue, Lieux, Prete, poser, reprendre, revenir};
use recif_sys::instance::{self, Demande};

/// Il ne survit jamais longtemps à l'essai qui l'a lancé.
const VIE: Duration = Duration::from_secs(90);

fn caractere() -> String {
    let octets = std::fs::read(std::env::current_exe().unwrap()).unwrap();
    let fin = String::from_utf8_lossy(&octets[octets.len() - 32..]).into_owned();
    fin.rsplit('#').next().unwrap_or_default().to_owned()
}

fn lieux(racine: &Path) -> Lieux {
    Lieux {
        programme: racine.join("programme"),
        maj: racine.join("maj"),
        etats: Some(Etats {
            dossier: racine.join("donnees"),
            noms: vec!["etat.json".into()],
        }),
        porte: None,
        cles: CLES.to_vec(),
        actuelle: "0.1.0".parse().unwrap(),
    }
}

fn vivre(nom: &str, lieux: &Lieux, tombe: bool) -> ExitCode {
    let Some(recepteur) = instance::prendre(nom).unwrap() else {
        return ExitCode::SUCCESS;
    };
    let (arreter, arret) = mpsc::channel();
    recepteur.recevoir(Box::new(move |demande, _| {
        if demande == Demande::Quitter {
            let _ = arreter.send(());
        }
    }));
    std::fs::write(lieux.maj.with_file_name("ne"), "").unwrap();
    epreuve::je_vis(lieux).unwrap();
    if tombe {
        std::thread::sleep(Duration::from_millis(500));
        return ExitCode::FAILURE;
    }
    let _ = arret.recv_timeout(VIE);
    epreuve::finie_proprement(lieux).unwrap();
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let caractere = caractere();
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let premier = arguments.first().map(String::as_str);
    if premier == Some(SAIT_POSER) {
        return ExitCode::from(u8::from(caractere == "casse"));
    }
    if let Some(code) = recif_pose::relecture::servir(std::env::args_os().skip(1)) {
        return code;
    }
    let lieux = lieux(&PathBuf::from(
        std::env::var_os("PETIT_RECIF").expect("PETIT_RECIF"),
    ));
    let nom = std::env::var("PETIT_RECIF_INSTANCE").expect("PETIT_RECIF_INSTANCE");
    let dire = |texte: &str| eprintln!("{texte}");
    let monde = Windows::nouveau(nom.clone(), None, Comment::EnFond, &dire);
    let issue = match premier {
        Some("--poser") => {
            let neuf = PathBuf::from(&arguments[1]);
            let version = "0.2.0".parse().unwrap();
            let prete = Prete::d_ici(version, &[neuf]).unwrap();
            // Comme une version téléchargée : elle peut être refusée.
            poser(
                &Prete {
                    locale: false,
                    ..prete
                },
                &lieux,
                &monde,
            )
        }
        Some("--revenir") => revenir(&lieux, &monde, Chute::TropDeChutes),
        Some("--reprendre") => {
            println!("{:?}", reprendre(&lieux));
            return ExitCode::SUCCESS;
        }
        _ => {
            return match &*caractere {
                "meurt" => ExitCode::FAILURE,
                "muet" => {
                    std::thread::sleep(VIE);
                    ExitCode::SUCCESS
                }
                autre => vivre(&nom, &lieux, autre == "tombe"),
            };
        }
    };
    println!("{issue:?}");
    ExitCode::from(u8::from(issue != Issue::Posee))
}
