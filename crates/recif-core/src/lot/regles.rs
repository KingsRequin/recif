//! Des lots tirés au sort, menés sur un dossier imaginé : aucun renommage ne trouve son nom pris, dans quelque
//! ordre que Windows fasse un étage, et rien ne reste entre deux noms sans qu'il le faille.

use std::collections::BTreeMap;

use essais_par_regles::prelude::*;

use super::*;

/// Chaque nom, et l'élément qui le porte.
type Dossier = BTreeMap<PathBuf, usize>;

const INTRUS: usize = 99;

fn nom(i: usize) -> PathBuf {
    PathBuf::from(format!("n{i}"))
}

/// Un renommage dont le nom est pris fait échouer la règle.
fn renommer(dossier: &mut Dossier, (avant, apres): &Paire) -> Result<(), TestCaseError> {
    let element = dossier.remove(avant);
    prop_assert!(element.is_some(), "{:?} n'est plus là", avant);
    let pris = dossier.insert(apres.clone(), element.unwrap());
    prop_assert_eq!(pris, None, "{:?} est pris", apres);
    Ok(())
}

/// De 1 à 8 éléments, chacun un nom voulu distinct parmi 10 : échanges, cycles, chaînes et noms neufs.
fn lot() -> impl Strategy<Value = Vec<Paire>> {
    let voulus = Just((0..10).collect::<Vec<usize>>()).prop_shuffle();
    (1..9_usize, voulus).prop_map(|(nombre, voulus)| {
        let paires = (0..nombre).map(|i| (nom(i), nom(voulus[i])));
        paires.filter(|(avant, apres)| avant != apres).collect()
    })
}

fn provisoires(paires: &[Paire]) -> [Vec<Paire>; 2] {
    etages(paires, |_, rang| nom_provisoire(1, rang).into())
}

proptest! {
    #![proptest_config(reglages(500))]

    #[test]
    fn dans_tout_ordre_chacun_prend_son_nom(lot in lot(), melange in any::<u64>()) {
        let mut dossier: Dossier = (lot.iter().enumerate()).map(|(i, p)| (p.0.clone(), i)).collect();
        for mut etage in provisoires(&lot) {
            // Un ordre quelconque : l'étage n'en promet aucun.
            etage.sort_by_key(|(avant, _)| {
                avant.as_os_str().len() as u64 ^ (avant.as_os_str().as_encoded_bytes().iter())
                    .fold(melange, |h, &o| (h ^ u64::from(o)).wrapping_mul(0x0100_0000_01B3))
            });
            for paire in &etage {
                renommer(&mut dossier, paire)?;
            }
        }
        for (i, (_, apres)) in lot.iter().enumerate() {
            prop_assert_eq!(dossier.get(apres), Some(&i));
        }
        prop_assert_eq!(dossier.len(), lot.len());
    }

    /// Arrêté n'importe où au second étage, avec des noms pris entre-temps par un autre programme.
    #[test]
    fn rien_ne_reste_entre_deux_noms_sans_raison(
        lot in lot(),
        faits in 0..9_usize,
        intrus in vec(0..10_usize, 0..3),
        finir: bool,
    ) {
        let mut dossier: Dossier = (lot.iter().enumerate()).map(|(i, p)| (p.0.clone(), i)).collect();
        let [un, deux] = provisoires(&lot);
        for paire in &un {
            renommer(&mut dossier, paire)?;
        }
        let faits = faits.min(deux.len());
        for paire in &deux[..faits] {
            renommer(&mut dossier, paire)?;
        }
        for i in intrus {
            dossier.entry(nom(i)).or_insert(INTRUS);
        }
        // Ceux qui restent, chacun entre ses deux noms, et le provisoire qu'il porte.
        let reste = &deux[faits..];
        let ancien = |ici: &PathBuf| lot[dossier[ici]].0.clone();
        let en_route: Vec<Paire> = reste.iter().map(|(ici, voulu)| (ancien(ici), voulu.clone())).collect();
        let decidees = places(&en_route, finir, |chemin| dossier.contains_key(chemin));
        prop_assert_eq!(decidees.len(), en_route.len());
        let avant = dossier.clone();
        let mut etage = Vec::new();
        for (((ici, _), (ancien, voulu)), place) in reste.iter().zip(&en_route).zip(&decidees) {
            match place {
                Place::Voulu => etage.push((ici.clone(), voulu.clone())),
                Place::Ancien => etage.push((ici.clone(), ancien.clone())),
                Place::Ici => prop_assert!(avant.contains_key(ancien), "{:?} pouvait revenir", ancien),
            }
        }
        // Chacun part d'un nom provisoire : l'ordre ne compte pas.
        for paire in &etage {
            renommer(&mut dossier, paire)?;
        }
        if !avant.values().any(|&element| element == INTRUS) {
            prop_assert!(!decidees.contains(&Place::Ici), "{:?}", decidees);
        }
    }
}
