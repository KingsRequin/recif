//! Le vrai processus de la vidéo : `recif.exe` relancé avec son argument (R437).

#[path = "../src/apercu/processus.rs"]
#[expect(dead_code, reason = "la part de l'enfant sert dans l'exe")]
mod processus;

use std::cell::Cell;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use recif_apercu::processus::Controle;
use recif_apercu::video::{
    ARGUMENT, EvenementLecteur, Nouvelle, Poste, Postes, SANS_SON, chemin_de_la_dll,
};
use recif_sys::enfant::lancer;
use recif_sys::essais::{ParentCache, figer_la_fenetre_portee, jamais_au_premier_plan, pomper};
use recif_sys::fenetre_enfant::FenetreEnfant;
use recif_sys::systeme::memoire_privee;

/// Contre un blocage seulement.
const GARDE_FOU: Duration = Duration::from_secs(30);

fn recif() -> PathBuf {
    env!("CARGO_BIN_EXE_recif").into()
}

/// Sans DLL à côté de l'exe d'essai, il le dit, et finit une fois lâché.
#[test]
fn recif_lance_a_part_repond_puis_finit() {
    // Posée à côté, ou nommée pour un essai à la main, elle se chargerait.
    let dll = chemin_de_la_dll();
    if recif().with_file_name(dll.file_name().unwrap()).exists()
        || std::env::var_os("RECIF_MPV").is_some()
    {
        return;
    }
    let (note, notes) = mpsc::channel();
    let noter = Box::new(move |texte: &str| {
        let _ = note.send(texte.to_owned());
    });
    let postes = Postes::nouveau(
        processus::lanceur(|| Ok(recif()), &[ARGUMENT, SANS_SON]),
        noter,
    );
    let (envoi, recues) = mpsc::channel();
    let poste = postes.ouvrir("#101113".into(), move |nouvelle| {
        let _ = envoi.send(nouvelle);
    });
    poste.charger(1, r"C:\absent.mp3".into(), None);
    assert_eq!(
        recues.recv_timeout(GARDE_FOU).unwrap(),
        Nouvelle::Dit {
            chargement: 1,
            evenement: EvenementLecteur::Absent
        }
    );
    let cause = notes.recv_timeout(GARDE_FOU).unwrap();
    assert!(cause.contains("(os error 126)"), "{cause}");
    drop(poste);
    assert_eq!(recues.recv_timeout(GARDE_FOU).unwrap(), Nouvelle::Fini);
    assert_eq!(notes.try_iter().count(), 0, "sa fin est voulue");
}

#[test]
fn le_processus_finit_avec_son_entree() {
    let lance = lancer(&recif(), &[ARGUMENT.into()]).unwrap();
    drop(lance.entree);
    let debut = Instant::now();
    while !lance.enfant.fini() {
        assert!(debut.elapsed() < GARDE_FOU, "il vit encore");
        std::thread::yield_now();
    }
    assert_eq!(lance.enfant.code_de_fin(Duration::ZERO), Some(0));
}

/// Le vrai lecteur, sous une fenêtre cachée ; `RECIF_MPV` nomme la DLL.
struct Banc {
    postes: Postes,
    nes: Arc<Mutex<Vec<Arc<dyn Controle>>>>,
    enfant: FenetreEnfant,
    _parent: ParentCache,
    dernier: Cell<u64>,
}

impl Banc {
    fn nouveau() -> Self {
        assert!(std::env::var_os("RECIF_MPV").is_some(), "RECIF_MPV");
        let nes: Arc<Mutex<Vec<Arc<dyn Controle>>>> = Arc::default();
        let lancer = processus::lanceur(|| Ok(recif()), &[ARGUMENT, SANS_SON]);
        let lancer = {
            let nes = Arc::clone(&nes);
            Box::new(move || {
                let ne = lancer()?;
                nes.lock().unwrap().push(Arc::clone(&ne.controle));
                Ok(ne)
            })
        };
        let parent = ParentCache::nouveau();
        let enfant = FenetreEnfant::creer(parent.hwnd(), 0x0010_1113).unwrap();
        enfant.placer(0, 0, 640, 360);
        enfant.montrer(true);
        Self {
            postes: Postes::nouveau(lancer, Box::new(|note| println!("{note}"))),
            nes,
            enfant,
            _parent: parent,
            dernier: Cell::new(0),
        }
    }

    fn ouvrir(&self) -> (Poste, Receiver<Nouvelle>) {
        let (envoi, recues) = mpsc::channel();
        let poste = self.postes.ouvrir("#101113".into(), move |nouvelle| {
            let _ = envoi.send(nouvelle);
        });
        (poste, recues)
    }

    /// Le temps d'un fichier, de sa demande à sa première image.
    fn lire(&self, poste: &Poste, recues: &Receiver<Nouvelle>, chemin: &str, son: bool) -> u128 {
        let chargement = self.dernier.get() + 1;
        self.dernier.set(chargement);
        let debut = Instant::now();
        let wid = (!son).then(|| self.enfant.hwnd());
        poste.charger(chargement, chemin.into(), wid);
        let partie = Nouvelle::Dit {
            chargement,
            evenement: EvenementLecteur::PremiereImage,
        };
        attendre(recues, &partie);
        jamais_au_premier_plan("première image");
        debut.elapsed().as_millis()
    }

