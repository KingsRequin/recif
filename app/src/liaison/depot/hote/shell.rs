//! La cible du shell d'un dossier : elle reçoit les données qui ne sont pas des fichiers.

use std::mem;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use recif_core::depot::EffetsDepot;
use recif_sys::depot::{CibleDuShell, IDataObject};

use super::HoteDepot;
use crate::liaison::depot::decision::Pointeur;

/// La cible du shell d'un dossier, vue par l'hôte ([`CibleDuShell`] ; les essais ont la leur).
pub(in crate::liaison::depot) trait Shell {
    /// Le glissé entre ; `None` si le shell le refuse (rien à quitter).
    fn entrer(
        &self,
        donnees: &IDataObject,
        hwnd: Option<isize>,
        p: Pointeur,
    ) -> Option<EffetsDepot>;
    fn survoler(&self, hwnd: Option<isize>, p: Pointeur) -> EffetsDepot;
    fn quitter(&self);
    fn deposer(&self, donnees: &IDataObject, hwnd: Option<isize>, p: Pointeur) -> EffetsDepot;
}

impl Shell for CibleDuShell {
    fn entrer(
        &self,
        donnees: &IDataObject,
        hwnd: Option<isize>,
        p: Pointeur,
    ) -> Option<EffetsDepot> {
        CibleDuShell::entrer(self, donnees, hwnd, p.x, p.y, p.touches, p.permis)
    }

    fn survoler(&self, hwnd: Option<isize>, p: Pointeur) -> EffetsDepot {
        CibleDuShell::survoler(self, hwnd, p.x, p.y, p.touches, p.permis)
    }

    fn quitter(&self) {
        CibleDuShell::quitter(self);
    }

    fn deposer(&self, donnees: &IDataObject, hwnd: Option<isize>, p: Pointeur) -> EffetsDepot {
        CibleDuShell::deposer(self, donnees, hwnd, p.x, p.y, p.touches, p.permis)
    }
}

/// Prépare la cible du shell d'un dossier pour la fenêtre `hwnd`.
pub(in crate::liaison::depot) type PreparerShell =
    Box<dyn Fn(&Path, Option<isize>) -> Option<Rc<dyn Shell>>>;

/// Le dossier visé par des données du shell, et sa cible, si le glissé a pu y entrer.
pub(super) struct ShellVise {
    pub(super) dossier: PathBuf,
    pub(super) entree: Option<Rc<dyn Shell>>,
    /// Ce qu'elle a dit au dernier survol : le tic du défilement le garde, sans l'appeler.
    pub(super) effet: EffetsDepot,
}

impl HoteDepot {
    /// Des données sans fichiers sur `dossier` : la cible du shell de ce dossier décide. Elle
    /// se prépare quand le dossier visé change, et l'ancienne voit le glissé sortir ; elle
    /// n'est gardée que si le glissé a pu y entrer. Tous ses appels se font hors emprunt.
    pub(super) fn par_le_shell(
        &self,
        tour: u64,
        donnees: &IDataObject,
        dossier: Option<&Path>,
        p: Pointeur,
    ) -> EffetsDepot {
        let hwnd = self.hwnd.get();
        let Some((ancien, meme)) = self.avec_glisse(|g| {
            let meme = g
                .shell
                .as_ref()
                .is_some_and(|s| Some(s.dossier.as_path()) == dossier);
            if meme {
                (None, Some(g.shell.as_ref().and_then(|s| s.entree.clone())))
            } else {
                (g.shell.take(), None)
            }
        }) else {
            return EffetsDepot::AUCUN;
        };
        if let Some(cible) = ancien.and_then(|s| s.entree) {
            cible.quitter();
        }
        let (effet, vise) = match meme {
            Some(Some(cible)) => (cible.survoler(hwnd, p), None),
            Some(None) => (EffetsDepot::AUCUN, None),
            None => {
                let entree = dossier
                    .and_then(|d| (self.preparer_shell)(d, hwnd))
                    .and_then(|cible| Some((cible.entrer(donnees, hwnd, p)?, cible)));
                let effet = entree.as_ref().map_or(EffetsDepot::AUCUN, |(e, _)| *e);
                let vise = dossier.map(|d| ShellVise {
                    dossier: d.to_path_buf(),
                    entree: entree.map(|(_, cible)| cible),
                    effet,
                });
                (effet, vise)
            }
        };
        // Rangée si le glissé est le même ; sinon (fini pendant un appel), la cible où il vient
        // d'entrer le voit sortir.
        let ecarte = match vise {
            Some(vise) if self.tour.get() == tour => {
                let mut vise = Some(vise);
                self.avec_glisse(|g| mem::replace(&mut g.shell, vise.take()))
                    .flatten()
                    .or(vise)
            }
            vise => vise,
        };
        if let Some(cible) = ecarte.and_then(|s| s.entree) {
            cible.quitter();
        }
        self.avec_glisse(|g| {
            if let Some(s) = g.shell.as_mut() {
                s.effet = effet;
            }
        });
        effet
    }
}
