//! Des fiches lâchées sur leur propre page y changent d'ordre : jamais un dépôt, même sur la fiche d'un
//! dossier.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use recif_core::depot::Cible;
use recif_core::pages::IdPage;

use crate::actions::Montre;
use crate::liaison::Liaison;
use crate::liaison::actions::page::ordre_montre;
use crate::liaison::actions::possibles::montre_de;
use crate::liaison::ailleurs::rapporter::Distants;
use crate::panneau::Panneau;
use crate::{journal, pages};

/// Le glisser en cours, parti des fiches d'une page.
#[derive(Clone, Debug)]
pub(super) struct GlisseDUnePage {
    page: IdPage,
    /// Toutes les fiches choisies, même celles qui n'ont rien à donner ailleurs : l'ordre les prend toutes.
    fiches: Vec<PathBuf>,
    /// Celle que le pointeur a prise.
    saisie: PathBuf,
}

thread_local! {
    /// Un seul glisser à la fois. Il est à toutes les fenêtres : celle où il arrive n'est pas forcément la
    /// sienne.
    static GLISSE: RefCell<Option<GlisseDUnePage>> = const { RefCell::new(None) };
    /// Ce que montrait la liste d'où il est parti ; un dossier, s'il vient d'une autre appli.
    static DEPUIS: Cell<Montre> = const { Cell::new(Montre::Dossier) };
    /// Les éléments distants qui glissent : aucun n'a de chemin que ses données porteraient.
    static DISTANTS: RefCell<Option<Rc<Distants>>> = const { RefCell::new(None) };
    /// Ce qui glisse, parti de Récif, compte un dossier.
    static UN_DOSSIER: Cell<bool> = const { Cell::new(false) };
}

/// Le nouvel ordre que le dépôt donnera.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::liaison) struct Rangement {
    pub page: IdPage,
    pub fiches: Vec<PathBuf>,
    /// Elles passent devant cette fiche, ou à la fin.
    pub devant: Option<PathBuf>,
}

/// Ce que des fiches font au-dessus d'une liste.
pub(super) enum Dessus {
    /// Une autre liste que leur page : un dépôt comme un autre.
    Ailleurs,
    /// Elles-mêmes : rien à changer.
    ElleMeme,
    Range(Rangement),
}

/// Un glisser part de la fiche `saisie` de `panneau`, ou d'une vraie liste.
pub(super) fn noter(panneau: &Panneau, saisie: PathBuf, choisis: Vec<PathBuf>) {
    let glisse = (panneau.page_de_la_liste()).map(|page| GlisseDUnePage {
        page: page.clone(),
        fiches: choisis,
        saisie,
    });
    GLISSE.set(glisse);
    DEPUIS.set(montre_de(panneau));
    DISTANTS.set(None);
    UN_DOSSIER.set(panneau.contenu().selection.dossiers_choisis() > 0);
}

/// De même, d'un lieu distant.
pub(in crate::liaison) fn noter_les_distants(distants: Distants) {
    GLISSE.set(None);
    DEPUIS.set(Montre::Ailleurs);
    DISTANTS.set(Some(Rc::new(distants)));
}

pub(in crate::liaison) fn distants() -> Option<Rc<Distants>> {
    DISTANTS.with_borrow(Clone::clone)
}

/// Le glisser est fini, où qu'il soit allé.
pub(in crate::liaison) fn oublier() {
    GLISSE.set(None);
    DEPUIS.set(Montre::Dossier);
    DISTANTS.set(None);
    UN_DOSSIER.set(false);
}

/// Vrai si ce qui glisse compte un dossier, et que Récif le sait.
pub(super) fn porte_un_dossier() -> bool {
    UN_DOSSIER.get()
}

/// Ce que montrait la liste de Récif d'où viennent les fichiers qui arrivent.
pub(super) fn d_ou_il_vient() -> Montre {
    DEPUIS.get()
}

fn chemin_au_rang(panneau: &Panneau, rang: usize) -> Option<PathBuf> {
    let contenu = panneau.contenu();
    let entree = contenu.entrees().get(rang)?;
    panneau.chemin_de(&entree.nom)
}

impl Liaison {
    /// Ce que le glisser en cours fait au-dessus de `cible`.
    pub(super) fn dessus(&self, cible: Option<Cible>) -> Dessus {
        self.dessus_de_sa_page(cible).unwrap_or(Dessus::Ailleurs)
    }

    fn dessus_de_sa_page(&self, cible: Option<Cible>) -> Option<Dessus> {
        let (cote, rang) = match cible? {
            Cible::Liste(cote) => (cote, None),
            Cible::Ligne(cote, rang) => (cote, Some(rang)),
            Cible::Segment(..)
            | Cible::Onglet(..)
            | Cible::Favori(_)
            | Cible::Page(_)
            | Cible::Lieu(_)
            | Cible::Disque(_) => return None,
        };
        let glisse = GLISSE.with_borrow(Clone::clone)?;
        let panneau = self.nav.rangee(cote)?.panneau();
        if panneau.page_de_la_liste() != Some(&glisse.page) {
            return None;
        }
        let visee = rang.and_then(|rang| chemin_au_rang(panneau, rang));
        if visee.as_ref().is_some_and(|v| glisse.fiches.contains(v)) {
            return Some(Dessus::ElleMeme);
        }
        // Le rang dans la page : la liste peut être filtrée.
        let devant = pages::avec(|pages| {
            let ordre = ordre_montre(pages, &glisse.page, &panneau.releve_des_jeux());
            let rang_de = |chemin: &PathBuf| ordre.iter().position(|c| c == chemin);
            let Some(visee) = &visee else {
                return Some(None);
            };
            // Elle prend la place de la fiche visée, qui s'écarte vers celle qu'elle laisse.
            let place = rang_de(visee)?;
            let vers = place + usize::from(rang_de(&glisse.saisie)? < place);
            Some(ordre.get(vers).cloned())
        });
        let Ok(Some(devant)) = devant else {
            journal::info("Ordre d'une page : la fiche visée n'y est plus");
            return Some(Dessus::ElleMeme);
        };
        Some(Dessus::Range(Rangement {
            page: glisse.page,
            fiches: glisse.fiches,
            devant,
        }))
    }
}
