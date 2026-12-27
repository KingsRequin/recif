//! Ce que des dossiers partis ou renommés par une salve font des fichiers d'une vue à plat.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::Path;

use recif_core::entree::{Entree, nom_seul, sous_dossier};
use recif_sys::surveillance::Changement;

#[cfg(test)]
thread_local! {
    /// Combien de fois un dossier a été cherché parmi ceux qui sont partis.
    pub static REGARDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Les dossiers partis ou renommés par une salve, chacun sous son nom de ce moment-là.
#[derive(Default)]
pub(super) struct Deplaces {
    /// Le rang de chaque départ dans la salve, et son nouveau nom ; `None` s'il est parti.
    par_nom: HashMap<OsString, Vec<(usize, Option<OsString>)>>,
    pub(super) combien: usize,
}

/// Ce que devient un dossier.
pub(super) enum Suite {
    Reste,
    Parti,
    Devient(OsString),
}

/// Des dossiers déplacés, et ce qu'ils font du dossier lu, déjà cherché.
pub(in crate::panneau) struct Emportes<'a> {
    pub(super) destins: Destins,
    pub(super) deplaces: &'a Deplaces,
}

impl Emportes<'_> {
    /// Voir [`Destins::emporter`], pour les entrées de tout le dossier.
    pub(in crate::panneau) fn du_dossier(
        &self,
        entrees: &mut Vec<Entree>,
        suivre: &mut dyn FnMut(&OsStr, &OsStr),
    ) {
        self.destins.emporter(entrees, suivre);
    }

    /// Le même, pour celles que la recherche en montre.
    pub(in crate::panneau) fn d_une_liste(
        &self,
        entrees: &mut Vec<Entree>,
        suivre: &mut dyn FnMut(&OsStr, &OsStr),
    ) {
        Destins::nouveaux(entrees, self.deplaces).emporter(entrees, suivre);
    }
}

impl Deplaces {
    pub(super) fn noter(&mut self, ancien: OsString, nouveau: Option<OsString>) {
        let departs = self.par_nom.entry(ancien).or_default();
        departs.push((self.combien, nouveau));
        self.combien += 1;
    }

    /// Le premier départ, à partir du rang `depuis`, du dossier `dossier` ou d'un de ceux qui le
    /// contiennent : son rang, le nom d'alors et le nouveau.
    fn prochain<'a>(
        &'a self,
        dossier: &'a OsStr,
        depuis: usize,
    ) -> Option<(usize, &'a OsStr, Option<&'a OsStr>)> {
        std::iter::successors(Some(dossier), |&dossier| sous_dossier(dossier))
            .filter_map(|dossier| {
                #[cfg(test)]
                REGARDS.set(REGARDS.get() + 1);
                let departs = self.par_nom.get(dossier)?;
                let premier = departs.partition_point(|&(rang, _)| rang < depuis);
                let (rang, nouveau) = departs.get(premier)?;
                Some((*rang, dossier, nouveau.as_deref()))
            })
            .min_by_key(|&(rang, ..)| rang)
    }

    /// Ce que devient `dossier`, là au rang `depuis` de la salve, une fois tous les départs faits.
    pub(super) fn suite(&self, dossier: &OsStr, mut depuis: usize) -> Suite {
        let mut devenu: Option<OsString> = None;
        loop {
            let courant = devenu.as_deref().unwrap_or(dossier);
            let Some((rang, ancien, nouveau)) = self.prochain(courant, depuis) else {
                return devenu.map_or(Suite::Reste, Suite::Devient);
            };
            let Some(nouveau) = nouveau else {
                return Suite::Parti;
            };
            devenu = Some(rebaser(courant, ancien, nouveau));
            depuis = rang + 1;
        }
    }
}

/// Ce que des dossiers partis ou renommés font de chacune des entrées d'une liste.
pub(super) struct Destins {
    /// Ce que devient chaque dossier de la liste.
    suites: Vec<Suite>,
    /// Pour chaque entrée, le rang de son dossier dans `suites`.
    rangs: Vec<usize>,
    /// Combien d'entrées s'en vont ou changent de nom.
    pub(super) touches: usize,
    /// Un dossier a pris le nom d'un autre de la liste.
    pub(super) croises: bool,
}

impl Destins {
    /// Chaque dossier ne se suit qu'une fois, quel que soit le nombre de ses fichiers.
    pub(super) fn nouveaux(entrees: &[Entree], deplaces: &Deplaces) -> Self {
        let mut connus: HashMap<&OsStr, usize> = HashMap::new();
        let mut destins = Self {
            suites: Vec::new(),
            rangs: Vec::with_capacity(entrees.len()),
            touches: 0,
            croises: false,
        };
        for entree in entrees {
            let dossier = sous_dossier(&entree.nom).unwrap_or_default();
            let rang = *connus.entry(dossier).or_insert_with(|| {
                destins.suites.push(deplaces.suite(dossier, 0));
                destins.suites.len() - 1
            });
            destins.rangs.push(rang);
            destins.touches += usize::from(!matches!(destins.suites[rang], Suite::Reste));
        }
        destins.croises = (destins.suites.iter())
            .any(|suite| matches!(suite, Suite::Devient(d) if connus.contains_key(d.as_os_str())));
        destins
    }

