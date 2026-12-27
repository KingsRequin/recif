//! Les essais avec la vraie DLL (`just mpv`), à la main, toujours en `ao=null` : aucun n'ouvre la
//! sortie audio. Un à la fois, en release :
//! `cargo test -p recif-apercu --release -j 1 -- --ignored --nocapture --test-threads 1 video::tests::reels`.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use recif_sys::essais::{ParentCache, jamais_au_premier_plan, pomper};
use recif_sys::fenetre_enfant::FenetreEnfant;
use recif_sys::systeme::memoire_privee;

use super::super::*;

mod formats;
mod pistes;
mod son;

/// Contre un blocage seulement.
const GARDE_FOU: Duration = Duration::from_secs(30);

type Recus = Receiver<(u64, EvenementLecteur)>;

/// Celle de `just mpv`, ou celle que `RECIF_MPV` nomme.
fn dll() -> PathBuf {
    let dll = std::env::var_os("RECIF_MPV").map_or_else(
        || {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join(r"..\..\vendor\mpv")
                .join(NOM_DE_LA_DLL)
        },
        PathBuf::from,
    );
    let dll = std::path::absolute(dll).unwrap();
    assert!(dll.exists(), "{} : lancer `just mpv`", dll.display());
    dll
}

fn media(nom: &str) -> PathBuf {
    let medias = Path::new(env!("CARGO_MANIFEST_DIR")).join(r"..\..\outils\rendus\medias");
    std::path::absolute(medias.join(nom)).unwrap()
}

fn lecteur(wid: Option<isize>) -> (Lecteur, Recus) {
    lecteur_de(&dll(), wid)
}

fn lecteur_de(dll: &Path, wid: Option<isize>) -> (Lecteur, Recus) {
    let (envoi, recus) = mpsc::channel();
    let dire = Box::new(move |nouvelle| match nouvelle {
        Nouvelle::Dit {
            chargement,
            evenement,
        } => {
            let _ = envoi.send((chargement, evenement));
        }
        Nouvelle::Note(note) => println!("note : {note}"),
        _ => {}
    });
    let lecteur = Lecteur::demarrer(dll, wid, "#101113", None, true, dire).expect("mpv démarre");
    // Le garde-fou du son, relu dans mpv.
    assert_eq!(lue(&lecteur, c"ao").as_deref(), Some("null"));
    (lecteur, recus)
}

fn lue(lecteur: &Lecteur, nom: &std::ffi::CStr) -> Option<String> {
    lecteur.partage().instance.lire(nom)
}

/// Attend le premier événement du chargement `n` qui convient ; ceux d'un autre font échouer.
#[track_caller]
fn attendre(
    recus: &Recus,
    n: u64,
    quoi: &str,
    convient: impl Fn(EvenementLecteur) -> bool,
) -> EvenementLecteur {
    loop {
        let (chargement, e) = recus
            .recv_timeout(GARDE_FOU)
            .unwrap_or_else(|_| panic!("{quoi} n'arrive pas"));
        assert_eq!(chargement, n, "{e:?} d'un autre chargement");
        if convient(e) {
            return e;
        }
        assert_ne!(e, EvenementLecteur::Erreur, "en attendant : {quoi}");
    }
}

