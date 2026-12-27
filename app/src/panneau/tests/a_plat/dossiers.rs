//! Beaucoup de dossiers partis ou renommés d'un coup dans une grande vue à plat.

use recif_sys::liste::BilanAPlat;

use super::*;
use crate::panneau::a_plat::REGARDS;

/// Une vue à plat de `fichiers` fichiers, également répartis dans `dossiers` dossiers `d0\s`, `d1\s`…
/// Rien n'est sur le disque.
fn grande(fichiers: usize, dossiers: usize) -> Panneau {
    let (mut p, _) = panneau();
    let mut bilan = BilanAPlat::default();
    bilan.dossiers.insert(OsString::new());
    for d in 0..dossiers {
        bilan.dossiers.insert(format!("d{d}").into());
        bilan.dossiers.insert(format!(r"d{d}\s").into());
    }
    let nom = |i: usize| format!(r"d{}\s\fichier {}.txt", i % dossiers, i / dossiers);
    let entree = |i| Entree {
        nom: nom(i).into(),
        ..Entree::default()
    };
    let mut entrees: Vec<Entree> = (0..fichiers).map(entree).collect();
    trier(&mut entrees, &p.tri());
    p.contenu.borrow_mut().remplacer(entrees);
    let mut a_plat = crate::panneau::a_plat::APlat::default();
    a_plat.lu(Some(bilan), Duration::ZERO);
    p.a_plat = Some(a_plat);
    p
}

fn partis(dossiers: usize) -> Vec<Changement> {
    (0..dossiers)
        .map(|d| Changement::Supprime(format!("d{d}").into()))
        .collect()
}

fn renommes(dossiers: usize) -> Vec<Changement> {
    (0..dossiers)
        .map(|d| renomme(&format!("d{d}"), &format!("r{d}")))
        .collect()
}

#[test]
fn chaque_fichier_n_est_regarde_qu_une_fois_quel_que_soit_le_nombre_de_dossiers() {
    for changements in [partis(100), renommes(100)] {
        let mut p = grande(2_000, 200);
        let renomme = matches!(changements[0], Changement::Renomme { .. });
        REGARDS.set(0);
        p.changer(changements, HashMap::new());
        let regards = REGARDS.get();
        assert!(regards <= 20_000, "{regards} regards pour 2 000 fichiers");
        let ailleurs = noms(&p).iter().filter(|nom| nom.starts_with('r')).count();
        assert_eq!(ailleurs, if renomme { 1_000 } else { 0 });
        assert_eq!(noms(&p).len(), 1_000 + ailleurs);
    }
}

#[test]
fn des_dossiers_renommes_a_la_suite_emmenent_leurs_fichiers() {
    let mut p = grande(6, 3);
    choisir(&mut p, &[r"d0\s\fichier 0.txt", r"d1\s\fichier 0.txt"]);
    // d0 devient d9, son sous-dossier t, puis d9 part dans d2 ; d1 prend le nom libre de d0.
    let salve = vec![
        renomme("d0", "d9"),
        renomme(r"d9\s", r"d9\t"),
        renomme("d9", r"d2\d9"),
        renomme("d1", "d0"),
    ];
    p.changer(salve, HashMap::new());
    let mut lus = noms(&p);
    lus.sort();
    // « d0 » est à la fois un ancien nom et un nouveau : ses fichiers s'en vont jusqu'à la relecture.
    assert_eq!(lus, [r"d2\s\fichier 0.txt", r"d2\s\fichier 1.txt"]);
    assert!(p.relecture_attendue());

    let mut p = grande(4, 2);
    choisir(&mut p, &[r"d0\s\fichier 0.txt"]);
    let salve = vec![
        renomme("d0", "d9"),
        renomme(r"d9\s", r"d9\t"),
        renomme("d9", r"d1\d9"),
        Changement::Supprime(r"d1\s".into()),
    ];
    p.changer(salve, HashMap::new());
    let attendus = [r"d1\d9\t\fichier 0.txt", r"d1\d9\t\fichier 1.txt"];
    assert_eq!(noms(&p), attendus);
    assert_eq!(choisis(&p), [attendus[0]]);
}

#[test]
fn de_grands_dossiers_emportes_d_un_bloc_gardent_le_choix_et_la_recherche() {
    let mut p = grande(2_000, 4);
    p.ouvrir_recherche();
    p.filtrer("fichier 49");
    let montres = noms(&p).len();
    choisir(&mut p, &[r"d0\s\fichier 49.txt", r"d1\s\fichier 49.txt"]);
    let salve = vec![
        Changement::Supprime(r"d1\s\fichier 49.txt".into()),
        renomme("d0", "r0"),
        Changement::Supprime("d1".into()),
        Changement::Supprime(r"r0\s\fichier 490.txt".into()),
    ];
    p.changer(salve, HashMap::new());
    assert_eq!(choisis(&p), [r"r0\s\fichier 49.txt"]);
    assert_eq!(noms(&p).len(), montres * 3 / 4 - 1);
    assert!(
        !noms(&p)
            .iter()
            .any(|n| n.starts_with("d0") || n.starts_with("d1"))
    );
    p.filtrer("");
    assert_eq!(noms(&p).len(), 1_499);
}

