//! N'importe quelle touche s'écrit et se relit, et n'importe quel fichier donne une table qui se tient.

use essais_par_regles::prelude::*;

use super::*;

fn code() -> impl Strategy<Value = Code> {
    let nommees = proptest::sample::select(Nommee::TOUTES.map(|(nommee, _)| nommee).to_vec());
    prop_oneof![
        any::<char>().prop_filter_map("elle n'écrit rien", Code::du_signe),
        proptest::sample::select("aéñœßıİ+,;<%-µ²\"'".chars().collect::<Vec<_>>())
            .prop_filter_map("elle n'écrit rien", Code::du_signe),
        (1..=24_u8).prop_map(Code::F),
        nommees.prop_map(Code::Nommee),
    ]
}

fn touche() -> impl Strategy<Value = Touche> {
    (any::<[bool; 3]>(), code()).prop_map(|([ctrl, maj, alt], code)| Touche {
        ctrl,
        maj,
        alt,
        code,
    })
}

/// Souvent « + » ou « , », qui se confondent avec ce qui sépare ; jamais seuls : une virgule seule ne se dit pas.
fn touche_ou_signe() -> impl Strategy<Value = Touche> {
    let signe = proptest::sample::select(vec![Code::Signe('+'), Code::Signe(',')]);
    let avec_un_signe = (touche(), signe).prop_map(|(touche, code)| Touche {
        ctrl: true,
        code,
        ..touche
    });
    prop_oneof![
        touche().prop_filter("seule", |t| t.code != Code::Signe(',') || t.ctrl),
        avec_un_signe
    ]
}

fn ecrite() -> impl Strategy<Value = String> {
    let origines = Commande::TOUTES.iter().flat_map(|c| c.origines()).copied();
    let origines: Vec<_> = origines.collect();
    prop_oneof![
        3 => touche().prop_map(|t| t.texte()),
        3 => proptest::sample::select(origines).prop_map(str::to_owned),
        1 => Just(String::new()),
        1 => ".{0,8}",
        3 => vec(touche().prop_map(|t| t.texte()), 2..4).prop_map(|t| t.join(", ")),
    ]
}

proptest! {
    #![proptest_config(reglages(2_000))]

    #[test]
    fn toute_touche_ecrite_se_relit(touche in touche()) {
        prop_assert_eq!(Touche::lire(&touche.texte()), Some(touche), "{}", touche.texte());
    }

    /// Écrite par Récif, ou à la main avec le signe lui-même, collée ou non à la suivante.
    #[test]
    fn toute_liste_de_touches_se_relit(
        touches in vec((touche_ou_signe(), any::<bool>()), 1..6),
        entre in proptest::sample::select(vec![",", ", ", " , "])
    ) {
        let a_la_main = |(touche, signe): &(Touche, bool)| match signe {
            true => touche.texte().replace("virgule", ",").replace("plus", "+"),
            false => touche.texte(),
        };
        let ecrites: Vec<_> = touches.iter().map(a_la_main).collect();
        let voulues: Vec<_> = touches.iter().map(|(touche, _)| *touche).collect();
        let ecrites = ecrites.join(entre);
        prop_assert_eq!(Touche::lire_toutes(&ecrites), Some(voulues.clone()), "{}", ecrites);
        prop_assert_eq!(Touche::lire_toutes(&Touche::ecrire_toutes(&voulues)), Some(voulues));
    }

    #[test]
    fn lire_ne_panique_jamais(texte in ".{0,20}") {
        if let Some(touche) = Touche::lire(&texte) {
            prop_assert_eq!(Touche::lire(&touche.texte()), Some(touche));
        }
    }

    #[test]
    fn aucune_touche_n_a_deux_commandes(
        ecrits in vec((proptest::sample::select(Commande::TOUTES.to_vec()), ecrite()), 0..12)
    ) {
        let ecrits: BTreeMap<_, _> = ecrits.into_iter().map(|(c, t)| (c.cle().to_owned(), t)).collect();
        let raccourcis = Raccourcis::de(&ecrits);
        for (rang, Prise { touche, commande, .. }) in raccourcis.prises.iter().enumerate() {
            prop_assert_eq!(raccourcis.commande(*touche, Portee::Liste), Some(*commande));
            prop_assert!(Raccourcis::permise(*touche).is_ok());
            prop_assert!(raccourcis.prises[..rang].iter().all(|p| p.touche != *touche));
        }
        // Ce qu'une commande a se réécrit et se relit pareil.
        for commande in Commande::TOUTES {
            let textes: Vec<_> = raccourcis.ecrites_sans(commande, |_| false).iter().map(Touche::texte).collect();
            let relues = Raccourcis::de(&[(commande.cle().to_owned(), textes.join(", "))].into());
            let siennes = |r: &Raccourcis| r.touches(commande).collect::<Vec<_>>();
            let libres = siennes(&raccourcis).into_iter().filter(|t| relues.prise_par(*t, commande).is_none());
            prop_assert_eq!(siennes(&relues), libres.collect::<Vec<_>>());
        }
        // Une touche écrite sert, ou se dit ; ce qui n'est pas écrit n'est jamais faux.
        for commande in Commande::TOUTES {
            let ecrite = ecrits.get(commande.cle()).filter(|t| !t.trim().is_empty());
            let sans = raccourcis.texte(commande).is_none();
            let fausse = raccourcis.fausses().iter().any(|(c, _)| *c == commande);
            prop_assert!(!sans || ecrite.is_none() || fausse);
            prop_assert!(!fausse || ecrite.is_some());
        }
    }
}
