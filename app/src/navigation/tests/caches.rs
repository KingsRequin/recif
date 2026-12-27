//! « Fichiers cachés » (R827) : la même valeur pour tous les onglets de toutes les fenêtres, et pour le
//! menu du chemin.

use recif_core::entree::attr;
use recif_sys::attributs;

use super::*;

/// Le dossier `nom` de `racine`, avec un dossier et un fichier de chaque sorte : montrés, cachés, et
/// protégés de Windows.
fn garnir(racine: &Path, nom: &str) -> PathBuf {
    let dossier = racine.join(nom);
    for (sorte, attributs) in [
        ("vu", 0),
        ("cache", attr::CACHE),
        ("protege", attr::CACHE | attr::SYSTEME),
    ] {
        let sous = dossier.join(format!("{sorte}s"));
        let fichier = dossier.join(format!("{sorte}.txt"));
        fs::create_dir_all(&sous).unwrap();
        fs::write(&fichier, b"x").unwrap();
        if attributs != 0 {
            attributs::poser(&sous, attributs).unwrap();
            attributs::poser(&fichier, attributs).unwrap();
        }
    }
    dossier
}

const SANS: [&str; 2] = ["vus", "vu.txt"];
const AVEC: [&str; 4] = ["caches", "vus", "cache.txt", "vu.txt"];

fn choisir(nav: &mut Navigation, noms: &[&str]) {
    nav.panneau_mut().choisir(|selection, entrees| {
        for (n, nom) in noms.iter().enumerate() {
            let rang = entrees.iter().position(|e| e.nom == *nom).expect("montré");
            let ctrl = n > 0;
            selection.cliquer(entrees, rang, Modificateurs { ctrl, maj: false });
        }
    });
}

fn destinations(nav: &mut Navigation, reception: &mpsc::Receiver<(u64, Evenement)>) -> Vec<String> {
    derouler_le_dernier(nav);
    let lues = |nav: &Navigation| nav.menu().is_some_and(|m| m.destinations.is_some());
    finir_que(nav, reception, lues);
    let menu = nav.menu().unwrap();
    let destinations = menu.destinations.as_ref().unwrap().as_ref().unwrap();
    destinations.iter().map(|d| d.nom.clone()).collect()
}

#[test]
fn la_bascule_vaut_pour_tous_les_onglets_et_fenetres() {
    let (_tmp, racine) = dossier_d_essai();
    let (a, b) = (garnir(&racine, "a"), garnir(&racine, "b"));
    let (envoi, reception) = mpsc::channel();
    let (envoi_2, reception_2) = mpsc::channel();
    // Deux onglets et un second panneau dans l'une, un onglet dans l'autre.
    let mut une = Navigation::new(&a, poste(1, &envoi));
    une.nouvel_onglet_sur(&b);
    une.ouvrir_le_second();
    let mut autre = Navigation::new(&a, poste(2, &envoi_2));
    finir(&mut une, &reception);
    finir(&mut autre, &reception_2);
    assert_eq!(noms(&une), SANS);
    assert_eq!(noms(&autre), SANS);

    une.montrer_les_caches(true);
    autre.montrer_les_caches(true);
    finir(&mut une, &reception);
    finir(&mut autre, &reception_2);
    let montre = |nav: &Navigation, cote| {
        let rangee = nav.rangee(cote).expect("panneau là");
        let contenu = rangee.panneau().contenu();
        let noms = contenu
            .entrees()
            .iter()
            .map(|e| e.nom.to_string_lossy().into_owned());
        noms.collect::<Vec<_>>()
    };
    assert_eq!(montre(&une, Cote::Premier), AVEC);
    assert_eq!(montre(&une, Cote::Second), AVEC);
    assert_eq!(noms(&autre), AVEC);
    // L'onglet qui n'était pas montré, quand il se montre ; et une fenêtre née ensuite.
    une.activer_onglet(0);
    finir(&mut une, &reception);
    assert_eq!(une.panneau().emplacement(), a);
    assert_eq!(noms(&une), AVEC);
    let (envoi_3, reception_3) = mpsc::channel();
    let mut nee = Navigation::new(&b, poste(3, &envoi_3));
    finir(&mut nee, &reception_3);
    assert_eq!(noms(&nee), AVEC);
}

