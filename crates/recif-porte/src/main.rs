//! La porte : le petit programme que visent les clés de Windows, posé hors du dossier d'installation (R1402). Elle
//! ouvre Claude Code ou Codex dans un dossier, passe à Récif les dossiers que Windows ouvre, rend à l'Explorateur ce que Récif
//! ne montre pas, et pose et retire ses propres clés. Sans console ; seuls les scripts lisent ses sorties.
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod cible;
mod gestes;
mod lien;
mod ligne;
mod monde;
mod ouvrir;
mod passage;

use std::io::{self, Write};
use std::process::ExitCode;

use ligne::Demande;
use monde::MondeDeWindows;
use recif_lien::choix;
use recif_lien::pose::Etat;

fn main() -> ExitCode {
    // Un lecteur sans disque rend une erreur au lieu d'une boîte « Insérez un disque ».
    recif_sys::systeme::ignorer_les_erreurs_critiques();
    let reussi = match ligne::lire(&ligne::brute()) {
        Demande::Assistant(assistant, dossier) => {
            gestes::ouvrir_l_assistant(&MondeDeWindows::ici(), assistant, dossier)
        }
        // Ne finit pas sans une fenêtre, même sur une panique.
        Demande::Ouvrir(objet) => ouvrir::ouvrir(&MondeDeWindows::ici(), objet.as_deref()),
        Demande::Choix => dite(write!(io::stdout(), "{}", choix::lignes())),
        Demande::Lier(geste, racine) => dite(lien::faire(geste, racine)),
        Demande::Etat(racine) => dite(lien::etat(racine).and_then(ecrire_l_etat)),
        Demande::Reglages(racine) => {
            dite(lien::reglages(racine).and_then(|lus| write!(io::stdout(), "{}", lus.lignes())))
        }
        Demande::Illisible => dite(Err(io::Error::other("demande illisible"))),
    };
    if reussi {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Un mot sans accent, que les scripts lisent.
fn ecrire_l_etat(etat: Etat) -> io::Result<()> {
    let mot = match etat {
        Etat::Eteint => "eteint",
        Etat::Allume => "allume",
        Etat::EnPartie => "en-partie",
        Etat::SansPorte => "sans-porte",
    };
    writeln!(io::stdout(), "{mot}")
}

/// Un échec se dit au script qui a lancé la porte.
fn dite(issue: io::Result<()>) -> bool {
    if let Err(erreur) = &issue {
        let _ = writeln!(io::stderr(), "{erreur}");
    }
    issue.is_ok()
}
