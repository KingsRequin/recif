//! Ce qui reste en place à l'écran quand la liste se range autrement ou se relit : l'élément est
//! repris par son nom, car les rangs changent (un autre genre de vue ou une autre largeur, eux, les
//! gardent : `crate::liste::repere`).

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};

use recif_core::entree::Entree;
use recif_core::grille::Grille;
use recif_core::groupes::groupes;

use recif_core::tri::Tri;

use crate::contenu::{Contenu, Defilement};

/// Un élément, et sa hauteur dans la vue.
pub(super) struct EnPlace {
    nom: OsString,
    y: f32,
    /// La liste était en haut.
    en_haut: bool,
}

impl EnPlace {
    /// L'élément à garder quand la liste, rangée selon `tri`, va l'être autrement : celui du
    /// curseur s'il se voit, sinon le premier visible. `None` en haut de la liste sans curseur
    /// visible : elle y reste.
    pub(super) fn au_rangement(contenu: &Contenu, tri: &Tri) -> Option<Self> {
        let defilement = contenu.defilement;
        let grille = grille(contenu.entrees(), tri, defilement)?;
        let visibles = grille.visibles(defilement.haut, defilement.hauteur);
        let rang = (contenu.curseur())
            .filter(|rang| visibles.contains(rang))
            .or_else(|| (defilement.haut > 0.0).then_some(visibles.start))?;
        Some(Self {
            nom: contenu.entrees().get(rang)?.nom.clone(),
            y: grille.place(rang).y - defilement.haut,
            en_haut: defilement.haut <= 0.0,
        })
    }

    /// Défile le contenu, rangé selon `tri`, pour remettre l'élément à sa hauteur. Une liste en haut
    /// y reste si elle le montre encore : l'en-tête du premier groupe ne naît pas caché.
    pub(super) fn reposer(self, contenu: &mut Contenu, tri: &Tri) {
        let rang = (contenu.entrees().iter()).position(|e| e.nom == self.nom);
        let Some(rang) = rang else {
            return;
        };
        defiler(
            contenu,
            |grille, hauteur| {
                if self.en_haut && grille.ramener(rang, 0.0, hauteur) == 0.0 {
                    return 0.0;
                }
                grille.place(rang).y - self.y
            },
            tri,
        );
    }

    /// Le dossier s'est relu, et le contenu ne montre plus `anciennes` : le premier visible garde sa
    /// hauteur ; parti, le suivant qui est encore là la prend, comme quand la surveillance le retire.
    pub(super) fn apres_la_relecture(anciennes: &[Entree], contenu: &mut Contenu, tri: &Tri) {
        let defilement = contenu.defilement;
        if defilement.haut <= 0.0 {
            return;
        }
        let Some(grille) = grille(anciennes, tri, defilement) else {
            return;
        };
        let premier = grille.visibles(defilement.haut, 0.0).start;
        let rang = {
            let rangs: HashMap<&OsStr, usize> = (contenu.entrees().iter().enumerate())
                .map(|(rang, e)| (e.nom.as_os_str(), rang))
                .collect();
            let (avant, apres) = anciennes.split_at(premier.min(anciennes.len()));
            (apres.iter().chain(avant.iter().rev()))
                .find_map(|e| rangs.get(e.nom.as_os_str()).copied())
        };
        if let Some(rang) = rang {
            let y = grille.place(premier).y - defilement.haut;
            defiler(contenu, |grille, _| grille.place(rang).y - y, tri);
        }
    }
}

/// La place des éléments là où vaut ce défilement ; `None` s'ils n'ont jamais été montrés.
fn grille(entrees: &[Entree], tri: &Tri, defilement: Defilement) -> Option<Grille> {
    let forme = defilement.forme?;
    let groupes = groupes(entrees, tri);
    Some(Grille::nouvelle(forme, entrees.len(), &groupes))
}

/// Défile le contenu, rangé selon `tri`, là où le dit `haut` d'après la place de ses éléments et la
/// hauteur de la vue, sans le dépasser.
fn defiler(contenu: &mut Contenu, haut: impl FnOnce(&Grille, f32) -> f32, tri: &Tri) {
    let defilement = contenu.defilement;
    if let Some(grille) = grille(contenu.entrees(), tri, defilement) {
        let haut = haut(&grille, defilement.hauteur);
        contenu.defilement.haut = grille.borner(haut, defilement.hauteur);
    }
}
