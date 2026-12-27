//! Les surveillances sans verrou (un partage, peut-être FAT ou exFAT) retiennent les parents de leur dossier (R232, R246) :
//! une opération de Récif sur l'un d'eux leur fait lâcher leur poignée, puis la reprendre.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use recif_core::chemin::{memes_composants, rebaser};

use super::controle::Controle;
use crate::patience::par_son_nom;

/// Une surveillance sans verrou, et les noms de son dossier : celui donné, et le réel.
struct Retenant {
    dossiers: Vec<PathBuf>,
    controle: Weak<Controle>,
}

impl Retenant {
    /// Vrai si sa poignée retient l'un de ces `partants`.
    fn retient(&self, partants: &[PathBuf]) -> bool {
        let retenu = |dossier: &PathBuf| partants.iter().any(|parent| contient(parent, dossier));
        self.dossiers.iter().any(retenu)
    }
}

/// Une opération de Récif en cours, et les surveillances qu'elle a fait lâcher.
struct Operation {
    numero: u64,
    partants: Vec<PathBuf>,
    laches: Vec<Weak<Controle>>,
}

struct Parents {
    retenants: Vec<Retenant>,
    operations: Vec<Operation>,
    prochaine: u64,
}

static PARENTS: Mutex<Parents> = Mutex::new(Parents {
    retenants: Vec::new(),
    operations: Vec::new(),
    prochaine: 0,
});

fn parents() -> MutexGuard<'static, Parents> {
    PARENTS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Une surveillance sans verrou vient de naître ; sous un parent qu'une opération en cours déplace, elle lâche sa poignée
/// jusqu'à la fin.
pub(super) fn inscrire(dossiers: Vec<PathBuf>, controle: &Arc<Controle>) {
    let retenant = Retenant {
        dossiers,
        controle: Arc::downgrade(controle),
    };
    let mut parents = parents();
    let mut lache = false;
    for operation in &mut parents.operations {
        if retenant.retient(&operation.partants) {
            controle.operation_commence();
            operation.laches.push(Arc::downgrade(controle));
            lache = true;
        }
    }
    parents.retenants.retain(|r| r.controle.strong_count() > 0);
    parents.retenants.push(retenant);
    drop(parents);
    if lache {
        controle.attendre_la_fermeture();
    }
}

/// Des surveillances sans poignée, le temps d'une opération ; à son lâcher, chacune rouvre la sienne et fait tout relire,
/// sauf si une autre opération la veut encore fermée.
pub(crate) struct Laches(u64);

impl Drop for Laches {
    fn drop(&mut self) {
        let mut parents = parents();
        let finie = (parents.operations.iter()).position(|operation| operation.numero == self.0);
        let laches = finie.map(|rang| parents.operations.swap_remove(rang).laches);
        drop(parents);
        for controle in laches.iter().flatten().filter_map(Weak::upgrade) {
            controle.operation_finie();
        }
    }
}

/// Fait lâcher leur poignée aux surveillances sans verrou des dossiers contenus dans l'un de ces `partants`, et l'attend,
/// 2 s au plus par surveillance ; celles qui naissent ensuite la lâchent aussi. Le dossier surveillé lui-même n'est pas
/// retenu par sa poignée.
pub(crate) fn lacher_sous(partants: &[PathBuf]) -> Laches {
    let autres_noms = partants.iter().filter_map(|partant| par_son_nom(partant));
    let partants: Vec<PathBuf> = partants.iter().cloned().chain(autres_noms).collect();
    let mut parents = parents();
    let concernes: Vec<_> = (parents.retenants.iter())
        .filter(|r| r.retient(&partants))
        .filter_map(|r| r.controle.upgrade())
        .collect();
    for controle in &concernes {
        controle.operation_commence();
    }
    parents.prochaine += 1;
    let numero = parents.prochaine;
    parents.operations.push(Operation {
        numero,
        partants,
        laches: concernes.iter().map(Arc::downgrade).collect(),
    });
    drop(parents);
    for controle in &concernes {
        controle.attendre_la_fermeture();
    }
    Laches(numero)
}

/// Vrai si `dossier` est dans `parent`, sans être lui.
fn contient(parent: &Path, dossier: &Path) -> bool {
    rebaser(dossier, parent, parent).is_some() && !memes_composants(dossier, parent)
}
