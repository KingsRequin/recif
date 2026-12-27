//! Récif : l'exe relie les paquets du workspace à l'interface `recif-ui`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod ailleurs;
mod apercu;
mod barre_bas;
mod barre_laterale;
mod caches;
mod chemins_reels;
mod choix;
mod clavier;
mod contenu;
mod ecrivain;
mod essai;
mod etat;
mod etiquettes;
mod exterieur;
mod fenetre;
mod incidents;
mod jeux;
mod jour;
mod journal;
mod lancement;
mod liaison;
mod licences;
mod lien;
mod liste;
mod lots_coupes;
mod maj;
mod modeles;
mod navigation;
mod noms_jetes;
mod onglets_fermes;
mod ouvriers;
mod pages;
mod panneau;
mod pixels;
mod polices;
mod raccourcis;
mod recents;
mod registre;
mod reglages;
mod rendu;
mod sous_dossiers;
mod theme;
mod vie;
mod vues;
mod win_e;

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use maj::Depart;

fn main() -> ExitCode {
    let debut = Instant::now();
    // Celui qui demande veut savoir si ce programme démarre, et rien d'autre (R3004).
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == recif_pose::monde::SAIT_POSER)
    {
        return ExitCode::SUCCESS;
    }
    // De même, sans journal ni instance : les scripts de publication lui font relire une Release.
    if let Some(code) = recif_pose::relecture::servir(std::env::args_os().skip(1)) {
        return code;
    }
    // Un lecteur sans disque rend une erreur au lieu d'une boîte « Insérez un disque ».
    recif_sys::systeme::ignorer_les_erreurs_critiques();
    // Avant tout ce qui fait un Récif : l'enfant qui lit les PDF, la vidéo ou un RAR n'a ni journal, ni
    // réglages, ni instance, ni fenêtre à lui (R423, R437).
    let arguments = || std::env::args_os().skip(1);
    let servi =
        apercu::processus::servir(arguments()).or_else(|| exterieur::archives::servir(arguments()));
    let servi = servi.or_else(|| lien::installation::servir(arguments()));
    if let Some(servi) = servi {
        return match servi {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        };
    }
    let dossier = dossier_des_donnees(std::env::var_os("APPDATA"), recif_sys::dossiers::appdata);
    let niveau = journal::niveau_demande(std::env::var("RECIF_LOG").ok().as_deref());
    let (lancement, avertissements) = lancement::lire_lancement(std::env::args_os().skip(1));
    // Sans dossier de données, ou si son fil n'a pas pu naître, le journal va sur la sortie
    // d'erreur.
    let fichier_du_journal = lancement.nom_du_journal(&vie::nom::nom_de_l_instance());
    let garde_du_journal = dossier.as_ref().and_then(|d| {
        journal::demarrer(d.join(&fichier_du_journal), niveau)
            .inspect_err(|e| eprintln!("Journal impossible : {e}"))
            .ok()
    });
    journal::noter_les_paniques();
    // Ce que `recif-sys` ne peut rendre à personne (une panique dans un rappel) passe par le
    // même point que les incidents de l'appli.
    recif_sys::incidents::brancher(|texte| incidents::signaler(texte));
    softbuffer::signaler_les_copies_ratees(|texte| incidents::signaler(texte));
    for avertissement in avertissements {
        journal::avertissement(avertissement);
    }

    let prise = match maj::au_depart(&lancement) {
        Depart::Sortir => return ExitCode::SUCCESS,
        Depart::Continuer(prise) => prise,
    };
    match vie::lancer(lancement, prise, dossier, debut) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            let texte = format!("Récif s'arrête sur une erreur : {e}");
            journal::erreur(&texte);
            // Aussi sur la sortie d'erreur (sans journal, il vient d'y aller) : celui qui a
            // lancé un rendu ou un essai la lit. La version publiée n'a pas de console.
            if garde_du_journal.is_some() {
                eprintln!("{texte}");
            }
            ExitCode::FAILURE
        }
    }
}

/// `%APPDATA%\Recif` : réglages, état et journaux.
///
/// Sous `appdata` (la variable d'environnement), sinon sous le dossier que Windows connaît
/// (`connu`). Jamais un chemin relatif : il dépendrait du dossier d'où Récif est lancé ; sans
/// aucun des deux, `None` : les réglages par défaut, rien n'est écrit.
fn dossier_des_donnees(
    appdata: Option<OsString>,
    connu: impl FnOnce() -> Option<PathBuf>,
) -> Option<PathBuf> {
    let absolu = |d: &PathBuf| d.is_absolute();
    let dossier = appdata
        .map(PathBuf::from)
        .filter(absolu)
        .or_else(|| connu().filter(absolu))?;
    Some(dossier.join("Recif"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn donnees_sous_appdata_sinon_le_dossier_connu_sinon_nulle_part() {
        let connu = || Some(PathBuf::from(r"C:\Connu"));
        assert_eq!(
            dossier_des_donnees(Some(r"C:\Var".into()), connu),
            Some(PathBuf::from(r"C:\Var\Recif"))
        );
        // Variable absente, vide ou relative : le dossier connu.
        for variable in [None, Some("".into()), Some("relatif".into())] {
            assert_eq!(
                dossier_des_donnees(variable, connu),
                Some(PathBuf::from(r"C:\Connu\Recif"))
            );
        }
        assert_eq!(dossier_des_donnees(None, || None), None);
        assert_eq!(dossier_des_donnees(None, || Some("relatif".into())), None);
    }
}
