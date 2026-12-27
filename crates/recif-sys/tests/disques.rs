//! Tests des disques : la vraie liste (C: existe). Un volume qui ne répond pas est essayé dans
//! `src/disques/tests.rs`.

use std::time::Duration;

use recif_sys::disques::{GenreDisque, espace, lister_disques};
use windows::Win32::Storage::FileSystem::GetLogicalDrives;

/// Un poste chargé répond quand même avant : contre un blocage seulement.
const GARDE_FOU: Duration = Duration::from_secs(30);

#[test]
fn le_disque_c_est_liste_avec_son_espace() {
    let disques = lister_disques(GARDE_FOU);
    let c = disques.iter().find(|d| d.lettre == 'C').expect("disque C");
    assert!(c.joignable);
    assert!(c.libre > 0, "libre = {}", c.libre);
    assert!(c.total > c.libre, "total {} libre {}", c.total, c.libre);
    assert_eq!(c.genre, GenreDisque::Fixe);
}

#[test]
fn la_liste_est_triee_par_lettre() {
    let disques = lister_disques(GARDE_FOU);
    let lettres: Vec<char> = disques.iter().map(|d| d.lettre).collect();
    let mut triees = lettres.clone();
    triees.sort_unstable();
    assert_eq!(lettres, triees);
}

#[test]
fn espace_de_c_et_d_une_lettre_absente() {
    let (total, libre) = espace('C').expect("espace de C:");
    assert!(total > libre && libre > 0);
    // Lettre sans volume (choisie parmi celles que Windows ne connaît pas) : pas de réponse,
    // pas de blocage.
    // SAFETY: appel sans paramètre.
    let presentes = unsafe { GetLogicalDrives() };
    let absente = ('D'..='Z')
        .rev()
        .find(|&l| presentes & (1 << (l as u32 - 'A' as u32)) == 0)
        .expect("toutes les lettres de D: à Z: sont prises");
    assert_eq!(espace(absente), None, "{absente}:");
}
