//! Les dossiers que donnent les magasins. Un chemin qui en sort est entier, sur un disque à lettre, sans `..` ;
//! ni partage, ni forme longue (`\\?\`), qu'aucun magasin n'écrit.

use std::path::{Path, PathBuf};

use crate::chemin::rebaser;
use crate::noms::verifier_nom;

/// Le plus long chemin de Windows : plus long, il ne vaut pas la peine d'être lu.
const LONGUEUR_MAX: usize = 32_767;

/// Un chemin entier (`d:/Jeux/Phare/`, avec ou sans guillemets autour), remis comme Windows l'écrit.
pub(super) fn chemin_entier(texte: &str) -> Option<PathBuf> {
    // Seule l'espace ordinaire : une autre, à la fin, fait partie du nom.
    let texte = texte.trim_matches(' ');
    let texte = (texte.strip_prefix('"'))
        .and_then(|t| t.strip_suffix('"'))
        .unwrap_or(texte);
    let (disque, suite) = texte.split_once(':')?;
    let &[lettre] = disque.as_bytes() else {
        return None;
    };
    // `D:Phare` part du dossier courant du disque.
    if !lettre.is_ascii_alphabetic() || !suite.starts_with(['\\', '/']) {
        return None;
    }
    let racine = format!(r"{}:\", char::from(lettre.to_ascii_uppercase()));
    poser(racine, suite)
}

/// Le dossier d'un jeu : un chemin entier, qui n'est pas la racine d'un disque.
pub(super) fn dossier_de_jeu(texte: &str) -> Option<PathBuf> {
    chemin_entier(texte).filter(|chemin| chemin.parent().is_some())
}

/// Un chemin à poser sous un dossier connu, dont il ne sort pas.
pub(super) fn chemin_relatif(texte: &str) -> Option<PathBuf> {
    poser(String::new(), texte).filter(|chemin| !chemin.as_os_str().is_empty())
}

/// Ce programme, s'il est un `.exe` de `dossier` ou d'un de ses sous-dossiers.
pub(super) fn exe_du_dossier(programme: PathBuf, dossier: &Path) -> Option<PathBuf> {
    let est_un_exe = (programme.extension()).is_some_and(|fin| fin.eq_ignore_ascii_case("exe"));
    let est_dedans = rebaser(programme.parent()?, dossier, dossier).is_some();
    (est_un_exe && est_dedans).then_some(programme)
}

/// Le programme d'un `DisplayIcon` du registre (`"D:\Jeux\Phare\phare.exe",0`), s'il est dans ce dossier.
pub(super) fn exe_d_une_icone(icone: &str, dossier: &Path) -> Option<PathBuf> {
    let sans_rang = icone.rsplit_once(',').filter(|(_, rang)| {
        let chiffres = rang.trim().trim_start_matches('-');
        chiffres.bytes().all(|o| o.is_ascii_digit())
    });
    let chemin = sans_rang.map_or(icone, |(chemin, _)| chemin);
    exe_du_dossier(chemin_entier(chemin)?, dossier)
}

/// Un seul nom, sans aucune barre.
pub(super) fn nom_simple(texte: &str) -> Option<&str> {
    // Windows ôte lui-même ces fins ; `..` et `.. ` n'y laissent rien.
    let nom = texte.trim_end_matches(['.', ' ']);
    verifier_nom(nom).ok().map(|()| nom)
}

/// Ajoute à `chemin` chaque nom de `suite` ; `None` si l'un d'eux n'en est pas un. Des barres de suite n'en
/// font qu'une, comme pour Windows.
fn poser(mut chemin: String, suite: &str) -> Option<PathBuf> {
    if suite.len() > LONGUEUR_MAX {
        return None;
    }
    for nom in suite.split(['\\', '/']).filter(|nom| !nom.is_empty()) {
        if !chemin.is_empty() && !chemin.ends_with('\\') {
            chemin.push('\\');
        }
        chemin.push_str(nom_simple(nom)?);
    }
    Some(chemin.into())
}

#[cfg(test)]
mod tests;
