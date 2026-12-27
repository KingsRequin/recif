//! Ce que Windows demande d'ouvrir, trié : à Récif les dossiers d'un disque, la corbeille et « Ce PC » ; le reste à
//! l'Explorateur.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Component, Path, Prefix};

use recif_sys::instance::{Quoi, unites_du_chemin};

use crate::ligne::nom_trompeur;
use crate::monde::{Genre, Monde, Silence};

const CORBEILLE: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";
const CE_PC: &str = "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}";

/// Ce que Récif montrera, ou `None` : à l'Explorateur.
pub fn pour_recif(monde: &dyn Monde, objet: &OsStr) -> Option<Quoi> {
    if let Some(quoi) = lieu_connu(objet).or_else(|| dossier_d_un_disque(monde, Path::new(objet))) {
        return Some(quoi);
    }
    if !est_du_shell(objet) {
        return None;
    }
    let resolu = monde.resoudre(objet).ok()?;
    match resolu.chemin {
        Some(chemin) => dossier_d_un_disque(monde, &chemin),
        None => lieu_connu(&resolu.nom),
    }
}

/// Vrai pour un objet que nomme le shell, et non un chemin.
fn est_du_shell(objet: &OsStr) -> bool {
    commence_par(objet, "shell:") || commence_par(objet, "::")
}

fn lieu_connu(nom: &OsStr) -> Option<Quoi> {
    let texte = nom.to_str()?;
    let nom = match texte.get(..6) {
        Some(debut) if debut.eq_ignore_ascii_case("shell:") => &texte[6..],
        _ => texte,
    };
    if nom.eq_ignore_ascii_case(CORBEILLE) {
        Some(Quoi::Corbeille)
    } else if nom.eq_ignore_ascii_case(CE_PC) {
        Some(Quoi::Depart)
    } else {
        None
    }
}

/// Un disque muet (il se réveille) compte : Récif, lui, sait l'attendre.
fn dossier_d_un_disque(monde: &dyn Monde, chemin: &Path) -> Option<Quoi> {
    let d_un_disque = matches!(
        chemin.components().next(),
        Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
    );
    if !d_un_disque || !chemin.is_absolute() || nom_trompeur(chemin) {
        return None;
    }
    let dossier = matches!(monde.genre(chemin), Genre::Dossier | Genre::Muet);
    dossier.then(|| Quoi::Dossier(unites_du_chemin(chemin)))
}

/// Les fichiers que l'Explorateur montre comme un dossier.
const CONTENANTS: [&str; 13] = [
    "zip",
    "cab",
    "7z",
    "rar",
    "tar",
    "gz",
    "tgz",
    "bz2",
    "xz",
    "zst",
    "library-ms",
    "search-ms",
    "searchconnector-ms",
];

/// Vrai si l'Explorateur, recevant cet objet, montrera un dossier : un autre fichier se lancerait.
pub fn se_montre(monde: &dyn Monde, objet: &OsStr) -> bool {
    if lieu_connu(objet).is_some()
        || commence_par(objet, "search-ms:")
        || commence_par(objet, "search:")
    {
        return true;
    }
    if est_du_shell(objet) {
        return match monde.resoudre(objet) {
            // Il peut nommer un programme : `shell:Downloads\x.exe`.
            Ok(resolu) => match resolu.chemin {
                Some(chemin) => chemin_se_montre(monde, &chemin),
                None => resolu.dossier,
            },
            Err(Silence::Inconnu) => false,
            // Nos clés sont celles des dossiers : « Ce PC » à sa place tromperait à coup sûr.
            Err(Silence::Muet) => true,
        };
    }
    chemin_se_montre(monde, Path::new(objet))
}

fn chemin_se_montre(monde: &dyn Monde, chemin: &Path) -> bool {
    if !chemin.is_absolute() {
        return false;
    }
    if nom_trompeur(chemin) {
        return false;
    }
    let contenant = chemin
        .extension()
        .is_some_and(|e| CONTENANTS.iter().any(|c| e.eq_ignore_ascii_case(c)));
    contenant || monde.genre(chemin) != Genre::Fichier
}

fn commence_par(objet: &OsStr, debut: &str) -> bool {
    let mut unites = objet.encode_wide();
    debut.bytes().all(|attendu| {
        let lue = unites.next().and_then(|unite| u8::try_from(unite).ok());
        lue.is_some_and(|lue| lue.eq_ignore_ascii_case(&attendu))
    })
}