fn mo(octets: Option<u64>) -> f64 {
    octets.unwrap_or(0) as f64 / f64::from(1 << 20)
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

#[test]
#[ignore = "charge la vraie DLL de mpv : à lancer à la main"]
fn essai_mpv_reel_sans_son() {
    use EvenementLecteur::*;
    let avant = memoire_privee();
    let debut = Instant::now();
    let (lecteur, recus) = lecteur(None);
    let demarrage = debut.elapsed();
    let demarre = memoire_privee();
    let debut = Instant::now();
    lecteur.charger(&media("extrait.mp4"), 1);
    attendre(&recus, 1, "Pret", |e| e == Pret);
    attendre(&recus, 1, "PremiereImage", |e| e == PremiereImage);
    let premiere = debut.elapsed();
    let position = attendre(
        &recus,
        1,
        "Position",
        |e| matches!(e, Position { secondes, .. } if secondes > 0.0),
    );
    assert!(
        matches!(position, Position { duree, .. } if (duree - 2.0).abs() < 0.1),
        "{position:?}"
    );
    lecteur.pause(true);
    attendre(&recus, 1, "EnPause(true)", |e| e == EnPause(true));
    lecteur.chercher(1.0);
    attendre(
        &recus,
        1,
        "la position 1,0",
        |e| matches!(e, Position { secondes, .. } if (secondes - 1.0).abs() < 0.05),
    );
    assert_eq!(lue(&lecteur, c"mute").as_deref(), Some("yes"));
    lecteur.son(true);
    lecteur.pause(false);
    attendre(&recus, 1, "Fin", |e| e == Fin);
    assert_eq!(
        lue(&lecteur, c"mute").as_deref(),
        Some("no"),
        "vers ao=null"
    );
    assert_eq!(lue(&lecteur, c"ao").as_deref(), Some("null"));

    // Le suivant repart muet et en marche, malgré la pause du bout.
    lecteur.charger(&media("chanson.mp3"), 2);
    attendre(&recus, 2, "PremiereImage du second", |e| e == PremiereImage);
    assert_eq!(lue(&lecteur, c"mute").as_deref(), Some("yes"));
    assert_eq!(lue(&lecteur, c"pause").as_deref(), Some("no"));
    let en_lecture = memoire_privee();
    lecteur.arreter();
    let debut = Instant::now();
    drop(lecteur);
    let fin = debut.elapsed();
    assert!(
        recus.iter().all(|(n, e)| n == 2 && !matches!(e, Erreur)),
        "rien après l'arrêt, et le canal se ferme : plus aucun fil ne tient le rappel"
    );
    println!(
        "démarrage {:.1} ms (DLL comprise), chargement → PremiereImage {:.1} ms, lâcher {:.1} ms",
        ms(demarrage),
        ms(premiere),
        ms(fin)
    );
    println!(
        "mémoire privée : {:.1} Mio avant, {:.1} démarré, {:.1} en lecture, {:.1} après",
        mo(avant),
        mo(demarre),
        mo(en_lecture),
        mo(memoire_privee())
    );
}

#[test]
#[ignore = "charge la vraie DLL de mpv, sous un parent caché : à lancer à la main"]
fn essai_liberer_puis_detruire_l_enfant() {
    use EvenementLecteur::*;
    let parent = ParentCache::nouveau();
    let enfant = FenetreEnfant::creer(parent.hwnd(), 0x0010_1113).unwrap();
    enfant.placer(0, 0, 640, 360);
    enfant.montrer(true);
    jamais_au_premier_plan("fenêtre enfant");
    let avant = memoire_privee();
    // L'instance de mpv attend le fil de l'enfant pendant qu'elle y crée sa fenêtre : elle naît sur
    // un ouvrier, et ce fil pompe ses messages, comme celui de l'interface.
    let wid = enfant.hwnd();
    let (lecteur, recus) = en_pompant(move || lecteur(Some(wid)));
    jamais_au_premier_plan("démarrage de mpv");
    let mut delais = Vec::new();
    let recus = en_pompant({
        let (envoi, relais) = mpsc::channel();
        let video = media("extrait.mp4");
        // `Lecteur` se partage : les ordres partent d'ici, comme de l'interface.
        let debut = Instant::now();
        lecteur.charger(&video, 1);
        move || {
            attendre(&recus, 1, "PremiereImage", |e| e == PremiereImage);
            envoi.send(debut.elapsed()).unwrap();
            (recus, relais)
        }
    });
    let (recus, relais) = recus;
    delais.push(relais.recv().unwrap());
    jamais_au_premier_plan("première image");
    assert_eq!(lue(&lecteur, c"vo-configured").as_deref(), Some("yes"));
    println!(
        "vo={:?} hwdec={:?}",
        lue(&lecteur, c"current-vo"),
        lue(&lecteur, c"hwdec-current")
    );
    // La deuxième vidéo, dans la même instance.
    let debut = Instant::now();
    lecteur.charger(&media("extrait.mp4"), 2);
    en_pompant(move || {
        // Ce que le premier a dit avant d'être remplacé est encore dans le canal.
        loop {
            let (n, e) = recus.recv_timeout(GARDE_FOU).expect("seconde vidéo");
            if (n, e) == (2, PremiereImage) {
                break;
            }
        }
    });
    delais.push(debut.elapsed());
    jamais_au_premier_plan("seconde vidéo");
    let en_lecture = memoire_privee();

    let debut = Instant::now();
    en_pompant(move || drop(lecteur));
    let liberation = debut.elapsed();
    jamais_au_premier_plan("libération");
    let debut = Instant::now();
    drop(enfant);
    let destruction = debut.elapsed();
    jamais_au_premier_plan("destruction");
    println!(
        "première image {:.1} ms, seconde vidéo {:.1} ms ; libération {:.1} ms, DestroyWindow {:.2} ms",
        ms(delais[0]),
        ms(delais[1]),
        ms(liberation),
        ms(destruction)
    );
    println!(
        "mémoire privée : {:.1} Mio avant, {:.1} en lecture, {:.1} après",
        mo(avant),
        mo(en_lecture),
        mo(memoire_privee())
    );
    assert!(destruction < Duration::from_millis(50), "{destruction:?}");
}

/// Fait `travail` sur un ouvrier pendant que ce fil sert ses fenêtres, comme celui de l'interface.
fn en_pompant<T: Send + 'static>(travail: impl FnOnce() -> T + Send + 'static) -> T {
    let ouvrier = std::thread::spawn(travail);
    while !ouvrier.is_finished() {
        pomper();
    }
    ouvrier.join().unwrap()
}

