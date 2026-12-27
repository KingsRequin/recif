//! Chaque suite de gestes se compare à un compte refait à la main ; un exemplaire reste toujours.

use essais_par_regles::prelude::*;

use super::*;

fn exemplaire(numero: u128, noms: usize, liens: u32, modifie: u64, place: u64) -> Exemplaire {
    Exemplaire {
        chemins: (0..noms)
            .map(|nom| format!(r"C:\{numero}\{nom}").into())
            .collect(),
        identite: (1, numero),
        liens,
        place,
        modifie,
        change: modifie,
        date: DateLocale::default(),
    }
}

/// Un groupe de fichiers à un seul nom, modifiés à ces dates.
fn groupe(taille: u64, dates: &[u64]) -> Groupe {
    let un = |(numero, &date)| exemplaire(numero as u128, 1, 1, date, taille);
    Groupe::nouveau(taille, dates.iter().enumerate().map(un).collect()).unwrap()
}

fn coches(groupes: &Groupes, groupe: usize) -> Vec<usize> {
    let nombre = groupes.groupe(groupe).unwrap().exemplaires().len();
    (0..nombre)
        .filter(|&rang| groupes.est_coche(groupe, rang))
        .collect()
}

#[test]
fn un_seul_fichier_n_est_pas_un_groupe() {
    assert_eq!(Groupe::nouveau(5, vec![]), None);
    // Deux noms, un fichier.
    assert_eq!(Groupe::nouveau(5, vec![exemplaire(1, 2, 2, 1, 5)]), None);
}

#[test]
fn rien_n_est_coche_au_depart_et_le_dernier_se_refuse() {
    let mut groupes = Groupes::default();
    let g = groupes.ajouter(groupe(10, &[3, 1, 2]));
    assert_eq!(groupes.coches(), Somme::default());
    assert!(groupes.cocher(g, 0));
    assert!(groupes.cocher(g, 0), "déjà coché");
    assert!(groupes.cocher(g, 2));
    assert!(!groupes.cocher(g, 1), "le dernier");
    assert_eq!(coches(&groupes, g), [0, 2]);
    assert_eq!(groupes.place_a_gagner(), 20);
    groupes.decocher(g, 0);
    assert!(groupes.cocher(g, 1), "un autre reste");
    assert_eq!(coches(&groupes, g), [1, 2]);
    // Ce qui n'existe pas ne se coche pas.
    assert!(!groupes.cocher(g, 3) && !groupes.cocher(g + 1, 0));
}

#[test]
fn garder_le_plus_recent_ou_le_plus_ancien() {
    let mut groupes = Groupes::default();
    let a = groupes.ajouter(groupe(10, &[3, 1, 2]));
    let egaux = groupes.ajouter(groupe(10, &[4, 4]));
    groupes.cocher(a, 0);
    groupes.cocher_sauf(Garder::Recent);
    assert_eq!(
        coches(&groupes, a),
        [1, 2],
        "le geste d'avant ne compte plus"
    );
    assert_eq!(
        coches(&groupes, egaux),
        [1],
        "à dates égales, le premier trouvé reste"
    );
    assert_eq!(
        groupes.coches(),
        Somme {
            fichiers: 3,
            noms: 3,
            octets: 30
        }
    );
    groupes.cocher_sauf(Garder::Ancien);
    assert_eq!(coches(&groupes, a), [0, 2]);
    assert_eq!(coches(&groupes, egaux), [1]);
    // Un groupe trouvé ensuite n'a pas été vu quand le bouton a servi.
    let apres = groupes.ajouter(groupe(10, &[1, 2]));
    assert_eq!(coches(&groupes, apres), Vec::<usize>::new());
}

