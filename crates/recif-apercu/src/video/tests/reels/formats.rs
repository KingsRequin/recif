//! Les formats qu'un explorateur rencontre, pour comparer deux DLL : `RECIF_MPV` nomme celle à essayer (sans elle, celle de
//! `just mpv`), `RECIF_MEDIAS` le dossier de `outils/medias-des-formats.py`.

use recif_sys::systeme::temps_processeur;

use super::*;

/// Le fichier, sa piste et le codage que mpv doit y reconnaître.
const VIDEOS: [(&str, &str); 17] = [
    ("h264.mp4", "h264"),
    ("hevc10.mkv", "hevc"),
    ("av1.mkv", "av1"),
    ("vp9.webm", "vp9"),
    ("mpeg4.avi", "mpeg4"),
    ("anime.gif", "gif"),
    ("prores.mov", "prores"),
    ("dnxhr.mov", "dnxhd"),
    ("mpeg2.mpg", "mpeg2video"),
    ("camescope.m2ts", "h264"),
    ("wmv2.wmv", "wmv2"),
    ("wmv3.rcv", "wmv3"),
    ("vc1.vc1", "vc1"),
    ("mjpeg.avi", "mjpeg"),
    ("sorenson.flv", "flv1"),
    ("theora.ogv", "theora"),
    ("telephone.3gp", "h263"),
];
const SONS: [(&str, &str); 19] = [
    ("aac.m4a", "aac"),
    ("ac3.ac3", "ac3"),
    ("flac.flac", "flac"),
    ("opus.opus", "opus"),
    ("vorbis.ogg", "vorbis"),
    ("mp3.mp3", "mp3"),
    ("eac3.eac3", "eac3"),
    ("dts.dts", "dts"),
    ("alac.m4a", "alac"),
    ("monkeys.ape", "ape"),
    ("wavpack.wv", "wavpack"),
    ("trueaudio.tta", "tta"),
    ("wma.wma", "wmav2"),
    ("wmapro.wma", "wmapro"),
    ("sans-perte.wma", "wmalossless"),
    ("pcm.wav", "pcm_s16le"),
    ("pcm.aiff", "pcm_s16be"),
    ("television.m2ts", "s302m"),
    ("son-dv.wav", "dvaudio"),
];
const SOUS_TITRES: [(&str, &str); 4] = [
    ("subrip.mkv", "subrip"),
    ("ass.mkv", "ass"),
    ("movtext.mp4", "mov_text"),
    ("webvtt.webm", "webvtt"),
];

fn dossier() -> PathBuf {
    std::env::var_os("RECIF_MEDIAS")
        .expect("RECIF_MEDIAS")
        .into()
}

/// Lit chaque fichier trois fois ; dit la plus courte attente de sa première image.
fn lire(lecteur: &Lecteur, recus: &Recus, fichiers: &[(&str, &str)], codage: &std::ffi::CStr) {
    let mut n = 0;
    for (nom, attendu) in fichiers {
        let mut meilleure = Duration::MAX;
        for _ in 0..3 {
            n += 1;
            let debut = Instant::now();
            lecteur.charger(&dossier().join(nom), n);
            loop {
                let (chargement, e) = recus.recv_timeout(GARDE_FOU).expect(nom);
                assert_ne!(e, EvenementLecteur::Erreur, "{nom} ne se lit pas");
                if (chargement, e) == (n, EvenementLecteur::PremiereImage) {
                    break;
                }
            }
            meilleure = meilleure.min(debut.elapsed());
        }
        let lu = lue(lecteur, codage).unwrap_or_default();
        println!(
            "{nom} : {:.1} ms, codage {lu}, décodage {}, mémoire {:.1} Mio",
            ms(meilleure),
            lue(lecteur, c"hwdec-current").unwrap_or_default(),
            mo(memoire_privee())
        );
        assert_eq!(lu, *attendu, "{nom}");
    }
}