/// Une vraie bibliothèque dont l'empreinte n'est plus celle de son nom : un octet de plus au bout, comme une version
/// que l'utilisateur aurait recompilée.
#[test]
#[ignore = "charge la vraie DLL de mpv : à lancer à la main"]
fn essai_une_dll_remplacee_lit_une_video() {
    // Chargée, elle ne se supprime plus : toujours au même endroit, chaque essai écrase celle d'avant.
    let dossier = std::env::current_exe()
        .unwrap()
        .with_file_name("dll-remplacee");
    fs::create_dir_all(&dossier).unwrap();
    let remplacee = dossier.join(NOM_DE_LA_DLL);
    let mut octets = fs::read(dll()).unwrap();
    octets.push(0);
    fs::write(&remplacee, octets).unwrap();
    let (lecteur, recus) = lecteur_de(&remplacee, None);
    lecteur.charger(&media("extrait.mp4"), 1);
    attendre(&recus, 1, "PremiereImage", |e| {
        e == EvenementLecteur::PremiereImage
    });
}

#[test]
#[ignore = "charge la vraie DLL de mpv : à lancer à la main"]
fn essai_le_fichier_lu_se_renomme_et_se_supprime() {
    use EvenementLecteur::*;
    let dossier = tempfile::tempdir().unwrap();
    let video = dossier.path().join("vidéo d'été.mp4");
    fs::copy(media("extrait.mp4"), &video).unwrap();
    let (lecteur, recus) = lecteur(None);
    lecteur.charger(&video, 1);
    attendre(&recus, 1, "PremiereImage", |e| e == PremiereImage);
    lecteur.pause(true);
    attendre(&recus, 1, "EnPause(true)", |e| e == EnPause(true));
    // Sans partage, l'ouverture échoue tant que mpv tient le fichier.
    let seul = || {
        std::os::windows::fs::OpenOptionsExt::share_mode(fs::OpenOptions::new().read(true), 0)
            .open(&video)
    };
    assert!(seul().is_err(), "mpv tient encore le fichier");
    let renommee = dossier.path().join("renommée.mp4");
    println!(
        "renommer pendant la lecture : {:?}",
        fs::rename(&video, &renommee)
    );
    let supprimee = fs::remove_file(if renommee.exists() { &renommee } else { &video });
    println!("supprimer pendant la lecture : {supprimee:?}");
    println!(
        "le dossier est vide aussitôt : {}",
        fs::read_dir(dossier.path()).unwrap().next().is_none()
    );
    lecteur.arreter();
    drop(lecteur);
    dossier.close().expect("mpv lâché, le dossier part");
}

