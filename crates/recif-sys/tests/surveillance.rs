//! Tests de la surveillance d'un dossier (accès réel au disque, dans un dossier temporaire).
//! Les attentes sont des boucles sur la condition, bornées dans le temps.

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use recif_sys::surveillance::{Changement, Surveillant, surveiller};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_LIST_DIRECTORY, FILE_SHARE_NONE, OPEN_EXISTING,
};
use windows::core::HSTRING;

use Changement::*;

/// Un appel du rappel : l'instant où il a commencé et son lot.
type Appel = (Instant, Vec<Changement>);

/// Écart minimal entre deux appels : la fenêtre entière, sans marge. Elle s'ouvre sur un
/// changement reçu après la fin du rappel précédent, et le rappel suivant ne part pas avant sa
/// fin ; les deux instants viennent de la même horloge monotone (`Instant`).
const ECART_MINIMAL: Duration = Duration::from_millis(100);

fn surveiller_vers_canal(dossier: &Path) -> (Surveillant, Receiver<Appel>) {
    surveiller_au_canal(dossier, false)
}

fn surveiller_au_canal(dossier: &Path, avec_sous_dossiers: bool) -> (Surveillant, Receiver<Appel>) {
    let (envoi, reception) = mpsc::channel();
    let surveillant = surveiller(
        dossier,
        avec_sous_dossiers,
        Box::new(move |lot| {
            let _ = envoi.send((Instant::now(), lot));
        }),
    )
    .expect("surveiller");
    (surveillant, reception)
}

fn s(texte: &str) -> OsString {
    OsString::from(texte)
}

/// Reçoit des appels jusqu'à ce que `fini` dise oui sur tout ce qui est arrivé, ou échoue
/// au bout de `limite`.
fn recevoir_jusqu_a(
    reception: &Receiver<Appel>,
    limite: Duration,
    fini: impl Fn(&[Changement]) -> bool,
) -> Vec<Appel> {
    let fin = Instant::now() + limite;
    let mut appels: Vec<Appel> = Vec::new();
    let mut tout = Vec::new();
    while !fini(&tout) {
        let reste = fin.saturating_duration_since(Instant::now());
        match reception.recv_timeout(reste) {
            Ok(appel) => {
                tout.extend(appel.1.iter().cloned());
                appels.push(appel);
            }
            Err(e) => panic!("attente dépassée ({e:?}), reçu : {tout:?}"),
        }
    }
    appels
}

fn verifier_ecarts(appels: &[Appel]) {
    for paire in appels.windows(2) {
        let ecart = paire[1].0 - paire[0].0;
        assert!(
            ecart >= ECART_MINIMAL,
            "deux appels à {ecart:?} d'écart (minimum 100 ms)"
        );
    }
}

#[test]
fn creer_modifier_renommer_supprimer_dans_l_ordre() {
    let tmp = tempfile::tempdir().unwrap();
    let (surveillant, reception) = surveiller_vers_canal(tmp.path());
    let a = tmp.path().join("a.txt");
    let b = tmp.path().join("b.txt");

    fs::write(&a, b"un").unwrap();
    let mut fichier = fs::OpenOptions::new().append(true).open(&a).unwrap();
    fichier.write_all(b" deux").unwrap();
    drop(fichier);
    fs::rename(&a, &b).unwrap();
    fs::remove_file(&b).unwrap();

    let appels = recevoir_jusqu_a(&reception, Duration::from_secs(2), |tout| {
        tout.contains(&Supprime(s("b.txt")))
    });
    assert!(appels.len() <= 4, "{} appels : {appels:?}", appels.len());
    verifier_ecarts(&appels);

    let tout: Vec<Changement> = appels.into_iter().flat_map(|(_, lot)| lot).collect();
    assert!(!tout.contains(&ARelire), "{tout:?}");
    let attendus = [
        Ajoute(s("a.txt")),
        Modifie(s("a.txt")),
        Renomme {
            ancien: s("a.txt"),
            nouveau: s("b.txt"),
        },
        Supprime(s("b.txt")),
    ];
    let mut depuis = 0;
    for attendu in &attendus {
        let trouve = tout[depuis..].iter().position(|c| c == attendu);
        let Some(position) = trouve else {
            panic!("{attendu:?} manque ou n'est pas dans l'ordre : {tout:?}");
        };
        depuis += position + 1;
    }
    drop(surveillant);
}

