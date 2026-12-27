use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use super::*;

/// Contre un blocage seulement.
const GARDE_FOU: Duration = Duration::from_secs(30);

/// Sans dernière réponse, plus aucun relevé ne partirait : un seul à la fois.
#[test]
fn une_recherche_finit_toujours_par_une_derniere_reponse() {
    let reponses = |chercher| {
        let (envoi, reception) = mpsc::channel();
        let retour = move |reponse| envoi.send(reponse).unwrap();
        en_fond(chercher, Releve::default(), Arc::new(retour));
        let mut reponses = Vec::new();
        while !matches!(reponses.last(), Some(Reponse::Derniere(_))) {
            reponses.push(reception.recv_timeout(GARDE_FOU).unwrap());
        }
        reponses
    };
    let premiere = Reponse::Premiere(Resultat::default());
    let reussie = Reponse::Derniere(Some(Resultat::default()));
    let en_une = reponses(|_, _| Resultat::default());
    assert_eq!(en_une, std::slice::from_ref(&reussie));
    let en_deux = |_: &Releve, premier: &mut dyn FnMut(Resultat)| {
        premier(Resultat::default());
        Resultat::default()
    };
    assert_eq!(reponses(en_deux), [premiere.clone(), reussie]);
    let coupee = |_: &Releve, premier: &mut dyn FnMut(Resultat)| {
        premier(Resultat::default());
        panic!("essai")
    };
    assert_eq!(reponses(coupee), [premiere, Reponse::Derniere(None)]);
}