#[test]
#[ignore = "charge la vraie DLL de mpv : à lancer à la main"]
fn essai_rien_d_autre_que_le_fichier_ne_s_ouvre() {
    use std::net::TcpListener;
    let dossier = tempfile::tempdir().unwrap();
    // Un serveur local : la moindre connexion trahit une adresse suivie.
    let serveur = TcpListener::bind("127.0.0.1:0").unwrap();
    serveur.set_nonblocking(true).unwrap();
    let adresse = format!("http://{}/film.mp4", serveur.local_addr().unwrap());
    let locale = media("extrait.mp4").display().to_string();
    let pieges = [
        ("liste.m3u", format!("#EXTM3U\n#EXTINF:1,x\n{adresse}\n")),
        ("liste locale.m3u", format!("#EXTM3U\n{locale}\n")),
        ("liste.mp4", format!("#EXTM3U\n{adresse}\n")),
        (
            "direct.m3u8",
            format!("#EXTM3U\n#EXT-X-TARGETDURATION:5\n#EXTINF:5,\n{adresse}\n#EXT-X-ENDLIST\n"),
        ),
        ("montage.mp4", format!("# mpv EDL v0\n{adresse}\n")),
        (
            "raccourci.url",
            format!("[InternetShortcut]\nURL={adresse}\n"),
        ),
        (
            "suite.mp4",
            format!("ffconcat version 1.0\nfile '{adresse}'\n"),
        ),
        (
            "suite locale.mp4",
            "ffconcat version 1.0\nfile 'voisin.mp4'\n".into(),
        ),
        (
            "disque.cue",
            "FILE \"voisin.mp4\" WAVE\n TRACK 01 AUDIO\n INDEX 01 00:00:00\n".into(),
        ),
    ];
    fs::copy(media("extrait.mp4"), dossier.path().join("voisin.mp4")).unwrap();
    let (lecteur, recus) = lecteur(None);
    for (i, (nom, contenu)) in pieges.iter().enumerate() {
        let n = i as u64 + 1;
        let piege = dossier.path().join(nom);
        fs::write(&piege, contenu).unwrap();
        lecteur.charger(&piege, n);
        let fin = loop {
            let (chargement, e) = recus.recv_timeout(GARDE_FOU).expect("une réponse");
            assert_eq!(chargement, n, "{nom}");
            if matches!(
                e,
                EvenementLecteur::Erreur | EvenementLecteur::PremiereImage | EvenementLecteur::Fin
            ) {
                break e;
            }
        };
        println!("{nom} : {fin:?}");
        assert_eq!(fin, EvenementLecteur::Erreur, "{nom}");
    }
    // Une adresse n'est pas un chemin.
    let n = pieges.len() as u64 + 1;
    lecteur.charger(Path::new(&adresse), n);
    attendre(&recus, n, "le refus de l'adresse", |e| {
        e == EvenementLecteur::Erreur
    });
    assert_eq!(
        serveur.accept().err().map(|e| e.kind()),
        Some(std::io::ErrorKind::WouldBlock),
        "aucune connexion"
    );

    // Un sous-titre et une pochette du même nom que la vidéo : pas une piste de plus.
    let video = dossier.path().join("voisin.mp4");
    fs::write(
        dossier.path().join("voisin.srt"),
        "1\n00:00:00,000 --> 00:00:02,000\nvoisin\n",
    )
    .unwrap();
    fs::copy(media("photo.jpg"), dossier.path().join("voisin.jpg")).unwrap();
    fs::copy(media("chanson.mp3"), dossier.path().join("voisin.mp3")).unwrap();
    lecteur.charger(&video, n + 1);
    attendre(&recus, n + 1, "PremiereImage", |e| {
        e == EvenementLecteur::PremiereImage
    });
    assert_eq!(
        lue(&lecteur, c"track-list/count").as_deref(),
        Some("2"),
        "l'image et le son de la vidéo, rien d'autre"
    );
    assert_eq!(lue(&lecteur, c"playlist-count").as_deref(), Some("1"));
}

#[test]
#[ignore = "charge la vraie DLL de mpv : à lancer à la main"]
fn essai_une_rafale_ne_dit_que_le_dernier() {
    let (lecteur, recus) = lecteur(None);
    // Bien plus d'ordres que la file de réponses de mpv n'a de places (1 000).
    const DERNIER: u64 = 2_000;
    for n in 1..=DERNIER {
        lecteur.charger(&media(["extrait.mp4", "chanson.mp3"][n as usize % 2]), n);
    }
    let debut = Instant::now();
    let mut dernier = 0;
    loop {
        let (n, e) = recus.recv_timeout(GARDE_FOU).expect("le dernier arrive");
        assert!(n >= dernier, "{e:?} du {n} après le {dernier}");
        assert_ne!(e, EvenementLecteur::Erreur, "le {n} est un bon fichier");
        dernier = n;
        if n == DERNIER && e == EvenementLecteur::PremiereImage {
            break;
        }
    }
    println!(
        "{DERNIER} chargements, le dernier part en {:.1} ms",
        ms(debut.elapsed())
    );
}