#[test]
fn ce_qui_arrive_a_un_fichier_suit_son_dossier() {
    let mut p = grande(6, 3);
    let salve = vec![
        // Parti, puis son dossier renommé : il ne revient pas sous le nouveau nom.
        Changement::Supprime(r"d0\s\fichier 0.txt".into()),
        renomme("d0", "d8"),
        // Le même nom, dans un dossier qui a pris la place : c'est un autre fichier.
        renomme("d1", "d0"),
        Changement::Supprime(r"d0\s\fichier 1.txt".into()),
        // Renommé dans un dossier qui s'en va.
        renomme(r"d2\s\fichier 0.txt", r"d2\s\autre.txt"),
        Changement::Supprime("d2".into()),
    ];
    p.changer(salve, HashMap::new());
    // d0 est un ancien nom et un nouveau : rien ne reste, tout se relira.
    assert_eq!(noms(&p), [""; 0]);
    assert!(p.relecture_attendue());

    let mut p = grande(6, 3);
    let salve = vec![
        Changement::Supprime(r"d0\s\fichier 0.txt".into()),
        renomme("d0", "d8"),
        Changement::Supprime(r"d8\s\fichier 1.txt".into()),
        Changement::Supprime("d2".into()),
    ];
    p.changer(salve, HashMap::new());
    assert_eq!(noms(&p), [r"d1\s\fichier 0.txt", r"d1\s\fichier 1.txt"]);
}

#[test]
#[ignore = "une mesure, pas une vérification"]
fn mesure_des_dossiers_partis() {
    for (quoi, salve) in [
        ("partis", partis as fn(usize) -> Vec<Changement>),
        ("renommés", renommes),
    ] {
        for dossiers in [1, 20, 100, 300] {
            let mut durees: Vec<Duration> = (0..5)
                .map(|_| {
                    let mut p = grande(100_000, 1_000);
                    let changements = salve(dossiers);
                    let debut = Instant::now();
                    p.changer(changements, HashMap::new());
                    debut.elapsed()
                })
                .collect();
            durees.sort();
            println!(
                "{dossiers} dossiers {quoi} : {:?} (médiane de 5)",
                durees[2]
            );
        }
    }
}

#[test]
#[ignore = "une mesure, pas une vérification"]
fn mesure_des_salves_gardees() {
    let mut p = grande(100_000, 1_000);
    p.actualiser();
    let generation = p.generation;
    for salve_n in 0..50 {
        let modifies = (0..200).map(|i| {
            let i = salve_n * 200 + i;
            Changement::Supprime(format!(r"d{}\s\fichier {}.txt", i % 1_000, i / 1_000).into())
        });
        p.changer(modifies.collect(), HashMap::new());
    }
    let debut = Instant::now();
    let entrees = p.contenu().entrees().to_vec();
    let lot = Lecture::Lot {
        generation,
        tri: p.tri(),
        entrees,
    };
    p.recevoir(lot);
    println!("copie et lot : {:?}", debut.elapsed());
    let debut = Instant::now();
    p.recevoir(Lecture::Fin {
        generation,
        resultat: Ok(()),
        bilan: p.bilan_a_plat().cloned(),
    });
    println!("fin et 50 salves gardées : {:?}", debut.elapsed());
    assert_eq!(p.contenu().entrees().len(), 90_000);
}

/// Trouvé par les essais par règles (`regles.rs`).
#[test]
fn un_fichier_renomme_puis_remplace_par_un_dossier_ne_laisse_pas_son_choix_a_un_autre() {
    let mut p = grande(2, 1);
    choisir(&mut p, &[r"d0\s\fichier 0.txt"]);
    // Renommé puis effacé ; un autre fichier prend son premier nom, un dossier le second.
    let salve = vec![
        renomme(r"d0\s\fichier 0.txt", r"d0\s\neuf"),
        Changement::Supprime(r"d0\s\neuf".into()),
        Changement::Ajoute(r"d0\s\fichier 0.txt".into()),
        Changement::Ajoute(r"d0\s\neuf".into()),
    ];
    let lu = |nom: &str, est_dossier| {
        let entree = Entree {
            nom: nom.into(),
            est_dossier,
            ..Entree::default()
        };
        (OsString::from(nom), entree)
    };
    let lus = [lu(r"d0\s\fichier 0.txt", false), lu(r"d0\s\neuf", true)];
    p.changer(salve, HashMap::from(lus));
    assert_eq!(choisis(&p), [""; 0]);
    assert_eq!(
        noms(&p),
        [r"d0\s\fichier 0.txt", r"d0\s\fichier 1.txt"],
        "le nouveau se montre"
    );
    assert!(p.relecture_attendue(), "le dossier neuf se lit");
}