#[test]
fn mille_fichiers_par_lots_espaces_de_100_ms() {
    let tmp = tempfile::tempdir().unwrap();
    let (surveillant, reception) = surveiller_vers_canal(tmp.path());
    let noms: HashSet<OsString> = (0..1000).map(|i| format!("f{i:04}.txt").into()).collect();
    for nom in &noms {
        fs::write(tmp.path().join(nom), b"x").unwrap();
    }

    let mut appels = recevoir_jusqu_a(&reception, Duration::from_secs(10), |tout| {
        tout.contains(&ARelire) || tout.iter().filter(|c| matches!(c, Ajoute(_))).count() >= 1000
    });
    // Les derniers appels (les `Modifie` qui suivent) comptent aussi pour les écarts.
    while let Ok(appel) = reception.recv_timeout(Duration::from_millis(300)) {
        appels.push(appel);
    }
    verifier_ecarts(&appels);

    let mut ajoutes = HashSet::new();
    for (_, lot) in &appels {
        if lot.contains(&ARelire) {
            assert_eq!(lot, &vec![ARelire], "un ARelire part seul");
        }
        for changement in lot {
            if let Ajoute(nom) = changement {
                assert!(noms.contains(nom), "nom inattendu : {nom:?}");
                assert!(ajoutes.insert(nom.clone()), "{nom:?} ajouté deux fois");
            }
        }
    }
    let a_relire = appels.iter().any(|(_, lot)| lot.contains(&ARelire));
    assert!(
        a_relire || ajoutes.len() == 1000,
        "{} ajoutés sans ARelire",
        ajoutes.len()
    );
    drop(surveillant);
}

#[test]
fn debordement_donne_a_relire_puis_la_surveillance_continue() {
    let tmp = tempfile::tempdir().unwrap();
    let (envoi, reception) = mpsc::channel::<Appel>();
    let (feu_vert_envoi, feu_vert) = mpsc::channel::<()>();
    let premier_appel = AtomicBool::new(true);
    let surveillant = surveiller(
        tmp.path(),
        false,
        Box::new(move |lot| {
            let _ = envoi.send((Instant::now(), lot));
            // Le premier appel bloque le fil : les changements s'entassent chez Windows.
            if premier_appel.swap(false, Ordering::SeqCst) {
                let _ = feu_vert.recv_timeout(Duration::from_secs(10));
            }
        }),
    )
    .expect("surveiller");

    fs::write(tmp.path().join("premier.txt"), b"x").unwrap();
    let mut appels = recevoir_jusqu_a(&reception, Duration::from_secs(2), |tout| !tout.is_empty());
    // Bien plus que les 64 Ko du tampon : environ 270 octets par changement.
    let long = "n".repeat(120);
    for i in 0..2000 {
        fs::write(tmp.path().join(format!("{long}{i:04}.txt")), b"x").unwrap();
    }
    feu_vert_envoi.send(()).unwrap();
    appels.extend(recevoir_jusqu_a(
        &reception,
        Duration::from_secs(5),
        |tout| tout.contains(&ARelire),
    ));
    let lot_a_relire = appels.iter().find(|(_, lot)| lot.contains(&ARelire));
    assert_eq!(
        lot_a_relire.unwrap().1,
        vec![ARelire],
        "un ARelire part seul"
    );

    fs::write(tmp.path().join("après.txt"), b"x").unwrap();
    appels.extend(recevoir_jusqu_a(
        &reception,
        Duration::from_secs(2),
        |tout| tout.contains(&Ajoute(s("après.txt"))),
    ));
    verifier_ecarts(&appels);
    drop(surveillant);
}

