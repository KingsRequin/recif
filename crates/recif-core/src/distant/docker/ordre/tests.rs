use essais_par_regles::prelude::*;

use super::super::Vu;
use super::*;

fn id(numero: usize) -> IdConteneur {
    IdConteneur::new(&format!("{numero:064x}")).unwrap()
}

/// Un conteneur nommé comme son service, et son étiquette de dépendances.
fn conteneur(numero: usize, service: &str, depend_de: &str) -> Conteneur {
    let id = id(numero);
    let (projet, dossier) = ("p", "/srv/p");
    let champs = [
        id.texte(),
        service,
        "i",
        "running",
        "",
        projet,
        dossier,
        service,
        "False",
        depend_de,
    ];
    Vu::new(champs.map(str::to_owned)).unwrap().conteneur
}

fn reglage(reseau: &str, jetable: bool) -> Reglage {
    Reglage {
        reseau: reseau.to_owned(),
        jetable,
    }
}

/// Les numéros, par niveau, et si l'ordre est sûr.
fn rangs(vises: &[Conteneur], reseaux: &[(usize, String)]) -> (Vec<Vec<usize>>, bool) {
    let reglages = (reseaux.iter()).map(|(n, reseau)| (id(*n), reglage(reseau, false)));
    let ordre = ranger(vises, Some(&reglages.collect()));
    let numero = |id: &IdConteneur| usize::from_str_radix(id.texte(), 16).unwrap();
    let niveaux = ordre.niveaux.iter();
    let niveaux = niveaux.map(|niveau| niveau.iter().map(numero).collect());
    (niveaux.collect(), ordre.sur)
}

#[test]
fn ce_dont_un_autre_depend_passe_avant() {
    let vises = [
        conteneur(
            1,
            "app",
            "base:service_healthy:true,cache:service_started:false",
        ),
        conteneur(2, "base", ""),
        conteneur(3, "cache", "base:service_started:false"),
        conteneur(4, "seul", ""),
    ];
    let attendu = vec![vec![2, 4], vec![3], vec![1]];
    assert_eq!(rangs(&vises, &[]), (attendu, true));
}

/// Un service à plusieurs conteneurs : tous passent avant.
#[test]
fn chaque_conteneur_d_un_service_compte() {
    let vises = [
        conteneur(1, "app", "base"),
        conteneur(2, "base", ""),
        conteneur(3, "base", ""),
    ];
    assert_eq!(rangs(&vises, &[]), (vec![vec![2, 3], vec![1]], true));
}

/// « client » passe par le réseau de « vpn », et son nom vient avant : sans l'ordre, Docker le refuserait.
#[test]
fn celui_qui_prete_son_reseau_passe_avant() {
    let vises = [conteneur(1, "client", ""), conteneur(2, "vpn", "")];
    let attendu = (vec![vec![2], vec![1]], true);
    let par_id = format!("container:{}", id(2).texte());
    for reseau in [
        par_id.as_str(),
        "container:vpn",
        "service:vpn",
        "container:/vpn",
    ] {
        let reseaux = [(1, reseau.to_owned()), (2, "bridge".to_owned())];
        assert_eq!(rangs(&vises, &reseaux), attendu, "{reseau}");
    }
    // Celui d'un conteneur que l'action ne vise pas, ou un réseau ordinaire, ne change rien.
    for reseau in [
        "container:ailleurs",
        "container:",
        "host",
        "none",
        "vpn",
        "service:autre",
    ] {
        let reseaux = [(1, reseau.to_owned()), (2, "bridge".to_owned())];
        assert_eq!(
            rangs(&vises, &reseaux),
            (vec![vec![1, 2]], true),
            "{reseau}"
        );
    }
}

/// Un cycle ne bloque rien : ceux qui n'en sont pas gardent leur ordre, les autres suivent, et c'est dit.
#[test]
fn un_cycle_ne_bloque_rien_et_se_dit() {
    let vises = [
        conteneur(1, "a", "b"),
        conteneur(2, "b", "a"),
        conteneur(3, "c", "d"),
        conteneur(4, "d", ""),
    ];
    let attendu = vec![vec![4], vec![3], vec![1, 2]];
    assert_eq!(rangs(&vises, &[]), (attendu, false));
    let seul = [conteneur(1, "a", "a")];
    assert_eq!(rangs(&seul, &[]), (vec![vec![1]], false));
}

