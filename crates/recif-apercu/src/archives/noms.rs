//! Les noms des entrées : décodés, puis mis sur une ligne qui ne trompe pas.

use std::borrow::Cow;

use recif_core::signes::sans_tromper;
use windows::Win32::Globalization::{
    CP_ACP, CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar, WC_NO_BEST_FIT_CHARS,
    WideCharToMultiByte,
};
use windows::core::{BOOL, PCSTR};

/// Les signes montrés d'un chemin, au plus : au-delà, son milieu s'abrège.
pub(super) const NOM_MAX: usize = 1_000;
/// Ce que garde sa fin (le nom du fichier).
const FIN_GARDEE: usize = 300;

/// La page de codes d'un nom qui n'est pas en UTF-8.
#[derive(Clone, Copy)]
pub(super) enum Page {
    /// Celle de la console (850 en France) : les zip de Windows.
    Oem,
    /// Celle des programmes (1252) : les vieux tar.
    Ansi,
}

/// Un nom en UTF-8 s'il en est, sinon dans `page`.
pub(super) fn decoder(octets: &[u8], page: Page) -> String {
    if let Ok(nom) = str::from_utf8(octets) {
        return nom.to_owned();
    }
    let page = match page {
        Page::Oem => CP_OEMCP,
        Page::Ansi => CP_ACP,
    };
    // Un octet donne une unité UTF-16 au plus, dans toutes les pages de codes.
    let mut large = vec![0_u16; octets.len()];
    // SAFETY: les deux tampons sont donnés avec leur longueur.
    let ecrites = unsafe {
        MultiByteToWideChar(
            page,
            MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0),
            octets,
            Some(&mut large),
        )
    };
    match usize::try_from(ecrites) {
        Ok(ecrites) if ecrites > 0 => String::from_utf16_lossy(&large[..ecrites]),
        _ => String::from_utf8_lossy(octets).into_owned(),
    }
}

/// `texte` dans la page de la console ; `None` si elle n'a pas tous ses signes.
pub(super) fn en_oem(texte: &str) -> Option<Vec<u8>> {
    let large: Vec<u16> = texte.encode_utf16().collect();
    // Une unité donne deux octets au plus dans les pages de la console, quatre dans celles d'Asie.
    let mut octets = vec![0; 4 * large.len()];
    let mut remplace = BOOL::default();
    // SAFETY: les deux tampons sont donnés avec leur longueur, et `remplace` vit le temps de l'appel.
    let ecrits = unsafe {
        WideCharToMultiByte(
            CP_OEMCP,
            WC_NO_BEST_FIT_CHARS,
            &large,
            Some(&mut octets),
            PCSTR::null(),
            Some(&raw mut remplace),
        )
    };
    octets.truncate(usize::try_from(ecrits).ok()?);
    (!octets.is_empty() && !remplace.as_bool()).then_some(octets)
}

/// Un chemin tel que la liste le montre : « / » pour séparateur, sans « ./ » devant, chaque signe
/// qui trompe l'œil remplacé par « � » (il se voit). « ../ » et les chemins absolus restent : c'est
/// ce qu'il faut voir avant d'extraire. `None` quand il n'en reste rien.
pub(super) fn nettoyer(nom: &str) -> Option<String> {
    let mut nom = nom;
    while let Some(suite) = nom.strip_prefix("./").or_else(|| nom.strip_prefix(".\\")) {
        nom = suite;
    }
    if nom.is_empty() || nom == "." {
        return None;
    }
    Some(sans_tromper(nom.replace('\\', "/")).into_owned())
}

/// Vrai si `chemin` s'abrège pour être montré.
pub(super) fn trop_long(chemin: &str) -> bool {
    chemin.len() > NOM_MAX && chemin.chars().count() > NOM_MAX
}

/// Le milieu de `chemin` abrégé au-delà de [`NOM_MAX`] signes.
pub(super) fn abreger(chemin: String) -> String {
    if !trop_long(&chemin) {
        return chemin;
    }
    let signes = chemin.chars().count();
    let debut = chemin.chars().take(NOM_MAX - FIN_GARDEE - 1);
    let fin = chemin.chars().skip(signes - FIN_GARDEE);
    debut.chain(['…']).chain(fin).collect()
}

/// La longueur de la racine d'un chemin absolu, son « / » compris : « / », « C:/ »,
/// « //serveur/partage/ ».
fn racine(chemin: &str) -> usize {
    if let Some(suite) = chemin.strip_prefix("//") {
        let fin = suite.match_indices('/').nth(1);
        return 2 + fin.map_or(suite.len(), |(i, _)| i + 1);
    }
    match chemin.as_bytes() {
        [b'/', ..] => 1,
        [lettre, b':', b'/', ..] if lettre.is_ascii_alphabetic() => 3,
        [lettre, b':', ..] if lettre.is_ascii_alphabetic() => 2,
        _ => 0,
    }
}

/// Ce qui identifie un dossier : son chemin sans « / » final, ni « // », ni « /./ ».
pub(super) fn canonique(chemin: &str) -> Cow<'_, str> {
    let (racine, suite) = chemin.split_at(racine(chemin));
    let suite = suite.trim_end_matches('/');
    let superflu = |morceau: &&str| matches!(*morceau, "" | ".");
    if !suite.split('/').any(|morceau| superflu(&morceau)) {
        return Cow::Borrowed(&chemin[..racine.len() + suite.len()]);
    }
    let utiles: Vec<&str> = suite.split('/').filter(|m| !superflu(m)).collect();
    Cow::Owned(racine.to_owned() + &utiles.join("/"))
}

/// Les dossiers qui contiennent `canonique`, du plus proche au plus lointain. Une racine n'en est
/// pas un, ni « .. », ni ce qui est au-dessus de lui.
pub(super) fn parents(canonique: &str) -> impl Iterator<Item = &str> {
    let racine = racine(canonique);
    std::iter::successors(parent(canonique, racine), move |chemin| {
        parent(chemin, racine)
    })
}

/// Le dossier qui contient `chemin`, dont la racine fait `racine` octets.
fn parent(chemin: &str, racine: usize) -> Option<&str> {
    let fin = chemin.rfind('/').filter(|&fin| fin >= racine)?;
    let parent = &chemin[..fin];
    (parent.rsplit('/').next() != Some("..")).then_some(parent)
}
