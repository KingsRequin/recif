//! Ce qu'une ligne du journal dit d'un élément : où il est, et de quelle sorte, jamais son nom ni son dossier. Il
//! peut venir des Récents, de la corbeille ou d'une autre appli, et la ligne ne le sait pas toujours.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::chemin::lettre_du_chemin;

/// Une extension plus longue, ou d'autres signes que des lettres et des chiffres, peut être un morceau du nom.
const EXTENSION_MAX: usize = 10;

/// Le disque de `chemin`, ou « réseau ».
fn lieu(chemin: &Path) -> String {
    lettre_du_chemin(chemin).map_or_else(|| "réseau".to_owned(), |lettre| format!("{lettre}:"))
}

/// Un dossier, ou un élément dont on ne sait pas s'il en est un : `C:\…`.
pub fn dossier(chemin: &Path) -> String {
    format!(r"{}\…", lieu(chemin))
}

/// Un fichier : `C:\…\*.jpg`.
pub fn fichier(chemin: &Path) -> String {
    let extension = chemin.extension().and_then(|e| e.to_str());
    let connue =
        |e: &&str| e.len() <= EXTENSION_MAX && e.chars().all(|c| c.is_ascii_alphanumeric());
    match extension.filter(connue) {
        Some(extension) => format!(r"{}\*.{extension}", dossier(chemin)),
        None => format!(r"{}\*", dossier(chemin)),
    }
}

/// Plusieurs éléments : leur nombre, et où ils sont.
pub fn elements(chemins: &[PathBuf]) -> String {
    let lieux: BTreeSet<_> = chemins.iter().map(|c| dossier(c)).collect();
    let lieux: Vec<_> = lieux.into_iter().collect();
    format!("{} × {}", chemins.len(), lieux.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ni_nom_ni_dossier() {
        for (chemin, attendu) in [
            (r"C:\Users\Moi\photo.JPG", r"C:\…\*.JPG"),
            (r"\\?\d:\a.txt", r"D:\…\*.txt"),
            (r"\\serveur\partage\a.txt", r"réseau\…\*.txt"),
            (r"C:\Lettre à M. Dupont", r"C:\…\*"),
            (r"C:\bail.appartementdemarie", r"C:\…\*"),
            (r"C:\sans extension", r"C:\…\*"),
        ] {
            assert_eq!(fichier(Path::new(chemin)), attendu, "{chemin}");
        }
        assert_eq!(dossier(Path::new(r"E:\Jean.Dupont")), r"E:\…");
        assert_eq!(
            elements(&[r"C:\a".into(), r"C:\b.txt".into(), r"\\serveur\p".into(),]),
            r"3 × C:\…, réseau\…"
        );
    }
}
