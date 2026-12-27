//! La place des éléments d'une page, quand un geste se défait. `avant` : la clé de chacun, dans l'ordre de la page
//! d'avant le geste.

use std::collections::HashMap;
use std::hash::Hash;

use super::Element;

/// Chaque élément de `retires`, avec le rang qu'il avait, revient juste après celui qui le précédait et qui est encore
/// là ; à défaut, juste avant celui qui le suivait, ou à son rang. Un élément déjà revenu n'est pas doublé.
pub(super) fn remettre<C: Eq>(
    elements: &mut Vec<Element>,
    retires: Vec<(usize, Element)>,
    avant: &[C],
    cle: impl Fn(&Element) -> C,
) {
    if retires.is_empty() {
        return;
    }
    let mut presents: Vec<C> = elements.iter().map(&cle).collect();
    for (rang, element) in retires {
        let sienne = cle(&element);
        if presents.contains(&sienne) {
            continue;
        }
        let ou = |voisin| presents.iter().position(|present| present == voisin);
        let devant = avant[..rang].iter().rev().find_map(ou);
        let derriere = || avant[rang + 1..].iter().find_map(ou);
        let place = devant.map(|voisin| voisin + 1).or_else(derriere);
        let place = place.unwrap_or(rang.min(presents.len()));
        presents.insert(place, sienne);
        elements.insert(place, element);
    }
}

/// Les éléments d'avant reprennent leur ordre, entre eux ; ceux qui sont arrivés depuis gardent leur rang.
pub(super) fn ranger_comme_avant<C: Eq + Hash>(
    elements: &mut Vec<Element>,
    avant: &[C],
    cle: impl Fn(&Element) -> C,
) {
    let rangs: HashMap<&C, usize> = (avant.iter().enumerate())
        .map(|(rang, cle)| (cle, rang))
        .collect();
    let (mut connus, mut arrives) = (Vec::new(), Vec::new());
    for (rang, element) in std::mem::take(elements).into_iter().enumerate() {
        match rangs.get(&cle(&element)) {
            Some(&d_avant) => connus.push((d_avant, element)),
            None => arrives.push((rang, element)),
        }
    }
    connus.sort_by_key(|(d_avant, _)| *d_avant);
    elements.extend(connus.into_iter().map(|(_, element)| element));
    for (rang, element) in arrives {
        elements.insert(rang, element);
    }
}