/// Ce que mpv consomme, le dernier fichier lâché.
fn au_repos(lecteur: &Lecteur) {
    lecteur.arreter();
    std::thread::sleep(Duration::from_secs(1));
    let (avant, debut) = (temps_processeur().unwrap(), Instant::now());
    std::thread::sleep(Duration::from_secs(5));
    let pris = temps_processeur().unwrap() - avant;
    println!(
        "au repos : {:.2} ms de processeur par seconde, mémoire {:.1} Mio",
        ms(pris) / debut.elapsed().as_secs_f64(),
        mo(memoire_privee())
    );
}

#[test]
#[ignore = "charge la vraie DLL de mpv, sous un parent caché : à lancer à la main"]
fn essai_chaque_video_courante_se_lit() {
    let parent = ParentCache::nouveau();
    let enfant = FenetreEnfant::creer(parent.hwnd(), 0x0010_1113).unwrap();
    enfant.placer(0, 0, 640, 360);
    enfant.montrer(true);
    let wid = enfant.hwnd();
    let (lecteur, recus) = en_pompant(move || lecteur(Some(wid)));
    en_pompant(move || {
        println!("{:?}", lue(&lecteur, c"mpv-version"));
        lire(&lecteur, &recus, &VIDEOS, c"video-format");
        au_repos(&lecteur);
    });
    jamais_au_premier_plan("les formats");
}

#[test]
#[ignore = "charge la vraie DLL de mpv : à lancer à la main"]
fn essai_chaque_son_courant_se_lit() {
    let (lecteur, recus) = lecteur(None);
    lire(&lecteur, &recus, &SONS, c"audio-codec-name");
    au_repos(&lecteur);
}

/// Les sous-titres d'une vidéo : reconnus, choisis et lus.
#[test]
#[ignore = "charge la vraie DLL de mpv, sous un parent caché : à lancer à la main"]
fn essai_les_sous_titres_se_lisent() {
    let parent = ParentCache::nouveau();
    let enfant = FenetreEnfant::creer(parent.hwnd(), 0x0010_1113).unwrap();
    enfant.placer(0, 0, 640, 360);
    enfant.montrer(true);
    let wid = enfant.hwnd();
    let (lecteur, recus) = en_pompant(move || lecteur(Some(wid)));
    en_pompant(move || {
        for (n, (nom, codage)) in (1..).zip(SOUS_TITRES) {
            lecteur.charger(&dossier().join(nom), n);
            loop {
                let (chargement, e) = recus.recv_timeout(GARDE_FOU).expect(nom);
                assert_ne!(e, EvenementLecteur::Erreur, "{nom} ne se lit pas");
                if chargement == n
                    && matches!(e, EvenementLecteur::Position { secondes, .. } if secondes > 0.5)
                {
                    break;
                }
            }
            assert_eq!(
                lue(&lecteur, c"current-tracks/sub/codec").as_deref(),
                Some(codage),
                "{nom}"
            );
            let texte = lue(&lecteur, c"sub-text");
            println!("{nom} : {codage}, {texte:?}");
            assert_eq!(texte.as_deref(), Some("Voilà l'été"), "{nom}");
        }
    });
}

/// Un fichier dont aucun décodeur ne veut se refuse, et le suivant se lit : mpv 0.42.0 tel quel essaie sans fin.
#[test]
#[ignore = "charge la vraie DLL de mpv, sous un parent caché : à lancer à la main"]
fn essai_une_video_cassee_se_refuse() {
    let parent = ParentCache::nouveau();
    let enfant = FenetreEnfant::creer(parent.hwnd(), 0x0010_1113).unwrap();
    enfant.placer(0, 0, 640, 360);
    enfant.montrer(true);
    let wid = enfant.hwnd();
    let (lecteur, recus) = en_pompant(move || lecteur(Some(wid)));
    en_pompant(move || {
        lecteur.charger(&dossier().join("vc1-casse.mkv"), 1);
        attendre(&recus, 1, "le refus", |e| e == EvenementLecteur::Erreur);
        lecteur.charger(&dossier().join("vc1.vc1"), 2);
        attendre(&recus, 2, "PremiereImage", |e| {
            e == EvenementLecteur::PremiereImage
        });
    });
}