    /// Vrai si un fichier prend, avec son dossier, le nom qu'un autre laisse de même.
    fn echange(&self, entrees: &[Entree]) -> bool {
        // Il faut un dossier qui prenne le nom d'un autre : rare, et vite dit.
        if !self.croises {
            return false;
        }
        let devenus = entrees
            .iter()
            .zip(&self.rangs)
            .filter_map(|(entree, &rang)| {
                let Suite::Devient(dossier) = &self.suites[rang] else {
                    return None;
                };
                Some((entree.nom.as_os_str(), dans(dossier, &entree.nom)))
            });
        let (anciens, nouveaux): (HashSet<&OsStr>, Vec<OsString>) = devenus.unzip();
        nouveaux.iter().any(|nom| anciens.contains(nom.as_os_str()))
    }

    /// Parmi les entrées choisies, celles qui s'en vont avec leur dossier, ou qu'on ne suit pas : leur
    /// choix irait à un autre fichier, arrivé sous leur nom dans la même salve.
    pub(super) fn choix_perdus(
        &self,
        entrees: &[Entree],
        choisie: impl Fn(&OsStr) -> bool,
    ) -> Vec<OsString> {
        let echange = self.echange(entrees);
        (entrees.iter().zip(&self.rangs))
            .filter(|&(entree, &rang)| match self.suites[rang] {
                Suite::Reste => false,
                Suite::Parti => choisie(&entree.nom),
                Suite::Devient(_) => echange && choisie(&entree.nom),
            })
            .map(|(entree, _)| entree.nom.clone())
            .collect()
    }

    /// Emporte les entrées de la liste ; chaque ancien nom et le nouveau vont à `suivre`.
    pub(super) fn emporter(
        &self,
        entrees: &mut Vec<Entree>,
        suivre: &mut dyn FnMut(&OsStr, &OsStr),
    ) {
        let mut rangs = self.rangs.iter();
        entrees.retain_mut(
            |entree| match rangs.next().map(|&rang| &self.suites[rang]) {
                None | Some(Suite::Reste) => true,
                Some(Suite::Parti) => false,
                Some(Suite::Devient(dossier)) => {
                    let nouveau = dans(dossier, &entree.nom);
                    suivre(&entree.nom, &nouveau);
                    entree.nom = nouveau;
                    true
                }
            },
        );
    }

    /// Le départ ou le nouveau nom de chacune des entrées touchées ; celle d'un fichier renommé rejoint
    /// `lus`. Les départs d'abord : un dossier a pu prendre le nom d'un autre, parti. Deux dossiers qui
    /// ont échangé leurs noms : tous leurs fichiers s'en vont, plutôt que de risquer un choix qui passe
    /// d'un fichier à l'autre.
    pub(super) fn changements(
        &self,
        entrees: &[Entree],
        lus: &mut HashMap<OsString, Entree>,
    ) -> Vec<Changement> {
        let mut partis: Vec<&OsStr> = Vec::new();
        let mut renommes: Vec<(&Entree, OsString)> = Vec::new();
        for (entree, &rang) in entrees.iter().zip(&self.rangs) {
            match &self.suites[rang] {
                Suite::Reste => {}
                Suite::Parti => partis.push(&entree.nom),
                Suite::Devient(dossier) => renommes.push((entree, dans(dossier, &entree.nom))),
            }
        }
        if self.echange(entrees) {
            partis.extend(renommes.drain(..).map(|(entree, _)| entree.nom.as_os_str()));
        }
        let partis = partis
            .into_iter()
            .map(|nom| Changement::Supprime(nom.to_os_string()));
        let mut changements: Vec<Changement> = partis.collect();
        for (entree, nouveau) in renommes {
            // Déjà relu sous son nouveau nom, il a pu changer depuis.
            lus.entry(nouveau.clone()).or_insert_with_key(|nom| Entree {
                nom: nom.clone(),
                ..entree.clone()
            });
            changements.push(Changement::Renomme {
                ancien: entree.nom.clone(),
                nouveau,
            });
        }
        changements
    }
}

/// Le fichier `nom`, son dossier devenu `dossier`.
pub(super) fn dans(dossier: &OsStr, nom: &OsStr) -> OsString {
    Path::new(dossier).join(nom_seul(nom)).into_os_string()
}

/// `nom`, qui est `ancien` ou dedans, une fois `ancien` devenu `nouveau`.
pub(super) fn rebaser(nom: &OsStr, ancien: &OsStr, nouveau: &OsStr) -> OsString {
    match Path::new(nom).strip_prefix(ancien) {
        Ok(reste) if !reste.as_os_str().is_empty() => {
            Path::new(nouveau).join(reste).into_os_string()
        }
        _ => nouveau.to_os_string(),
    }
}
