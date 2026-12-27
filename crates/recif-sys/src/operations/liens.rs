//! Les liens que Windows essaierait sans fin de copier, sourd à l'arrêt : leur cible n'a plus de dossier, ou n'en aura
//! plus quand leur tour viendra.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use recif_core::chemin::{CleDeChemin, sans_prefixe_etendu};
use windows::Win32::Foundation::ERROR_PATH_NOT_FOUND;

use crate::liste::chemin_etendu;

/// Au-delà, des liens tournent en rond.
const LIENS_AU_PLUS: usize = 8;

/// Vrai si la cible de `lien` n'a même plus de dossier, ou plus de disque. Une cible qui manque seule donne une erreur
/// ordinaire.
pub(super) fn est_casse(lien: &Path) -> bool {
    let lu = fs::metadata(chemin_etendu(lien));
    lu.is_err_and(|e| e.raw_os_error() == Some(ERROR_PATH_NOT_FOUND.0 as i32))
}

/// Les éléments d'un déplacement déjà acceptés : ils partent avant ceux qui suivent, et cassent leurs liens.
#[derive(Debug, Default)]
pub(super) struct PartisAvant {
    acceptes: Vec<PathBuf>,
    /// Combien d'`acceptes` sont déjà dans `dossiers` : le disque ne se lit que s'il y a un lien à vérifier.
    lus: usize,
    /// Les dossiers parmi eux, par leur chemin et par leur chemin réel.
    dossiers: HashMap<CleDeChemin, PathBuf>,
}

impl PartisAvant {
    pub(super) fn ajouter(&mut self, source: &Path) {
        self.acceptes.push(source.to_path_buf());
    }

    /// Celui dont le départ casserait `lien` : le chemin de sa cible, ou d'un lien suivi en route, y passe. Viser
    /// l'élément lui-même ne donnerait qu'une erreur ordinaire.
    pub(super) fn casse(&mut self, lien: &Path) -> Option<&Path> {
        if self.acceptes.is_empty() {
            return None;
        }
        self.lire();
        let mut lien = lien.to_path_buf();
        for _ in 0..LIENS_AU_PLUS {
            let vise = cible(&lien)?;
            let dossier = vise.parent()?;
            let mut chemins = dossier.ancestors().map(CleDeChemin::de).collect::<Vec<_>>();
            chemins.extend(reel(dossier).ancestors().map(CleDeChemin::de));
            if let Some(cle) = chemins.iter().find(|&cle| self.dossiers.contains_key(cle)) {
                return self.dossiers.get(cle).map(PathBuf::as_path);
            }
            lien = vise;
        }
        None
    }

    fn lire(&mut self) {
        for source in &self.acceptes[self.lus..] {
            if !fs::metadata(chemin_etendu(source)).is_ok_and(|vu| vu.is_dir()) {
                continue;
            }
            self.dossiers
                .insert(CleDeChemin::de(source), source.clone());
            // D'un lien, c'est le lien qui part, pas sa cible.
            if let (Some(dossier), Some(nom)) = (source.parent(), source.file_name()) {
                let cle = CleDeChemin::de(reel(dossier).join(nom));
                self.dossiers.insert(cle, source.clone());
            }
        }
        self.lus = self.acceptes.len();
    }
}

/// Où mène `lien`, en un pas ; `None` si ce n'en est pas un.
fn cible(lien: &Path) -> Option<PathBuf> {
    let vise = simple(fs::read_link(chemin_etendu(lien)).ok()?);
    std::path::absolute(reel(lien.parent()?).join(vise)).ok()
}

/// Le chemin de `dossier`, tous liens suivis, si le disque le dit.
fn reel(dossier: &Path) -> PathBuf {
    let lu = fs::canonicalize(chemin_etendu(dossier));
    lu.map_or_else(|_| dossier.to_path_buf(), simple)
}

fn simple(chemin: PathBuf) -> PathBuf {
    sans_prefixe_etendu(&chemin).unwrap_or(chemin)
}