/// Le fichier dont un autre nom reste ailleurs ne rend rien ; deux noms trouvés ne comptent qu'une fois.
#[test]
fn un_lien_physique_n_est_pas_de_la_place_a_gagner() {
    let mut groupes = Groupes::default();
    let deux_noms = exemplaire(1, 2, 2, 1, 10);
    let un_nom_ailleurs = exemplaire(2, 1, 2, 2, 10);
    let seul = exemplaire(3, 1, 1, 3, 10);
    let g = Groupe::nouveau(10, vec![deux_noms, un_nom_ailleurs, seul]).unwrap();
    assert_eq!(g.gain(), 20, "celui qui ne rend rien est celui qui reste");
    let g = groupes.ajouter(g);
    groupes.cocher(g, 0);
    assert_eq!(groupes.place_a_gagner(), 10);
    groupes.cocher(g, 1);
    assert_eq!(
        groupes.coches(),
        Somme {
            fichiers: 2,
            noms: 3,
            octets: 10
        }
    );
    // Une règle ne propose pas de jeter ce qui ne rendrait rien ; l'utilisateur, lui, le peut.
    for (garder, coche) in [(Garder::Ancien, 2), (Garder::Recent, 0)] {
        groupes.cocher_sauf(garder);
        assert_eq!(coches(&groupes, g), [coche]);
        assert_eq!(
            groupes.coches(),
            Somme {
                fichiers: 1,
                noms: if coche == 0 { 2 } else { 1 },
                octets: 10
            }
        );
        assert!(groupes.cocher(g, 1), "il en reste un autre");
        assert!(!groupes.cocher(g, 2 - coche), "le dernier");
    }
}

/// Le dernier se voit avant qu'on y touche ; il change avec ce qui est coché.
#[test]
fn le_dernier_est_le_seul_qui_reste() {
    let mut groupes = Groupes::default();
    let g = groupes.ajouter(groupe(10, &[3, 1, 2]));
    let derniers = |groupes: &Groupes| {
        let rangs = 0..4;
        rangs
            .filter(|&rang| groupes.est_le_dernier(g, rang))
            .collect::<Vec<_>>()
    };
    assert_eq!(derniers(&groupes), Vec::<usize>::new());
    groupes.cocher(g, 0);
    groupes.cocher(g, 2);
    assert_eq!(derniers(&groupes), [1]);
    groupes.cocher_sauf(Garder::Recent);
    assert_eq!(derniers(&groupes), [0]);
    groupes.tout_decocher();
    assert_eq!(groupes.coches(), Somme::default());
    assert_eq!((derniers(&groupes), coches(&groupes, g)), (vec![], vec![]));
    groupes.retirer(g);
    assert_eq!(derniers(&groupes), Vec::<usize>::new());
}

/// Même contenu, pas la même place : un fichier creux rend moins que sa taille.
#[test]
fn un_fichier_creux_ne_rend_que_sa_place() {
    let place = |numero, place| exemplaire(numero, 1, 1, numero as u64, place);
    let g = Groupe::nouveau(100, vec![place(1, 100), place(2, 0), place(3, 30)]).unwrap();
    assert_eq!(g.gain(), 130, "le creux est celui qui reste");
    let mut groupes = Groupes::default();
    let g = groupes.ajouter(g);
    groupes.cocher(g, 1);
    assert_eq!(groupes.place_a_gagner(), 0);
    groupes.cocher(g, 2);
    assert_eq!(groupes.place_a_gagner(), 30);
    groupes.cocher_sauf(Garder::Recent);
    assert_eq!(groupes.place_a_gagner(), 100);
    groupes.cocher_sauf(Garder::Ancien);
    assert_eq!(groupes.place_a_gagner(), 30);
}

#[test]
fn les_groupes_vont_du_plus_gros_gain_au_plus_petit() {
    let mut groupes = Groupes::default();
    let petit = groupes.ajouter(groupe(1, &[1, 2]));
    let gros = groupes.ajouter(groupe(5, &[1, 2, 3]));
    let pareil = groupes.ajouter(groupe(10, &[1, 2]));
    assert_eq!(
        groupes.ordre(),
        [gros, pareil, petit],
        "à gain égal, le premier arrivé"
    );
    groupes.cocher_sauf(Garder::Recent);
    groupes.retirer(gros);
    groupes.retirer(gros);
    assert_eq!(groupes.ordre(), [pareil, petit]);
    assert!(groupes.groupe(gros).is_none() && !groupes.est_coche(gros, 0));
    assert_eq!(
        groupes.coches(),
        Somme {
            fichiers: 2,
            noms: 2,
            octets: 11
        }
    );
}