#[test]
fn lache_plus_aucun_rappel_et_dossier_supprimable() {
    let tmp = tempfile::tempdir().unwrap();
    let dossier = tmp.path().join("surveillé");
    fs::create_dir(&dossier).unwrap();
    let (envoi, reception) = mpsc::channel::<Appel>();
    // Garde le canal ouvert après la fin du rappel : l'attente de 300 ms dure vraiment.
    let _envoi_garde = envoi.clone();
    let temoin = Arc::new(());
    let temoin_du_rappel = Arc::clone(&temoin);
    let surveillant = surveiller(
        &dossier,
        false,
        Box::new(move |lot| {
            let _ = &temoin_du_rappel;
            let _ = envoi.send((Instant::now(), lot));
        }),
    )
    .expect("surveiller");

    fs::write(dossier.join("premier.txt"), b"1").unwrap();
    recevoir_jusqu_a(&reception, Duration::from_secs(2), |tout| !tout.is_empty());
    // Un changement juste avant l'arrêt. Qu'il soit reçu ou non, rien ne doit en partir : le
    // test unitaire `a_l_arret_le_lot_en_attente_est_jete` le vérifie sans dépendre du moment.
    fs::write(dossier.join("second.txt"), b"2").unwrap();
    let debut = Instant::now();
    drop(surveillant);
    let fin_du_drop = Instant::now();
    assert!(
        fin_du_drop - debut < Duration::from_millis(100),
        "Drop a duré {:?}",
        fin_du_drop - debut
    );
    assert_eq!(Arc::strong_count(&temoin), 1, "le rappel n'est pas libéré");

    fs::write(dossier.join("apres.txt"), b"3").unwrap();
    let attente = Instant::now() + Duration::from_millis(300);
    loop {
        let reste = attente.saturating_duration_since(Instant::now());
        match reception.recv_timeout(reste) {
            Ok((instant, lot)) => {
                assert!(instant < fin_du_drop, "rappel après Drop : {lot:?}");
                // Pas non plus livré pendant `Drop` : le lot en attente est jeté.
                assert!(
                    lot.iter()
                        .all(|c| matches!(c, Ajoute(n) | Modifie(n) if n == "premier.txt")),
                    "lot en attente livré : {lot:?}"
                );
            }
            Err(RecvTimeoutError::Timeout) => break,
            Err(RecvTimeoutError::Disconnected) => unreachable!("canal gardé ouvert"),
        }
    }

    // Plus aucune poignée sur le dossier : une ouverture exclusive réussit.
    // SAFETY: chemin valide pendant l'appel ; la poignée rendue est fermée aussitôt.
    let exclusive = unsafe {
        CreateFileW(
            &HSTRING::from(dossier.as_path()),
            FILE_LIST_DIRECTORY.0,
            FILE_SHARE_NONE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    };
    let poignee = exclusive.expect("une poignée est restée ouverte sur le dossier");
    // SAFETY: poignée ouverte juste au-dessus, fermée une fois.
    unsafe { windows::Win32::Foundation::CloseHandle(poignee) }.unwrap();
    fs::remove_dir_all(&dossier).unwrap();
    assert!(!dossier.exists());
}

#[test]
fn dossier_surveille_supprime_donne_a_relire_puis_le_fil_s_arrete() {
    let tmp = tempfile::tempdir().unwrap();
    let dossier = tmp.path().join("éphémère");
    fs::create_dir(&dossier).unwrap();
    fs::write(dossier.join("dedans.txt"), b"x").unwrap();
    let (surveillant, reception) = surveiller_vers_canal(&dossier);

    fs::remove_dir_all(&dossier).unwrap();
    let appels = recevoir_jusqu_a(&reception, Duration::from_secs(2), |tout| {
        tout.contains(&ARelire)
    });
    assert_eq!(appels.last().unwrap().1, vec![ARelire]);
    verifier_ecarts(&appels);
    // Le fil s'arrête de lui-même : il libère le rappel, ce qui ferme le canal.
    assert_eq!(
        reception
            .recv_timeout(Duration::from_secs(1))
            .map(|(_, lot)| lot),
        Err(RecvTimeoutError::Disconnected)
    );
    drop(surveillant);
    assert!(!dossier.exists());
}

#[test]
fn dossier_absent_refuse() {
    let tmp = tempfile::tempdir().unwrap();
    let erreur = surveiller(&tmp.path().join("absent"), false, Box::new(|_| {}))
        .err()
        .expect("un dossier absent ne se surveille pas");
    assert_eq!(erreur.kind(), std::io::ErrorKind::NotFound);
}

#[test]
fn chemin_long_et_nom_difficile() {
    let tmp = tempfile::tempdir().unwrap();
    let mut dossier = tmp.path().to_path_buf();
    while dossier.as_os_str().len() < 300 {
        dossier.push("un dossier assez long pour dépasser");
    }
    fs::create_dir_all(&dossier).unwrap();
    let (surveillant, reception) = surveiller_vers_canal(&dossier);

    fs::write(dossier.join("été 🐠 100% .txt"), b"x").unwrap();
    recevoir_jusqu_a(&reception, Duration::from_secs(2), |tout| {
        tout.contains(&Ajoute(s("été 🐠 100% .txt")))
    });
    drop(surveillant);
}

#[test]
fn un_rappel_qui_panique_n_arrete_pas_la_surveillance() {
    // Le seul test de ce fichier qui branche la sortie des incidents.
    let signales = Arc::new(Mutex::new(Vec::<String>::new()));
    let sortie = Arc::clone(&signales);
    assert!(recif_sys::incidents::brancher(move |texte| {
        sortie.lock().unwrap().push(texte.to_owned());
    }));
    let tmp = tempfile::tempdir().unwrap();
    let (envoi, reception) = mpsc::channel::<Appel>();
    let (panique_envoi, panique_reception) = mpsc::channel::<()>();
    let surveillant = surveiller(
        tmp.path(),
        false,
        Box::new(move |lot| {
            if lot.contains(&Ajoute(s("panique.txt"))) {
                let _ = panique_envoi.send(());
                panic!("rappel qui panique (voulu par le test)");
            }
            let _ = envoi.send((Instant::now(), lot));
        }),
    )
    .expect("surveiller");

    fs::write(tmp.path().join("panique.txt"), b"x").unwrap();
    panique_reception
        .recv_timeout(Duration::from_secs(2))
        .expect("le rappel aurait dû être appelé");
    fs::write(tmp.path().join("ensuite.txt"), b"x").unwrap();
    recevoir_jusqu_a(&reception, Duration::from_secs(2), |tout| {
        tout.contains(&Ajoute(s("ensuite.txt")))
    });
    // Le lot suivant est passé par le même fil, après le signalement de la panique.
    let attendu = "Rappel de la surveillance : panique : rappel qui panique (voulu par le test)";
    assert!(
        signales.lock().unwrap().iter().any(|s| s == attendu),
        "{:?}",
        signales.lock().unwrap()
    );

    let debut = Instant::now();
    drop(surveillant);
    assert!(debut.elapsed() < Duration::from_millis(100));
}

#[test]
fn lache_depuis_son_propre_rappel_sans_interblocage() {
    let tmp = tempfile::tempdir().unwrap();
    let case: Arc<Mutex<Option<Surveillant>>> = Arc::new(Mutex::new(None));
    let case_du_rappel = Arc::clone(&case);
    let (envoi, reception) = mpsc::channel::<Appel>();
    let surveillant = surveiller(
        tmp.path(),
        false,
        Box::new(move |lot| {
            let _ = envoi.send((Instant::now(), lot));
            drop(case_du_rappel.lock().unwrap().take());
        }),
    )
    .expect("surveiller");
    *case.lock().unwrap() = Some(surveillant);

    fs::write(tmp.path().join("a.txt"), b"x").unwrap();
    recevoir_jusqu_a(&reception, Duration::from_secs(2), |tout| !tout.is_empty());
    fs::write(tmp.path().join("b.txt"), b"x").unwrap();
    // Le fil voit l'arrêt au retour du rappel et se termine : il libère le rappel, ce qui
    // ferme le canal, sans aucun autre appel.
    assert_eq!(
        reception
            .recv_timeout(Duration::from_secs(2))
            .map(|(_, lot)| lot),
        Err(RecvTimeoutError::Disconnected)
    );
    assert!(case.lock().unwrap().is_none());
}

#[test]
fn la_surveillance_voit_un_sous_dossier() {
    let tmp = tempfile::tempdir().unwrap();
    let sous = tmp.path().join("sous");
    fs::create_dir(&sous).unwrap();
    let (sans, reception_sans) = surveiller_vers_canal(tmp.path());
    let (avec, reception) = surveiller_au_canal(tmp.path(), true);

    fs::write(sous.join("a.txt"), b"x").unwrap();
    fs::rename(sous.join("a.txt"), sous.join("b.txt")).unwrap();
    fs::rename(&sous, tmp.path().join("autre")).unwrap();
    fs::write(tmp.path().join(r"autre\c.txt"), b"x").unwrap();
    fs::write(tmp.path().join("fin.txt"), b"x").unwrap();

    let fini = |tout: &[Changement]| tout.contains(&Ajoute(s("fin.txt")));
    let limite = Duration::from_secs(10);
    let vus = |appels: Vec<Appel>| appels.into_iter().flat_map(|(_, lot)| lot);
    let tout: Vec<Changement> = vus(recevoir_jusqu_a(&reception, limite, fini)).collect();
    for attendu in [
        Ajoute(s(r"sous\a.txt")),
        Renomme {
            ancien: s(r"sous\a.txt"),
            nouveau: s(r"sous\b.txt"),
        },
        Renomme {
            ancien: s("sous"),
            nouveau: s("autre"),
        },
        Ajoute(s(r"autre\c.txt")),
    ] {
        assert!(tout.contains(&attendu), "{attendu:?} manque : {tout:?}");
    }
    // Sans eux, rien de ce qui est dedans.
    let mut autour = vus(recevoir_jusqu_a(&reception_sans, limite, fini));
    assert!(!autour.any(|c| matches!(c, Ajoute(nom) if nom != "fin.txt")));
    drop((sans, avec));
}