/// Trouvé par les essais par règles (`regles.rs`).
#[test]
fn un_fichier_puis_son_dossier_renommes_ne_laissent_pas_le_choix_a_un_nouveau_venu() {
    let mut p = grande(2, 1);
    choisir(&mut p, &[r"d0\s\fichier 0.txt"]);
    let salve = vec![
        renomme(r"d0\s\fichier 0.txt", r"d0\s\autre.txt"),
        renomme("d0", "d1"),
        Changement::Ajoute(r"d1\s\fichier 0.txt".into()),
    ];
    let neuf = OsString::from(r"d1\s\fichier 0.txt");
    let entree = Entree {
        nom: neuf.clone(),
        ..Entree::default()
    };
    p.changer(salve, HashMap::from([(neuf, entree)]));
    assert_eq!(choisis(&p), [""; 0]);
    let attendus = [r"d1\s\fichier 0.txt", r"d1\s\fichier 1.txt"];
    assert_eq!(noms(&p), attendus, "« autre.txt » vient avec la relecture");
    assert!(p.relecture_attendue());
}

/// Trouvé par les essais par règles (`regles.rs`).
#[test]
fn un_dossier_qui_prend_le_nom_d_un_autre_renomme_puis_supprime_n_en_a_pas_le_choix() {
    let mut p = grande(2, 2);
    choisir(&mut p, &[r"d0\s\fichier 0.txt"]);
    let salve = vec![
        renomme("d0", "d9"),
        Changement::Supprime("d9".into()),
        renomme("d1", "d0"),
    ];
    p.changer(salve, HashMap::new());
    assert_eq!(choisis(&p), [""; 0]);
    assert!(p.relecture_attendue());
}

/// Trouvé par les essais par règles (`regles.rs`).
#[test]
fn le_choix_d_un_fichier_renomme_part_avec_son_dossier() {
    let mut p = grande(2, 2);
    choisir(&mut p, &[r"d0\s\fichier 0.txt"]);
    // « d1\s » prend la place de « d0\s », qui n'avait plus de « fichier 0.txt » sous ce nom.
    let salve = vec![
        renomme(r"d0\s\fichier 0.txt", r"d0\s\autre.txt"),
        Changement::Supprime("d0".into()),
        renomme("d1", "d0"),
        Changement::Modifie(r"d0\s\fichier 0.txt".into()),
    ];
    let nom = OsString::from(r"d0\s\fichier 0.txt");
    let entree = Entree {
        nom: nom.clone(),
        ..Entree::default()
    };
    p.changer(salve, HashMap::from([(nom, entree)]));
    assert_eq!(choisis(&p), [""; 0]);
    assert_eq!(noms(&p), [r"d0\s\fichier 0.txt"]);
}

/// Trouvé par les essais par règles (`regles.rs`).
#[test]
fn un_fichier_renomme_dans_un_dossier_qui_en_remplace_un_autre_n_en_a_pas_le_choix() {
    let (_racine, mut p, _rx) = banc(&[r"a\x.txt", r"a\y.txt", r"b\x.txt"]);
    choisir(&mut p, &[r"b\x.txt"]);
    // « a\x.txt », jamais choisi, finit en « b\y.txt ».
    let salve = vec![
        Changement::Supprime(r"a\y.txt".into()),
        renomme(r"a\x.txt", r"a\y.txt"),
        Changement::Supprime("b".into()),
        renomme("a", "b"),
    ];
    p.changer(salve, HashMap::new());
    assert_eq!(choisis(&p), [""; 0]);
}

/// Le choix d'avant un appui (un rectangle en cours) revient avec Échap : il oublie comme l'autre.
#[test]
fn le_choix_retenu_ne_passe_pas_au_fichier_d_un_dossier_qui_en_remplace_un_autre() {
    // Peu de fichiers, dont chaque changement est rendu ; puis assez pour que la liste se refasse d'un bloc.
    for fichiers in [2, 2_000] {
        let mut p = grande(fichiers, 2);
        choisir(&mut p, &[r"d0\s\fichier 0.txt"]);
        p.retenir_le_choix();
        p.changer(
            vec![Changement::Supprime("d0".into()), renomme("d1", "d0")],
            HashMap::new(),
        );
        assert_eq!(noms(&p).len(), fichiers / 2);
        p.contenu.borrow_mut().rendre_le_choix_retenu();
        assert_eq!(choisis(&p), [""; 0], "{fichiers} fichiers");
    }
}
