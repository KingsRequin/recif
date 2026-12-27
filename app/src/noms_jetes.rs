//! Le nom d'origine des éléments jetés que Récif a coupés, copiés ou fait glisser : ils arrivent sous ce nom, et non
//! sous celui de leur contenu `$R…`. Retenu ici, sur le fil de l'interface, pour savoir ce qu'une opération touchera
//! sans lire leur fiche. Celui d'un élément coupé avant le démarrage de Récif n'y est pas.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use recif_core::chemin::CleDeChemin;

thread_local! {
    static NOMS: RefCell<HashMap<CleDeChemin, OsString>> = RefCell::default();
}

/// `chemins` s'appelaient `noms`, dans le même ordre ; aucun nom, ailleurs qu'à la corbeille.
pub fn retenir(chemins: &[PathBuf], noms: &[OsString]) {
    let paires = chemins
        .iter()
        .map(CleDeChemin::de)
        .zip(noms.iter().cloned());
    NOMS.with_borrow_mut(|connus| connus.extend(paires));
}

/// Le nom sous lequel `source` arrive dans un autre dossier.
pub fn nom_d_arrivee(source: &Path) -> Option<OsString> {
    let connu = NOMS.with_borrow(|connus| match connus.is_empty() {
        true => None,
        false => connus.get(&CleDeChemin::de(source)).cloned(),
    });
    connu.or_else(|| source.file_name().map(OsString::from))
}