/// Ce qui n'est pas parti reste, coché comme il l'était ; un groupe réduit à un fichier n'en est plus un.
#[test]
fn un_groupe_a_qui_il_reste_deux_fichiers_reste() {
    let mut groupes = Groupes::default();
    let grand = groupes.ajouter(groupe(10, &[1, 2, 3, 4]));
    let deux = groupes.ajouter(groupe(10, &[1, 2, 3]));
    groupes.cocher_sauf(Garder::Recent);
    let rates = groupes.ajouter(groupe(4, &[1, 2]));
    groupes.cocher(rates, 0);
    groupes.oter(&[(grand, vec![1]), (deux, vec![0, 1]), (rates, vec![])]);
    let dates = |g| {
        let fichiers = groupes.groupe(g).unwrap().exemplaires().iter();
        fichiers.map(|e| e.modifie).collect::<Vec<_>>()
    };
    assert_eq!(dates(grand), [1, 3, 4]);
    assert_eq!(coches(&groupes, grand), [0, 1]);
    assert!(groupes.groupe(deux).is_none());
    assert_eq!(coches(&groupes, rates), [0]);
    assert_eq!(groupes.ordre(), [grand, rates]);
    assert_eq!(groupes.a_gagner(), 24);
    assert_eq!(groupes.place_a_gagner(), 24);
}

#[derive(Debug, Clone)]
enum Geste {
    Ajouter(u64, Vec<(u64, usize, u32, u64)>),
    Cocher(usize, usize),
    Decocher(usize, usize),
    Sauf(bool),
    ToutDecocher,
    Retirer(usize),
    RetirerTous(Vec<usize>),
    Oter(Vec<(usize, Vec<usize>)>),
}

fn gestes() -> impl Strategy<Value = Vec<Geste>> {
    let fichier = (0..4_u64, 1..3_usize, 0..2_u32, 0..5_u64);
    let geste = prop_oneof![
        3 => (1..5_u64, vec(fichier, 2..5)).prop_map(|(taille, fichiers)| Geste::Ajouter(taille, fichiers)),
        8 => (0..6_usize, 0..5_usize).prop_map(|(g, r)| Geste::Cocher(g, r)),
        4 => (0..6_usize, 0..5_usize).prop_map(|(g, r)| Geste::Decocher(g, r)),
        1 => any::<bool>().prop_map(Geste::Sauf),
        1 => Just(Geste::ToutDecocher),
        1 => (0..6_usize).prop_map(Geste::Retirer),
        1 => vec(0..6_usize, 0..4).prop_map(Geste::RetirerTous),
        3 => vec((0..6_usize, vec(0..5_usize, 0..4)), 0..3).prop_map(Geste::Oter),
    ];
    vec(geste, 1..40)
}

