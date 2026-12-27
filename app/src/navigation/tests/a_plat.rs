//! La vue à plat d'un onglet caché.

use super::*;

/// Deux onglets, le premier à plat et caché, qui attend une relecture.
fn a_plat_cache() -> (
    tempfile::TempDir,
    Navigation,
    mpsc::Receiver<(u64, Evenement)>,
) {
    let (tmp, t) = dossier_d_essai();
    for dossier in ["a", "c"] {
        fs::create_dir(t.join(dossier)).unwrap();
    }
    fs::write(t.join(r"a\x.txt"), b"x").unwrap();
    let (envoi, reception) = mpsc::channel();
    let mut nav = Navigation::new(&t.join("a"), poste(1, &envoi));
    finir(&mut nav, &reception);
    nav.panneau_mut().mettre_a_plat(true);
    nav.nouvel_onglet_sur(&t.join("c"));
    finir(&mut nav, &reception);
    let premier = nav.tous_les_panneaux().next().unwrap();
    let demande = Lecture::Changements {
        generation: premier.generation_de_la_surveillance(),
        changements: vec![Changement::ARelire],
        lus: HashMap::new(),
    };
    livrer_au_premier(&mut nav, demande);
    assert!(attend(&nav));
    (tmp, nav, reception)
}

fn livrer_au_premier(nav: &mut Navigation, lecture: Lecture) {
    let onglet = nav.active().numero_de(0).unwrap();
    nav.recevoir(Evenement::Lecture { onglet, lecture });
}

fn attend(nav: &Navigation) -> bool {
    nav.tous_les_panneaux().next().unwrap().relecture_attendue()
}

fn generation(nav: &Navigation) -> u64 {
    nav.tous_les_panneaux().next().unwrap().generation
}

#[test]
fn un_onglet_a_plat_cache_ne_se_relit_qu_a_son_retour() {
    let (_tmp, mut nav, reception) = a_plat_cache();
    let avant = generation(&nav);
    let heure = Lecture::RelireAPlat { generation: avant };
    livrer_au_premier(&mut nav, heure);
    assert_eq!(generation(&nav), avant, "caché, rien ne se lit");
    assert!(attend(&nav));
    nav.activer_onglet(0);
    assert_ne!(generation(&nav), avant);
    finir(&mut nav, &reception);
    assert_eq!(noms(&nav), ["x.txt"]);
}

#[test]
fn un_onglet_a_plat_remontre_avant_l_heure_l_attend() {
    let (_tmp, mut nav, _reception) = a_plat_cache();
    let avant = generation(&nav);
    // L'heure d'une lecture d'avant ne compte pas.
    let perimee = Lecture::RelireAPlat {
        generation: avant - 1,
    };
    livrer_au_premier(&mut nav, perimee);
    nav.activer_onglet(0);
    assert_eq!(generation(&nav), avant);
    assert!(attend(&nav));
}
