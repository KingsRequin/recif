//! L'instance unique : le premier lancement prend la main, les suivants lui transmettent leur
//! demande par `WM_COPYDATA`. Chaque test a son propre nom : ils tournent en parallèle.

use std::path::Path;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use recif_sys::instance::{
    Demande, chemin_des_unites, prendre, prendre_ou_transmettre, unites_du_chemin,
};

/// Assez long pour une réponse sur une machine chargée.
const ATTENTE: Duration = Duration::from_secs(10);

/// Un nom propre au test et au processus : deux exécutions en même temps ne se croisent pas.
fn nom(test: &str) -> String {
    format!("essai-{test}-{}", std::process::id())
}

fn ouvrir(chemin: &str) -> Demande {
    Demande::Ouvrir {
        chemin: Some(unites_du_chemin(Path::new(chemin))),
    }
}

#[test]
fn le_premier_prend_la_main() {
    let nom = nom("premier");
    let recepteur = prendre_ou_transmettre(&nom, &Demande::Quitter).expect("instance");
    assert!(recepteur.is_some());
}

#[test]
fn le_second_transmet_sa_demande_au_premier() {
    let nom = nom("second");
    let premier = prendre_ou_transmettre(&nom, &ouvrir(r"C:\"))
        .expect("instance")
        .expect("le premier prend la main");
    let (envoi, reception) = mpsc::channel();
    premier.recevoir(Box::new(move |demande, _| {
        let _ = envoi.send(demande);
    }));

    let demande = ouvrir(r"E:\Reçus\a b");
    let second = {
        let (nom, demande) = (nom.clone(), demande.clone());
        thread::spawn(move || prendre_ou_transmettre(&nom, &demande).map(|r| r.is_some()))
    };
    assert!(
        !second.join().expect("fil du second").expect("transmission"),
        "le second ne prend pas la main"
    );
    assert_eq!(
        reception.recv_timeout(ATTENTE).expect("demande reçue"),
        demande
    );
}

#[test]
fn un_chemin_hors_unicode_traverse_le_tuyau_intact() {
    use std::os::windows::ffi::OsStringExt;
    let nom = nom("hors-unicode");
    let premier = prendre_ou_transmettre(&nom, &ouvrir(r"C:\"))
        .expect("instance")
        .expect("le premier prend la main");
    let (envoi, reception) = mpsc::channel();
    premier.recevoir(Box::new(move |demande, _| {
        let _ = envoi.send(demande);
    }));

    // a, U+D800 seul, b : un nom de dossier que le texte abîmerait.
    let casse = std::ffi::OsString::from_wide(&[0x61, 0xD800, 0x62]);
    let chemin = Path::new(r"E:\Dossiers").join(casse);
    let demande = Demande::Ouvrir {
        chemin: Some(unites_du_chemin(&chemin)),
    };
    let second = {
        let nom = nom.clone();
        thread::spawn(move || prendre_ou_transmettre(&nom, &demande).map(|r| r.is_some()))
    };
    assert!(!second.join().expect("fil du second").expect("transmission"));
    let Demande::Ouvrir { chemin: Some(recu) } = reception.recv_timeout(ATTENTE).expect("reçue")
    else {
        panic!("une demande d'ouverture était attendue");
    };
    assert_eq!(chemin_des_unites(&recu), chemin);
}

#[test]
fn une_demande_arrivee_avant_le_rappel_lui_est_remise() {
    let nom = nom("en-attente");
    let premier = prendre_ou_transmettre(&nom, &ouvrir(r"C:\"))
        .expect("instance")
        .expect("le premier prend la main");
    let second = {
        let nom = nom.clone();
        thread::spawn(move || prendre_ou_transmettre(&nom, &Demande::Quitter).map(|r| r.is_none()))
    };
    assert!(second.join().expect("fil du second").expect("transmission"));
    // Acceptée au plus tard maintenant ; le rappel ne sera branché que plus tard (un démarrage
    // lent).
    let acceptee_au_plus_tard = Instant::now();
    thread::sleep(Duration::from_millis(20));
    let (envoi, reception) = mpsc::channel();
    premier.recevoir(Box::new(move |demande, acceptee| {
        let _ = envoi.send((demande, acceptee));
    }));
    let (demande, acceptee) = reception.recv_timeout(ATTENTE).expect("demande remise");
    assert_eq!(demande, Demande::Quitter);
    // Datée de son acceptation, pas du branchement : un arrêt vieilli ne vaut plus (R136).
    assert!(acceptee <= acceptee_au_plus_tard);
}

#[test]
fn apres_le_drop_un_nouvel_appel_prend_la_main() {
    let nom = nom("apres-drop");
    let premier = prendre_ou_transmettre(&nom, &Demande::Quitter).expect("instance");
    assert!(premier.is_some());
    drop(premier);
    let encore = prendre_ou_transmettre(&nom, &Demande::Quitter).expect("instance");
    assert!(encore.is_some(), "la main est libre après le Drop");
}

#[test]
fn prendre_seul_ne_transmet_rien() {
    let nom = nom("prendre");
    let premier = prendre(&nom).expect("instance").expect("libre");
    let (envoi, reception) = mpsc::channel();
    premier.recevoir(Box::new(move |demande, _| {
        let _ = envoi.send(demande);
    }));
    let second = {
        let nom = nom.clone();
        thread::spawn(move || prendre(&nom).map(|r| r.is_none()))
    };
    assert!(second.join().expect("fil du second").expect("instance"));
    assert!(
        reception.recv_timeout(Duration::from_millis(500)).is_err(),
        "rien n'est transmis"
    );
}