proptest::proptest! {
    #![proptest_config(reglages(1000))]

    #[test]
    fn un_exemplaire_reste_et_les_totaux_sont_justes(gestes in gestes()) {
        let mut groupes = Groupes::default();
        // Ce qui est coché, tenu à la main.
        let mut attendu: Vec<Option<Vec<bool>>> = Vec::new();
        for geste in gestes {
            match geste {
                Geste::Ajouter(taille, fichiers) => {
                    let un = |(numero, (date, noms, ailleurs, place)): (usize, (u64, usize, u32, u64))| {
                        exemplaire(numero as u128, noms, noms as u32 + ailleurs, date, place)
                    };
                    attendu.push(Some(vec![false; fichiers.len()]));
                    let groupe = Groupe::nouveau(taille, fichiers.into_iter().enumerate().map(un).collect());
                    prop_assert_eq!(groupes.ajouter(groupe.unwrap()), attendu.len() - 1);
                }
                Geste::Cocher(g, r) => {
                    let case = attendu.get_mut(g).and_then(Option::as_mut).filter(|cases| r < cases.len());
                    let permis = case.is_some_and(|cases| {
                        let permis = cases[r] || cases.iter().filter(|c| !**c).count() > 1;
                        cases[r] |= permis;
                        permis
                    });
                    prop_assert_eq!(groupes.cocher(g, r), permis);
                }
                Geste::Decocher(g, r) => {
                    if let Some(case) = attendu.get_mut(g).and_then(Option::as_mut).and_then(|c| c.get_mut(r)) {
                        *case = false;
                    }
                    groupes.decocher(g, r);
                }
                Geste::Sauf(recent) => {
                    for (g, cases) in attendu.iter_mut().enumerate() {
                        let Some(cases) = cases else { continue };
                        let dates = groupes.groupe(g).unwrap().exemplaires().iter().map(|e| e.modifie);
                        let dates: Vec<_> = dates.collect();
                        let voulue = if recent { dates.iter().max() } else { dates.iter().min() };
                        let garde = dates.iter().position(|date| Some(date) == voulue).unwrap();
                        let rend = |r: usize| {
                            let e = &groupes.groupe(g).unwrap().exemplaires()[r];
                            e.liens as usize == e.chemins.len()
                        };
                        *cases = (0..dates.len()).map(|r| r != garde && rend(r)).collect();
                    }
                    groupes.cocher_sauf(if recent { Garder::Recent } else { Garder::Ancien });
                }
                Geste::ToutDecocher => {
                    attendu.iter_mut().flatten().for_each(|cases| cases.fill(false));
                    groupes.tout_decocher();
                }
                Geste::RetirerTous(partis) => {
                    for &g in &partis {
                        if let Some(cases) = attendu.get_mut(g) {
                            *cases = None;
                        }
                    }
                    groupes.retirer_tous(&partis);
                }
                Geste::Oter(partis) => {
                    for (g, rangs) in &partis {
                        let Some(cases) = attendu.get_mut(*g) else { continue };
                        *cases = cases.take().and_then(|cases| {
                            let cases = cases.into_iter().enumerate();
                            let mut cases: Vec<_> = cases.filter(|(r, _)| !rangs.contains(r)).map(|(_, c)| c).collect();
                            // Celui qui restait est parti sans avoir été coché : un autre reste.
                            if cases.iter().all(|coche| *coche) && let Some(premier) = cases.first_mut() {
                                *premier = false;
                            }
                            (cases.len() > 1).then_some(cases)
                        });
                    }
                    groupes.oter(&partis);
                }
                Geste::Retirer(g) => {
                    if let Some(cases) = attendu.get_mut(g) {
                        *cases = None;
                    }
                    groupes.retirer(g);
                }
            }
            let mut somme = Somme::default();
            let mut a_jeter = Vec::new();
            for (g, cases) in attendu.iter().enumerate() {
                let Some(cases) = cases else {
                    prop_assert!(groupes.groupe(g).is_none());
                    continue;
                };
                let groupe = groupes.groupe(g).unwrap();
                let rangs: Vec<usize> = (0..cases.len()).filter(|&r| cases[r]).collect();
                prop_assert_eq!(&coches(&groupes, g), &rangs);
                prop_assert!(rangs.len() < cases.len(), "un exemplaire reste");
                for (r, coche) in cases.iter().enumerate() {
                    let dernier = !coche && rangs.len() + 1 == cases.len();
                    prop_assert_eq!(groupes.est_le_dernier(g, r), dernier);
                }
                for &r in &rangs {
                    let e = &groupe.exemplaires()[r];
                    somme.fichiers += 1;
                    somme.noms += e.chemins.len();
                    somme.octets += if e.liens as usize == e.chemins.len() { e.place } else { 0 };
                }
                if !rangs.is_empty() {
                    a_jeter.push((g, rangs));
                }
            }
            prop_assert_eq!(groupes.coches(), somme);
            let mut a_gagner = 0;
            for (g, _) in attendu.iter().enumerate().filter(|(_, cases)| cases.is_some()) {
                let groupe = groupes.groupe(g).unwrap();
                let rendus = groupe.exemplaires().iter();
                let rendus = rendus.map(|e| if e.liens as usize == e.chemins.len() { e.place } else { 0 });
                let (total, moindre) = (rendus.clone().sum::<u64>(), rendus.min().unwrap());
                prop_assert_eq!(groupe.gain(), total - moindre);
                a_gagner += groupe.gain();
            }
            prop_assert_eq!(groupes.a_gagner(), a_gagner);
            let dits: Vec<_> = groupes.a_jeter().map(|(g, _, rangs)| (g, rangs)).collect();
            prop_assert_eq!(dits, a_jeter);
            let gains: Vec<_> = groupes.ordre().iter().map(|&g| (Reverse(groupes.groupe(g).unwrap().gain()), g)).collect();
            prop_assert!(gains.is_sorted());
            prop_assert_eq!(gains.len(), attendu.iter().flatten().count());
        }
    }
}