#[test]
fn un_fichier_cache_arrive_selon_la_bascule() {
    // La surveillance armée avant la bascule ne juge plus à sa place.
    let (_tmp, racine) = dossier_d_essai();
    let a = garnir(&racine, "a");
    let (envoi, reception) = mpsc::channel();
    let mut nav = Navigation::new(&a, poste(1, &envoi));
    finir(&mut nav, &reception);
    nav.montrer_les_caches(true);
    finir(&mut nav, &reception);
    fs::write(a.join("neuf.tmp"), b"x").unwrap();
    attributs::poser(&a.join("neuf.tmp"), attr::CACHE).unwrap();
    fs::write(a.join("z.txt"), b"x").unwrap();
    let arrive = |nav: &Navigation, nom: &str| noms(nav).iter().any(|n| n == nom);
    finir_que(&mut nav, &reception, |nav| arrive(nav, "z.txt"));
    assert!(arrive(&nav, "neuf.tmp"));
}

#[test]
fn eteindre_retire_les_caches_du_choix() {
    let (_tmp, racine) = dossier_d_essai();
    let a = garnir(&racine, "a");
    let (envoi, reception) = mpsc::channel();
    let mut nav = Navigation::new(&a, poste(1, &envoi));
    nav.montrer_les_caches(true);
    finir(&mut nav, &reception);
    choisir(&mut nav, &["cache.txt", "vu.txt"]);
    let choisis = |nav: &Navigation| {
        let contenu = nav.panneau().contenu();
        let choisies = contenu.selection.choisies(contenu.entrees());
        let noms = choisies
            .map(|e| e.nom.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        (noms, contenu.selection.bilan().0)
    };
    assert_eq!(choisis(&nav).1, 2);
    nav.montrer_les_caches(false);
    finir(&mut nav, &reception);
    // Ce qui ne se voit plus ne se supprime pas avec le reste.
    assert_eq!(choisis(&nav), (vec!["vu.txt".to_owned()], 1));
    // Rallumée, elle ne le reprend pas.
    nav.montrer_les_caches(true);
    finir(&mut nav, &reception);
    assert_eq!(choisis(&nav), (vec!["vu.txt".to_owned()], 1));
}

#[test]
fn eteindre_ferme_sans_rien_dire_le_renommage_d_un_cache() {
    let (_tmp, racine) = dossier_d_essai();
    let a = garnir(&racine, "a");
    let (envoi, reception) = mpsc::channel();
    let mut nav = Navigation::new(&a, poste(1, &envoi));
    for (nom, reste) in [("cache.txt", false), ("vu.txt", true)] {
        nav.montrer_les_caches(true);
        finir(&mut nav, &reception);
        choisir(&mut nav, &[nom]);
        assert!(nav.panneau_mut().commencer_renommage().is_some());
        // La bascule vient d'une autre fenêtre : celle-ci n'a pas validé le nom.
        nav.montrer_les_caches(false);
        finir(&mut nav, &reception);
        assert_eq!(nav.panneau().renommage().is_some(), reste, "{nom}");
        // Le fichier n'a pas changé : l'avis de R166 serait faux.
        assert_eq!(nav.panneau_mut().prendre_renommage_perdu(), None, "{nom}");
        nav.panneau_mut().abandonner_nom();
    }
}

#[test]
fn le_menu_du_chemin_suit_la_bascule() {
    let (_tmp, racine) = dossier_d_essai();
    let a = garnir(&racine, "a");
    let (envoi, reception) = mpsc::channel();
    let mut nav = Navigation::new(&a, poste(1, &envoi));
    finir(&mut nav, &reception);
    assert_eq!(destinations(&mut nav, &reception), ["vus"]);
    // Ouvert, il se ferme : il montrerait l'ancienne valeur.
    nav.montrer_les_caches(true);
    assert!(nav.menu().is_none());
    finir(&mut nav, &reception);
    assert_eq!(destinations(&mut nav, &reception), ["caches", "vus"]);
}

#[test]
fn une_fenetre_cachee_suit_la_bascule_en_se_rouvrant() {
    let (_tmp, racine) = dossier_d_essai();
    let a = garnir(&racine, "a");
    let (envoi, reception) = mpsc::channel();
    let mut nav = Navigation::new(&a, poste(1, &envoi));
    finir(&mut nav, &reception);
    nav.suspendre();
    nav.montrer_les_caches(true);
    assert!(!nav.panneau().lit_encore());
    nav.recommencer(&a);
    finir(&mut nav, &reception);
    assert_eq!(noms(&nav), AVEC);
}
