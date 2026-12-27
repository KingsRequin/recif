//! Les conteneurs qu'une action tient, dans toutes les fenêtres : une seule à la fois sur chacun (R2663).
//!
//! Une action dont la fin ne s'est pas sue court peut-être encore là-bas : elle tient les siens jusqu'à ce que l'utilisateur les
//! relise (R2672).

use std::cell::RefCell;

use recif_core::distant::Alias;
use recif_core::distant::docker::{ActionDocker, Conteneur, GesteDocker, IdConteneur};

struct Tenue {
    alias: Alias,
    action: ActionDocker,
    /// `None` tant qu'elle court ici.
    fin_inconnue: Option<FinInconnue>,
}

#[derive(Clone, Copy, Default)]
struct FinInconnue {
    /// La lecture demandée depuis, par sa génération : aboutie, elle rend les conteneurs.
    relecture: Option<u64>,
}

thread_local! {
    static TENUES: RefCell<Vec<Tenue>> = const { RefCell::new(Vec::new()) };
}

/// Ce qui tient ce conteneur, seul ou avec son projet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tenu {
    pub geste: GesteDocker,
    /// Rien ne dit si c'est fini.
    pub fin_inconnue: bool,
}

pub fn tenu(alias: &Alias, id: &IdConteneur) -> Option<Tenu> {
    TENUES.with_borrow(|toutes| {
        let mut siennes = toutes.iter().filter(|tenue| tenue.alias == *alias);
        let tenue = siennes.find(|t| t.action.vises().iter().any(|c| c.id == *id))?;
        Some(Tenu {
            geste: tenue.action.geste(),
            fin_inconnue: tenue.fin_inconnue.is_some(),
        })
    })
}

/// Faux si l'un de ses conteneurs est déjà tenu.
pub fn prendre(alias: &Alias, action: &ActionDocker) -> bool {
    let libre = |c: &Conteneur| tenu(alias, &c.id).is_none();
    let libres = action.vises().iter().all(libre);
    if libres {
        let tenue = Tenue {
            alias: alias.clone(),
            action: action.clone(),
            fin_inconnue: None,
        };
        TENUES.with_borrow_mut(|toutes| toutes.push(tenue));
    }
    libres
}

/// Elle a rendu la main. `sue` : elle est finie, bien ou mal.
pub fn finir(alias: &Alias, action: &ActionDocker, sue: bool) {
    TENUES.with_borrow_mut(|toutes| {
        let la_leur = |t: &Tenue| t.alias == *alias && t.action == *action;
        match sue {
            true => toutes.retain(|tenue| !la_leur(tenue)),
            false => (toutes.iter_mut().filter(|t| la_leur(t)))
                .for_each(|t| t.fin_inconnue = Some(FinInconnue::default())),
        }
    });
}

/// L'utilisateur relit les conteneurs de `alias` : la lecture `generation` part.
pub fn relecture_demandee(alias: &Alias, generation: u64) {
    TENUES.with_borrow_mut(|toutes| {
        for tenue in toutes.iter_mut().filter(|t| t.alias == *alias) {
            if let Some(fin) = &mut tenue.fin_inconnue {
                fin.relecture = Some(generation);
            }
        }
    });
}

/// La lecture `generation` a abouti.
pub fn relu(generation: u64) {
    let attendue = |t: &Tenue| t.fin_inconnue.and_then(|fin| fin.relecture) == Some(generation);
    TENUES.with_borrow_mut(|toutes| toutes.retain(|tenue| !attendue(tenue)));
}

pub fn combien() -> usize {
    TENUES.with_borrow(Vec::len)
}

/// Les serveurs où une action court encore, à ce que l'on en sait.
pub fn serveurs_occupes() -> Vec<Alias> {
    TENUES.with_borrow(|toutes| {
        let courent = toutes.iter().filter(|t| t.fin_inconnue.is_none());
        courent.map(|t| t.alias.clone()).collect()
    })
}
