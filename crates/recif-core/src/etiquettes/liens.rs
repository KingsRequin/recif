//! À quelle étiquette tient chaque élément vu.

use std::collections::{HashMap, HashSet};

use super::{Cible, Etiquette, Place, Sort, Sorts, cle_de};

/// Le rang de l'étiquette de chacune de ces `cibles`. Les numéros d'abord, et ils suffisent ; le chemin ne vaut que pour
/// une étiquette dont aucune des cibles n'a le numéro, et que l'élément de ce chemin a remplacée (R1719).
pub(super) fn relier(
    etiquettes: &[Etiquette],
    cibles: &[Cible],
    sorts: &Sorts,
) -> Vec<Option<usize>> {
    let numeros = etiquettes.iter().enumerate();
    let par_numero: HashMap<_, usize> = numeros
        .filter_map(|(rang, e)| Some((e.identite?, rang)))
        .collect();
    let du_numero = |cible: &Cible| par_numero.get(&cible.identite?).copied();
    let mut liens: Vec<_> = cibles.iter().map(du_numero).collect();
    if liens.iter().all(Option::is_some) {
        return liens;
    }

    let presents: HashSet<_> = cibles.iter().filter_map(|c| c.identite).collect();
    let mut par_chemin: HashMap<_, Vec<usize>> = HashMap::new();
    for (rang, etiquette) in etiquettes.iter().enumerate() {
        let present = etiquette.identite.is_some_and(|i| presents.contains(&i));
        if !present && etiquette.place != Place::Prise {
            par_chemin.entry(etiquette.cle()).or_default().push(rang);
        }
    }
    for (cible, lien) in cibles.iter().zip(&mut liens) {
        if lien.is_none()
            && let Some(rangs) = par_chemin.get(&cle_de(cible))
        {
            *lien = la_remplacee(etiquettes, rangs, cible, sorts);
        }
    }
    liens
}

/// De ces étiquettes au chemin de `cible`, celle dont `cible` a pris la place : son fichier n'existe plus, là où le
/// numéro le dit (R1893) ; ailleurs, `cible` a sa date de création, ou Récif vient de la mettre là.
fn la_remplacee(
    etiquettes: &[Etiquette],
    rangs: &[usize],
    cible: &Cible,
    sorts: &Sorts,
) -> Option<usize> {
    let volume = cible.identite.map(|(volume, _)| volume);
    let (surs, autres): (Vec<usize>, Vec<usize>) =
        (rangs.iter()).partition(|&&rang| etiquettes[rang].tient_a_son_numero(volume));
    let mort = |&rang: &usize| {
        let identite = etiquettes[rang].identite;
        identite.is_some_and(|i| sorts.get(&i) == Some(&Sort::Mort))
    };
    let meme_date = |&rang: &usize| etiquettes[rang].creation == cible.creation;
    let donnee = |&rang: &usize| etiquettes[rang].place == Place::Donnee;
    (surs.into_iter().find(mort))
        .or_else(|| autres.iter().copied().find(meme_date))
        .or_else(|| autres.iter().copied().find(donnee))
}