#[test]
fn une_etiquette_illisible_ne_bloque_rien_et_se_dit() {
    for etiquette in [
        ":service_started:false",
        "base:a:b:c",
        ",",
        "base,,cache",
        "ba se",
        "base\n",
        "$(id)",
    ] {
        assert_eq!(services(etiquette), None, "{etiquette:?}");
        let vises = [
            conteneur(1, "app", etiquette),
            conteneur(2, "base", ""),
            conteneur(3, "avant", "base"),
        ];
        let attendu = vec![vec![1, 2], vec![3]];
        assert_eq!(rangs(&vises, &[]), (attendu, false), "{etiquette:?}");
    }
    // Un service absent du projet n'est pas une erreur : il est facultatif, ou d'un autre profil.
    let vises = [conteneur(1, "app", "absent:service_started:false")];
    assert_eq!(rangs(&vises, &[]), (vec![vec![1]], true));
    // Les réseaux ne se sont pas lus.
    let ordre = ranger(&vises, None);
    assert_eq!((ordre.niveaux.concat(), ordre.sur), (vec![id(1)], false));
}

#[test]
fn les_reglages_se_lisent_ou_se_rejettent() {
    let ligne = |numero, reseau: &str, jetable: bool| {
        let champs = serde_json::json!([id(numero).texte(), reseau, jetable]);
        format!("recif:{champs}\n")
    };
    let bonne = format!(
        "bonjour\n{}{}",
        ligne(1, "bridge", false),
        ligne(2, "container:x", true)
    );
    let lus = lire_les_reglages(bonne.as_bytes()).unwrap();
    assert_eq!(lus.len(), 2);
    assert_eq!(lus[&id(1)], reglage("bridge", false));
    assert_eq!(lus[&id(2)], reglage("container:x", true));
    for mauvaise in [
        bonne.trim_end().to_owned(),
        ligne(1, "a", false) + &ligne(1, "b", false),
        "recif:[\"web\",\"bridge\",false]\n".to_owned(),
        "recif:[\"a\"]\n".to_owned(),
        // Un Docker qui ne dirait pas si le conteneur s'efface.
        ligne(1, "a", false).replace(",false", ""),
        ligne(1, "a", false).replace("false", "null"),
    ] {
        let lus = lire_les_reglages(mauvaise.as_bytes());
        assert_eq!(lus, Err(PanneDocker::Illisible), "{mauvaise:?}");
    }
}

proptest! {
    #![proptest_config(reglages(500))]

    /// Quoi que disent les étiquettes, chacun part une fois, et un ordre sûr met chaque dépendance avant.
    #[test]
    fn personne_ne_manque_ni_ne_passe_deux_fois(liens in vec(vec(0_usize..8, 0..4), 1..8)) {
        let vises: Vec<_> = (liens.iter().enumerate())
            .map(|(n, liens)| {
                let noms: Vec<_> = liens.iter().map(|vers| format!("s{vers}")).collect();
                conteneur(n, &format!("s{n}"), &noms.join(","))
            })
            .collect();
        let (niveaux, sur) = rangs(&vises, &[]);
        prop_assert!(niveaux.iter().all(|niveau| !niveau.is_empty()));
        let mut tous = niveaux.concat();
        tous.sort_unstable();
        prop_assert_eq!(tous, (0..liens.len()).collect::<Vec<_>>());
        let niveau = |n: usize| niveaux.iter().position(|niveau| niveau.contains(&n));
        if sur {
            for (n, liens) in liens.iter().enumerate() {
                for &vers in liens.iter().filter(|&&vers| vers < niveaux.concat().len()) {
                    prop_assert!(niveau(vers) < niveau(n));
                }
            }
        }
    }
}

/// L'identifiant écrit en court, comme `docker ps` le montre, désigne aussi le prêteur.
#[test]
fn un_reseau_emprunte_par_un_identifiant_court() {
    let vises = [conteneur(1, "a", ""), conteneur(2, "b", "")];
    let mut vises = vises;
    let long = "ab".repeat(32);
    vises[1].id = IdConteneur::new(&long).unwrap();
    assert_eq!(
        preteur(&vises, &format!("container:{}", &long[..12])),
        Some(vec![1])
    );
    assert_eq!(preteur(&vises, "container:ab"), Some(vec![]));
}
