//! Des messages tirés au sort : ce qui s'écrit se relit, et rien de ce qu'un serveur envoie ne fait paniquer.

use essais_par_regles::prelude::*;

use super::*;

fn octets() -> impl Strategy<Value = Vec<u8>> {
    vec(any::<u8>(), 0..40)
}

fn attributs() -> impl Strategy<Value = Attributs> {
    let champs = (any::<Option<u64>>(), any::<Option<(u32, u32)>>());
    let suite = (any::<Option<u32>>(), any::<Option<(u32, u32)>>());
    (champs, suite).prop_map(|((taille, proprietaires), (mode, dates))| Attributs {
        taille,
        proprietaires,
        mode,
        dates,
    })
}

/// Le corps d'un paquet, dont la longueur annoncée est la bonne.
fn corps(paquet: &[u8]) -> &[u8] {
    let (entete, corps) = paquet.split_first_chunk().unwrap();
    assert_eq!(longueur(*entete), Ok(corps.len()));
    corps
}

fn toutes<'a>(a: &'a [u8], b: &'a [u8], n: u64, attributs: Attributs) -> Vec<Demande<'a>> {
    vec![
        Demande::Ouvrir {
            chemin: a,
            acces: n as u32,
            attributs,
        },
        Demande::Fermer(a),
        Demande::Lire {
            poignee: a,
            position: n,
            taille: !n as u32,
        },
        Demande::Ecrire {
            poignee: a,
            position: n,
            octets: b,
        },
        Demande::Etat(a),
        Demande::EtatOuvert(a),
        Demande::ReglerOuvert {
            poignee: a,
            attributs,
        },
        Demande::OuvrirDossier(a),
        Demande::LireDossier(a),
        Demande::Effacer(a),
        Demande::CreerDossier {
            chemin: a,
            attributs,
        },
        Demande::EffacerDossier(a),
        Demande::CheminReel(a),
        Demande::EtatSuivi(a),
        Demande::Renommer { de: a, vers: b },
        Demande::Cible(a),
        Demande::Etendue { nom: a, reste: b },
    ]
}

proptest! {
    #![proptest_config(reglages(1000))]

    #[test]
    fn toute_demande_ecrite_se_relit(
        a in octets(), b in octets(), n in any::<u64>(), numero in any::<u32>(), attributs in attributs(),
    ) {
        for demande in toutes(&a, &b, n, attributs) {
            let paquet = demande.ecrire(numero);
            prop_assert_eq!(Demande::lire(corps(&paquet)), Ok((numero, demande)));
        }
    }

    #[test]
    fn toute_reponse_ecrite_se_relit(
        a in octets(), numero in any::<u32>(), statut in any::<u32>(),
        noms in vec((octets(), attributs()), 0..6),
    ) {
        let etat = noms.first().map(|(_, a)| *a).unwrap_or_default();
        let noms = noms.iter().map(|(nom, attributs)| Nomme { nom, attributs: *attributs }).collect();
        for reponse in [
            Reponse::Statut(statut),
            Reponse::Poignee(&a),
            Reponse::Donnees(&a),
            Reponse::Noms(noms),
            Reponse::Etat(etat),
            Reponse::Etendue(&a),
        ] {
            let paquet = reponse.ecrire(numero);
            prop_assert_eq!(Reponse::lire(corps(&paquet)), Ok((numero, reponse)));
        }
    }

    #[test]
    fn un_accueil_ecrit_se_relit(version in any::<u32>(), extensions in vec(octets(), 0..5)) {
        let accueil = Accueil { version, extensions };
        prop_assert_eq!(Accueil::lire(corps(&accueil.ecrire())), Ok(accueil.clone()));
    }

    /// Un genre de réponse, puis n'importe quoi : une erreur au pire.
    #[test]
    fn un_paquet_quelconque_ne_panique_pas(
        genre in prop_oneof![Just(2_u8), 101..=105_u8, Just(201_u8), any::<u8>()],
        suite in vec(prop_oneof![3 => Just(0_u8), 1 => any::<u8>()], 0..80),
    ) {
        let corps = [&[genre], &suite[..]].concat();
        let _ = (Reponse::lire(&corps), Demande::lire(&corps), Accueil::lire(&corps));
        let _ = (limites(&corps), place(&corps));
    }
}