    /// La mémoire privée du dernier processus né.
    fn memoire(&self) -> Option<u64> {
        let nes = self.nes.lock().unwrap();
        nes.last().and_then(|p| p.memoire()).map(|o| o >> 20)
    }
}

/// Attend `voulue`, en servant la fenêtre comme le ferait l'interface.
#[track_caller]
fn attendre(recues: &Receiver<Nouvelle>, voulue: &Nouvelle) {
    let debut = Instant::now();
    while !recues.try_iter().any(|recue| recue == *voulue) {
        assert!(debut.elapsed() < GARDE_FOU, "{voulue:?} n'arrive pas");
        pomper();
    }
}

fn recif_en_mio() -> f64 {
    memoire_privee().unwrap_or(0) as f64 / f64::from(1 << 20)
}

/// `RECIF_MPV=<dll> RECIF_MESURE_VIDEO="a.mp4|b.mp4" RECIF_MESURE_SON=c.mp3
/// cargo test -p recif --release --test processus_video -- --ignored --nocapture --test-threads 1`.
/// Sans son : `ao=null`.
#[test]
#[ignore = "mesure : charge la vraie DLL de mpv, à lancer à la main"]
fn mesurer_le_processus_de_la_video() {
    let videos = std::env::var("RECIF_MESURE_VIDEO").expect("RECIF_MESURE_VIDEO");
    let videos: Vec<&str> = videos.split('|').collect();
    let banc = Banc::nouveau();
    println!("Récif avant : {:.1} Mio", recif_en_mio());
    for cycle in 1..=20 {
        let (poste, recues) = banc.ouvrir();
        let mut releve = Vec::new();
        for video in videos.iter().chain(&videos) {
            let duree = banc.lire(&poste, &recues, video, false);
            releve.push(format!("{duree} ms ({:?} Mio)", banc.memoire().unwrap()));
        }
        if let Ok(son) = std::env::var("RECIF_MESURE_SON") {
            let duree = banc.lire(&poste, &recues, &son, true);
            releve.push(format!(
                "son {duree} ms ({:?} Mio)",
                banc.memoire().unwrap()
            ));
        }
        poste.arreter();
        let debut = Instant::now();
        drop(poste);
        attendre(&recues, &Nouvelle::Fini);
        println!(
            "cycle {cycle} : {} ; fini en {:.1} ms, Récif {:.1} Mio",
            releve.join(", "),
            debut.elapsed().as_secs_f64() * 1e3,
            recif_en_mio()
        );
    }
    assert!(banc.nes.lock().unwrap().iter().all(|p| p.fini()));
    let debut = Instant::now();
    drop(banc.enfant);
    println!("DestroyWindow : {:?}", debut.elapsed());
}

/// Le fil d'affichage de mpv suspendu, le pouls tue le processus, et un autre sert.
#[test]
#[ignore = "charge la vraie DLL de mpv, à lancer à la main"]
fn essai_un_affichage_fige_est_tue() {
    let videos = std::env::var("RECIF_MESURE_VIDEO").expect("RECIF_MESURE_VIDEO");
    let video = videos.split('|').next().unwrap();
    let banc = Banc::nouveau();
    for _ in 0..3 {
        let (poste, recues) = banc.ouvrir();
        banc.lire(&poste, &recues, video, false);
        figer_la_fenetre_portee(banc.enfant.hwnd());
        let debut = Instant::now();
        attendre(&recues, &Nouvelle::Fini);
        println!("figé, tué en {} ms", debut.elapsed().as_millis());
        assert!(debut.elapsed() < Duration::from_secs(5));
    }
    assert!(banc.nes.lock().unwrap().iter().all(|p| p.fini()));
}

/// Windows ne renomme pas le dossier d'une vidéo qui se lit ; mpv parti, si (R477).
#[test]
#[ignore = "charge la vraie DLL de mpv, à lancer à la main"]
fn essai_le_dossier_d_une_video_lachee_se_renomme() {
    let videos = std::env::var("RECIF_MESURE_VIDEO").expect("RECIF_MESURE_VIDEO");
    let racine = tempfile::tempdir().unwrap();
    let (avant, apres) = (racine.path().join("avant"), racine.path().join("apres"));
    std::fs::create_dir(&avant).unwrap();
    let video = avant.join("video.mp4");
    std::fs::copy(videos.split('|').next().unwrap(), &video).unwrap();
    let banc = Banc::nouveau();
    let (poste, recues) = banc.ouvrir();
    banc.lire(&poste, &recues, video.to_str().unwrap(), false);
    assert!(std::fs::rename(&avant, &apres).is_err(), "mpv la tient");
    let debut = Instant::now();
    drop(poste);
    attendre(&recues, &Nouvelle::Fini);
    std::fs::rename(&avant, &apres).unwrap();
    println!("renommé {} ms après l'ordre", debut.elapsed().as_millis());
}
