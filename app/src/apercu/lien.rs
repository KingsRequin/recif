//! Où mènent un lien cliqué dans un Markdown (R387, R393) et la cible d'un raccourci (R399) : le
//! disque se regarde sur un ouvrier, et rien ne se lance qu'une adresse ou un document sûr.

use std::fs::{self, Metadata};
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};

use recif_apercu::programme::Raccourci;
use recif_core::apercu::lien::{Lien, adresse_suivie, cible_du_lien};
use recif_core::citation::citer;
use recif_core::entree::attr;
use recif_sys::liste::chemin_etendu;

use crate::exterieur::Programme;

const PAS_D_ICI: &str = "Ce lien mène à un autre fichier : cherche-le dans la liste.";

/// Ce que fait un clic sur un lien, ou « Aller à la cible ».
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SuiteDuLien {
    /// Une adresse, ou un document avec son appli.
    Lancer(Programme),
    /// Ce fichier, ou ce dossier, se montre dans la liste.
    Montrer {
        chemin: PathBuf,
        /// Ses attributs caché et système : la liste peut ne pas le montrer (`attr::est_montre`).
        attributs: u32,
    },
    /// Rien n'est là : un avis le dit.
    Dire(String),
}

/// La suite du clic sur `lien`, écrit dans le fichier `document` ; `None` s'il ne mène nulle part
/// (R387). Regarde le disque, qui peut être lent : sur un ouvrier.
pub fn suite_du_lien(document: &Path, lien: &str) -> Option<SuiteDuLien> {
    let (chemin, s_ouvre) = match cible_du_lien(document, lien)? {
        Lien::Adresse(adresse) => {
            return Some(SuiteDuLien::Lancer(Programme::Adresse(adresse)));
        }
        Lien::Ouvrir(chemin) => (chemin, true),
        Lien::Montrer(chemin) => (chemin, false),
    };
    Some(match fs::metadata(chemin_etendu(&chemin)) {
        // Un dossier nommé « x.pdf » n'est pas un document.
        Ok(vu) if s_ouvre && !vu.is_dir() => SuiteDuLien::Lancer(Programme::Ouvrir(chemin)),
        Ok(vu) => montrer(chemin, &vu),
        Err(e) => introuvable("Le lien", &chemin, &e),
    })
}

/// Comme [`suite_du_lien`], d'un document venu d'un hôte distant : seule une adresse s'ouvre. Un chemin y désigne un fichier de cet
/// hôte, que Windows irait chercher sur ce PC, ou sur un partage que l'hôte a choisi.
pub fn suite_du_lien_d_ailleurs(document: &Path, lien: &str) -> Option<SuiteDuLien> {
    Some(match cible_du_lien(document, lien)? {
        Lien::Adresse(adresse) => SuiteDuLien::Lancer(Programme::Adresse(adresse)),
        Lien::Ouvrir(_) | Lien::Montrer(_) => SuiteDuLien::Dire(PAS_D_ICI.to_owned()),
    })
}

/// Vrai si `raccourci` mène quelque part où l'on peut aller : un chemin entier, ou une adresse
/// suivie. Ne regarde pas le disque.
pub fn a_une_cible(raccourci: &Raccourci) -> bool {
    match &raccourci.adresse {
        Some(adresse) => adresse_suivie(adresse).is_some(),
        None => cible_entiere(raccourci).is_some(),
    }
}

/// La suite de « Aller à la cible » : son adresse s'ouvre, son fichier ou son dossier se montre
/// dans la liste, jamais lancé. Regarde le disque, qui peut être absent : sur un ouvrier.
pub fn suite_de_la_cible(raccourci: &Raccourci) -> Option<SuiteDuLien> {
    if let Some(adresse) = &raccourci.adresse {
        return adresse_suivie(adresse).map(|a| SuiteDuLien::Lancer(Programme::Adresse(a)));
    }
    let cible = cible_entiere(raccourci)?;
    Some(match fs::metadata(chemin_etendu(cible)) {
        Ok(vu) => montrer(cible.to_path_buf(), &vu),
        Err(e) => introuvable("Le raccourci", cible, &e),
    })
}

fn montrer(chemin: PathBuf, vu: &Metadata) -> SuiteDuLien {
    let attributs = vu.file_attributes() & (attr::CACHE | attr::SYSTEME);
    SuiteDuLien::Montrer { chemin, attributs }
}

fn cible_entiere(raccourci: &Raccourci) -> Option<&Path> {
    raccourci.cible.as_deref().filter(|c| c.is_absolute())
}

/// L'avis d'une cible que le disque n'a pas rendue ; `quoi` y mène.
fn introuvable(quoi: &str, chemin: &Path, e: &io::Error) -> SuiteDuLien {
    let nom = chemin.file_name().unwrap_or(chemin.as_os_str());
    let nom = citer(&nom.to_string_lossy());
    SuiteDuLien::Dire(match e.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => {
            format!("{quoi} mène à {nom}, qui n'existe pas.")
        }
        _ => format!("{quoi} mène à {nom}, qui ne se lit pas ({e})."),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Quoi qu'écrive un hôte, son document ne fait ni ouvrir, ni montrer, ni chercher un fichier d'ici ou d'un partage.
    #[test]
    fn un_document_d_ailleurs_ne_designe_rien_d_ici() {
        let document = Path::new(r"C:\apercus\1\1\a.md");
        for lien in [
            "voisin.pdf",
            "voisin.exe",
            r"..\..\x.pdf",
            "../../../Windows/System32/calc.exe",
            "%2e%2e/%2e%2e/x.pdf",
            r"\\hote\partage\x.pdf",
            "//hote/partage/x.pdf",
            "%5C%5Chote%5Cpartage%5Cx.pdf",
            r"\\?\C:\x.pdf",
            r"C:\x.pdf",
            "file://hote/partage/x.pdf",
            "file:///C:/x.pdf",
            "ms-settings:about",
            "search-ms:query=a",
        ] {
            let suite = suite_du_lien_d_ailleurs(document, lien);
            assert!(matches!(suite, None | Some(SuiteDuLien::Dire(_))), "{lien}");
        }
        let suite = suite_du_lien_d_ailleurs(document, "https://exemple.invalid/");
        assert!(matches!(
            suite,
            Some(SuiteDuLien::Lancer(Programme::Adresse(_)))
        ));
    }
}
