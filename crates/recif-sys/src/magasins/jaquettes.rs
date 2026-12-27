//! Les images que Steam garde de ses jeux : celle que l'utilisateur a choisie dans Steam, puis celle du magasin. Rien
//! ici ne décode une image. Chaque fonction lit un seul dossier : un sous-dossier peut être un lien vers un autre
//! disque, et se demande à part. Une image qui est elle-même un lien ne compte pas.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::fichiers::{Element, Fichiers};
use super::voies::dit_absent;

/// Les images du magasin, un dossier par jeu, sous celui de Steam.
pub(super) const CACHE: &str = r"appcache\librarycache";
/// Un dossier par compte, sous celui de Steam. Seuls les noms de ses images se lisent.
pub(super) const COMPTES: &str = "userdata";
/// Les images que ce compte a choisies, sous son dossier.
pub(super) const GRILLE: &str = r"config\grid";

/// Au plus ces comptes, et ces rangements d'un même jeu.
const DOSSIERS_MAX: usize = 64;
const EXTENSIONS: [&str; 4] = ["png", "jpg", "jpeg", "webp"];

/// Une image et sa date : entre deux, la plus récente est la plus grande.
pub(super) type Image = (SystemTime, PathBuf);

/// Ce que le magasin a dans le dossier d'un jeu.
#[derive(Default)]
pub(super) struct DuCache {
    /// `library_600x900.jpg`
    pub(super) image: Option<Image>,
    /// Sans elle, les dossiers à nom d'empreinte où les Steam récents rangent leurs images.
    pub(super) empreintes: Vec<OsString>,
}

pub(super) fn du_cache(fichiers: &dyn Fichiers, jeu: &Path) -> io::Result<DuCache> {
    let elements = lister(fichiers, jeu)?;
    let image = la_plus_recente(&elements, "library_600x900.jpg");
    let empreintes = match image {
        Some(_) => Vec::new(),
        None => dossiers(elements, |_| true),
    };
    Ok(DuCache { image, empreintes })
}

/// L'image d'un dossier à nom d'empreinte : `library_capsule.jpg`.
pub(super) fn de_l_empreinte(
    fichiers: &dyn Fichiers,
    empreinte: &Path,
) -> io::Result<Option<Image>> {
    let elements = lister(fichiers, empreinte)?;
    Ok(la_plus_recente(&elements, "library_capsule.jpg"))
}

/// Les noms des dossiers de compte.
pub(super) fn comptes(fichiers: &dyn Fichiers, comptes: &Path) -> io::Result<Vec<OsString>> {
    Ok(dossiers(lister(fichiers, comptes)?, est_un_numero))
}

/// Les images qu'un compte a choisies (`<jeu>p.png`), chacune avec son jeu.
pub(super) fn de_la_grille(
    fichiers: &dyn Fichiers,
    grille: &Path,
) -> io::Result<Vec<(String, Image)>> {
    let elements = lister(fichiers, grille)?.into_iter();
    let images = elements.filter_map(|e| Some((jeu_de_l_image(&e)?, (e.modifie, e.nom.into()))));
    Ok(images.collect())
}

/// Le contenu de ce dossier, vide s'il n'existe pas.
fn lister(fichiers: &dyn Fichiers, dossier: &Path) -> io::Result<Vec<Element>> {
    match fichiers.lister(dossier) {
        Err(erreur) if dit_absent(&erreur) => Ok(Vec::new()),
        lu => lu,
    }
}

fn dossiers(elements: Vec<Element>, garder: impl Fn(&str) -> bool) -> Vec<OsString> {
    let dossiers = elements.into_iter().filter(|e| e.est_dossier);
    let noms = dossiers.map(|e| e.nom);
    noms.filter(|nom| nom.to_str().is_some_and(&garder))
        .take(DOSSIERS_MAX)
        .collect()
}

fn la_plus_recente(elements: &[Element], nom: &str) -> Option<Image> {
    let images = elements.iter().filter(|e| est_une_image(e));
    let images = images.filter(|e| e.nom.eq_ignore_ascii_case(nom));
    images.map(|e| (e.modifie, PathBuf::from(&e.nom))).max()
}

/// Un fichier vide est un téléchargement coupé.
fn est_une_image(element: &Element) -> bool {
    !element.est_dossier && !element.est_lien && element.taille > 0
}

/// Le jeu dont c'est l'image en hauteur : `<jeu>p`. Les autres sont une bannière, un fond ou un logo.
fn jeu_de_l_image(element: &Element) -> Option<String> {
    let nom = element.nom.to_str()?.to_ascii_lowercase();
    let (nom, extension) = nom.rsplit_once('.')?;
    let jeu = nom.strip_suffix('p')?;
    let image = est_une_image(element) && EXTENSIONS.contains(&extension);
    (image && est_un_numero(jeu)).then(|| jeu.to_owned())
}

fn est_un_numero(texte: &str) -> bool {
    !texte.is_empty() && texte.bytes().all(|octet| octet.is_ascii_digit())
}
