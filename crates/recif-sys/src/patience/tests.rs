//! Un blocage fabriqué : un appel qui attend que l'essai le lâche. Un délai de 10 ms n'y passe que pour des appels qui ne
//! peuvent pas finir.

use std::io::Read;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender};

use super::*;

/// Contre un blocage seulement.
const GARDE_FOU: Duration = Duration::from_secs(30);
const COURT: Duration = Duration::from_millis(10);

/// Un partage que cet essai est seul à nommer.
fn partage(nom: &str) -> Partage {
    Partage::nouveau("essai", nom)
}

fn blocage() -> (Sender<()>, impl FnOnce() + Send + 'static) {
    let (lacher, retenue) = mpsc::channel::<()>();
    (lacher, move || {
        let _ = retenue.recv();
    })
}

/// `f` sur un autre fil : un essai qui se bloque échoue.
fn sans_se_bloquer<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    let (envoi, recu): (_, Receiver<T>) = mpsc::channel();
    thread::spawn(move || envoi.send(f()));
    recu.recv_timeout(GARDE_FOU).expect("rend la main")
}

fn attendre_que(quoi: &str, vrai: impl Fn() -> bool) {
    let limite = Instant::now() + GARDE_FOU;
    while !vrai() {
        assert!(Instant::now() < limite, "{quoi}");
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn un_appel_qui_ne_revient_pas_rend_la_main() {
    let (lacher, bloque) = blocage();
    let p = partage("sans-retour");
    let rendu = sans_se_bloquer({
        let p = p.clone();
        move || borner(&p, COURT, bloque)
    });
    assert_eq!(rendu, Err(Muet));
    assert_eq!(abandonnes(&p), 1, "son fil reste compté");
    drop(lacher);
    attendre_que("le fil revenu ne compte plus", || abandonnes(&p) == 0);
    assert_eq!(borner(&p, GARDE_FOU, || 7), Ok(7));
}

#[test]
fn jamais_plus_de_deux_fils_retenus() {
    let p = partage("retenus");
    let lances = Arc::new(AtomicUsize::new(0));
    let essayer = |p: &Partage, delai| {
        let (lacher, bloque) = blocage();
        let (p, lances) = (p.clone(), Arc::clone(&lances));
        let rendu = sans_se_bloquer(move || {
            borner(&p, delai, move || {
                lances.fetch_add(1, Ordering::SeqCst);
                bloque();
            })
        });
        assert_eq!(rendu, Err(Muet));
        lacher
    };
    let premier = essayer(&p, COURT);
    let _second = essayer(&p, COURT);
    // Refusés tout de suite : cette patience-là durerait autant que le garde-fou.
    for _ in 0..20 {
        essayer(&p, GARDE_FOU * 2);
    }
    assert_eq!((abandonnes(&p), lances.load(Ordering::SeqCst)), (2, 2));
    // Un autre partage n'en sait rien.
    assert_eq!(borner(&partage("voisin"), GARDE_FOU, || 7), Ok(7));
    drop(premier);
    attendre_que("un fil est revenu", || abandonnes(&p) == 1);
    assert_eq!(borner(&p, GARDE_FOU, || 7), Ok(7));
}

#[test]
fn deux_a_la_fois_et_chacun_a_son_tour() {
    let p = partage("en-file");
    let (dedans, au_plus) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let fils: Vec<_> = (0..12)
        .map(|_| {
            let (p, dedans, au_plus) = (p.clone(), Arc::clone(&dedans), Arc::clone(&au_plus));
            let travail = move |souffle: &Souffle<(), ()>| {
                for _ in 0..20 {
                    au_plus.fetch_max(dedans.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                    thread::yield_now();
                    dedans.fetch_sub(1, Ordering::SeqCst);
                    assert!(souffle.remettre(()).is_continue());
                }
            };
            thread::spawn(move || {
                let mut lots = 0;
                let rendu = suivre(&p, GARDE_FOU, travail, &mut |()| {
                    lots += 1;
                    ControlFlow::Continue(())
                });
                (rendu, lots)
            })
        })
        .collect();
    for fil in fils {
        assert_eq!(fil.join().unwrap(), (Ok(()), 20));
    }
    assert!(au_plus.load(Ordering::SeqCst) <= FILS_AU_PLUS);
    assert!(COMPTES.verrou().get(&p).is_none(), "rien ne reste compté");
}

/// `CancelSynchronousIo` pour de vrai : un tube où personne n'écrit retient sa lecture comme un partage muet.
#[test]
fn windows_rend_l_appel_annule_et_le_fil_ne_compte_plus() {
    let p = partage("annule");
    let (mut lecture, _ecriture) = io::pipe().unwrap();
    let (envoi, recue) = mpsc::channel();
    let rendu = sans_se_bloquer({
        let p = p.clone();
        move || {
            borner(&p, COURT, move || {
                let _ = envoi.send(lecture.read(&mut [0]).map_err(|e| e.raw_os_error()));
            })
        }
    });
    assert_eq!(rendu, Err(Muet));
    let annule = windows::Win32::Foundation::ERROR_OPERATION_ABORTED.0 as i32;
    assert_eq!(recue.recv_timeout(GARDE_FOU), Ok(Err(Some(annule))));
    attendre_que("rien ne reste retenu", || abandonnes(&p) == 0);
}

#[test]
fn celui_qui_recoit_arrete_le_travail() {
    let travail = |souffle: &Souffle<u32, u32>| {
        let mut remis = 0;
        while souffle.remettre(remis).is_continue() {
            remis += 1;
        }
        remis
    };
    let mut recus = Vec::new();
    let rendu = suivre(&partage("arrete"), GARDE_FOU, travail, &mut |lot| {
        recus.push(lot);
        match lot {
            2 => ControlFlow::Break(()),
            _ => ControlFlow::Continue(()),
        }
    });
    assert!(rendu.is_ok());
    assert_eq!(recus, [0, 1, 2]);
}

#[test]
fn une_panique_revient_a_l_appelant() {
    let p = partage("panique");
    let rendu = catch_unwind(|| borner(&p, GARDE_FOU, || panic!("panique voulue")));
    assert!(rendu.is_err());
    assert!(COMPTES.verrou().get(&p).is_none());
}

#[test]
fn un_partage_se_reconnait_par_son_nom_et_par_sa_lettre() {
    let attendu = Some(Partage::nouveau("serveur", "partage"));
    for chemin in [
        r"\\serveur\partage",
        r"\\SERVEUR\Partage\a\b",
        r"\\?\UNC\serveur\partage\a",
    ] {
        assert_eq!(partage_de(Path::new(chemin)), attendu, "{chemin}");
    }
    for chemin in [
        r"a\b",
        r"\\?\Volume{0b1e5c2a-9f43-4d1e-8a6b-2c9d4e7f1a30}\a",
        r"\\.\C:",
    ] {
        assert_eq!(partage_de(Path::new(chemin)), None, "{chemin}");
    }
    let temporaire = std::env::temp_dir();
    assert_eq!(partage_de(&temporaire), None, "un disque de ce PC");
    for cible in [
        r"\Device\LanmanRedirector\;Z:000000000001a2b3\Serveur\partage",
        r"\Device\Mup\;LanmanRedirector\;Z:000000000001a2b3\serveur\partage",
        r"\??\UNC\serveur\partage\dossier",
    ] {
        assert_eq!(Partage::de_l_appareil(cible), attendu, "{cible}");
    }
    for cible in [r"\Device\HarddiskVolume3", r"\Device\CdRom0", r"\??\D:\a"] {
        assert_eq!(Partage::de_l_appareil(cible), None, "{cible}");
    }
}

/// Ce que l'annulation fait d'un appel vers une adresse où personne ne répond, puis le vrai délai de Windows. Windows retient
/// un moment qu'une adresse ne répond pas : l'appel borné passe le premier, et tout seul (`--exact`).
#[test]
#[ignore = "réseau : une adresse réservée aux exemples"]
fn mesure_d_une_adresse_muette() {
    let chemin = Path::new(r"\\192.0.2.1\x\");
    let p = partage_de(chemin).unwrap();
    let debut = Instant::now();
    let (envoi, revenu) = mpsc::channel();
    let rendu = borner(&p, PATIENCE, move || {
        let _ = envoi.send(
            std::fs::read_dir(chemin)
                .map(drop)
                .map_err(|e| e.raw_os_error()),
        );
    });
    let main_rendue = debut.elapsed();
    println!(
        "Récif : {rendu:?} après {main_rendue:?}, {} fil(s) retenu(s)",
        abandonnes(&p)
    );
    let appel = revenu.recv_timeout(GARDE_FOU * 4);
    println!("l'appel annulé : {appel:?} après {:?}", debut.elapsed());
    let debut = Instant::now();
    let lu = std::fs::read_dir(chemin)
        .map(drop)
        .map_err(|e| e.raw_os_error());
    println!("Windows seul : {lu:?} après {:?}", debut.elapsed());
    assert!(main_rendue < Duration::from_secs(11));
}

/// Prend une place de `p` sur un autre fil, note `nom` dans `ordre`, et la rend.
fn attendre_une_place(
    p: &Partage,
    nom: &'static str,
    ordre: &Arc<Mutex<Vec<&'static str>>>,
) -> JoinHandle<()> {
    let en_file = |p: &Partage| COMPTES.verrou().get(p).map_or(0, |c| c.file.len());
    let avant = en_file(p);
    let fil = thread::spawn({
        let (p, ordre) = (p.clone(), Arc::clone(ordre));
        move || {
            let place = Place::prendre(&p, GARDE_FOU).expect("une place");
            ordre.lock().unwrap().push(nom);
            drop(place);
        }
    });
    attendre_que("il attend", || en_file(p) > avant);
    fil
}

#[test]
fn une_place_cedee_va_au_plus_ancien_qui_attend() {
    let p = partage("cedee");
    // Un réveil volé ne se voit pas à tous les coups.
    for _ in 0..50 {
        let ordre = Arc::default();
        let _tenue = Place::prendre(&p, GARDE_FOU).unwrap();
        let cedee = Place::prendre(&p, GARDE_FOU).unwrap();
        let fils = ["premier", "second"].map(|nom| attendre_une_place(&p, nom, &ordre));
        // Comme une longue liste entre deux lots.
        drop(cedee);
        drop(Place::prendre(&p, GARDE_FOU).unwrap());
        ordre.lock().unwrap().push("celle qui cède");
        for fil in fils {
            fil.join().unwrap();
        }
        assert_eq!(
            *ordre.lock().unwrap(),
            ["premier", "second", "celle qui cède"]
        );
    }
}

/// Une surveillance qui se croirait attendue vivrait sans personne pour l'arrêter.
#[test]
fn qui_finit_a_la_limite_est_rendu_ou_prevenu() {
    for n in 0..20 {
        let p = partage(&format!("limite-{n}"));
        let (envoi, attendu) = mpsc::channel();
        let corps = move |souffle: Souffle<(), ()>| {
            thread::sleep(COURT + Duration::from_micros(100 * n));
            let _ = envoi.send(souffle.finir(()));
        };
        let rendu = mener("essai", Some(&p), COURT, corps, &mut |()| {
            ControlFlow::Continue(())
        });
        assert_eq!(attendu.recv_timeout(GARDE_FOU), Ok(rendu.is_ok()));
    }
}

#[test]
fn un_fil_renonce_qui_tarde_a_finir_est_un_fil_retenu() {
    let p = partage("tarde");
    let (lacher, bloque) = blocage();
    let corps = move |souffle: Souffle<(), ()>| {
        // Revient de lui-même, une fois Récif parti.
        while !verrouiller(&souffle.marche).renonce {
            thread::yield_now();
        }
        assert!(!souffle.finir(()));
        bloque();
    };
    let rendu = mener("essai", Some(&p), COURT, corps, &mut |()| {
        ControlFlow::Continue(())
    });
    assert!(rendu.is_err_and(|e| dit_muet(&e)));
    assert_eq!(abandonnes(&p), 1);
    drop(lacher);
    attendre_que("il ne compte plus", || abandonnes(&p) == 0);
}

#[test]
fn le_nom_d_un_lecteur_garde_le_dossier_ou_il_mene() {
    for (cible, attendu) in [
        (
            r"\Device\LanmanRedirector\;Z:000000000001a2b3\serveur\partage",
            r"\\serveur\partage\a\b",
        ),
        (
            r"\Device\LanmanRedirector\;Z:000000000001a2b3\serveur\partage\sous",
            r"\\serveur\partage\sous\a\b",
        ),
        (
            r"\??\UNC\serveur\partage\sous",
            r"\\serveur\partage\sous\a\b",
        ),
    ] {
        let nomme = sous_l_appareil(cible, Path::new(r"\a\b"));
        assert_eq!(nomme.as_deref(), Some(Path::new(attendu)), "{cible}");
    }
    assert_eq!(
        sous_l_appareil(r"\Device\HarddiskVolume3", Path::new(r"\a")),
        None
    );
}
