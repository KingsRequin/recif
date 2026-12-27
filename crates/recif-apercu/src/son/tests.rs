//! Les essais du lecteur des sons, sur `chanson.mp3` (`outils/rendus/medias/`) et sur des fichiers
//! faits ici (`fabriques`). Les mesures sont dans `mesures`.

mod etiquettes;
mod fabriques;
mod mesures;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use self::fabriques::{sinus, wav, wav_annonce};
use super::*;
use crate::image::tests::fabriques::media;

/// Un jeton que rien ne périme.
fn jeton() -> Jeton {
    Jeton::new(Default::default(), 0)
}

fn poser(dossier: &Path, nom: &str, octets: impl AsRef<[u8]>) -> PathBuf {
    let chemin = dossier.join(nom);
    fs::write(&chemin, octets).unwrap();
    chemin
}

#[test]
fn onde_d_un_wav() {
    let dossier = tempfile::tempdir().unwrap();
    let chemin = poser(dossier.path(), "a.wav", wav(&sinus(8000)));
    let onde = onde(&chemin, &jeton()).unwrap();
    assert_eq!(onde.len(), COLONNES_ONDE);
    assert!(onde.iter().all(|&pic| pic > 200), "{onde:?}");
}

#[test]
fn onde_d_un_mp3() {
    let onde = onde(&media("chanson.mp3"), &jeton()).unwrap();
    assert_eq!(onde.len(), COLONNES_ONDE);
    assert_eq!(onde.iter().max(), Some(&255));
    assert!(
        onde.iter().filter(|&&pic| pic > 20).count() > 300,
        "{onde:?}"
    );
}

/// Une vidéo sans image se présente comme un son.
#[test]
fn onde_d_une_video_sans_image() {
    for nom in ["son-seul.mp4", "pochette-seule.mp4"] {
        let onde = onde(&media(nom), &jeton()).unwrap();
        assert_eq!((onde.len(), onde.iter().max()), (400, Some(&255)), "{nom}");
    }
}

#[test]
fn son_illisible() {
    let dossier = tempfile::tempdir().unwrap();
    let chemin = poser(dossier.path(), "x.mp3", vec![0x5A; 1024]);
    assert_eq!(onde(&chemin, &jeton()), Err(Echec::Illisible));
    let vues = super::etiquettes(&chemin, 96, &jeton());
    assert_eq!(vues, Etiquettes::default());
    let absent = dossier.path().join("absent.mp3");
    assert_eq!(onde(&absent, &jeton()), Err(Echec::Illisible));
}

#[test]
fn son_annule() {
    let generation = Arc::new(AtomicU64::new(0));
    let jeton = Jeton::new(Arc::clone(&generation), 0);
    generation.store(1, Ordering::Release);
    let chemin = media("chanson.mp3");
    assert_eq!(onde(&chemin, &jeton), Err(Echec::Annule));
    assert_eq!(
        super::etiquettes(&chemin, 96, &jeton),
        Etiquettes::default(),
        "plus rien ne se lit"
    );
}

#[test]
fn trop_lourd_il_n_a_pas_d_onde() {
    let dossier = tempfile::tempdir().unwrap();
    let chemin = poser(dossier.path(), "a.wav", wav(&sinus(8000)));
    let fichier = fs::File::options().write(true).open(&chemin).unwrap();
    fichier.set_len(TAILLE_MAX_ONDE + 1).unwrap();
    assert_eq!(onde(&chemin, &jeton()), Err(Echec::TropGros));
}

/// Un en-tête qui annonce trop, ou une longueur inconnue : l'onde remplit ses colonnes.
#[test]
fn duree_annoncee_fausse_onde_entiere() {
    let dossier = tempfile::tempdir().unwrap();
    for annonce in [400_000, u32::MAX] {
        let chemin = poser(dossier.path(), "a.wav", wav_annonce(&sinus(8000), annonce));
        let onde = onde(&chemin, &jeton()).unwrap();
        assert!(onde.iter().all(|&pic| pic > 200), "{annonce} : {onde:?}");
    }
}

/// Un trou au milieu d'un AAC : ce qui le suit garde sa place.
#[test]
fn l_onde_reprend_apres_un_trou() {
    let dossier = tempfile::tempdir().unwrap();
    // La première moitié est muette, la seconde sonne.
    let (muet, fort) = ([0x01, 0x18, 0x20, 0x07], fabriques::paquet_aac());
    let trou = [0xFF, 0xF1, 0x7C, 0, 0, 0, 0].repeat(40);
    let moitie = |paquet: &[u8]| fabriques::adts(paquet).repeat(30);
    let octets = [moitie(&muet), trou, moitie(&fort)].concat();
    let onde = onde(&poser(dossier.path(), "a.aac", octets), &jeton()).unwrap();
    let fortes = onde.iter().filter(|&&pic| pic > 100).count();
    assert!((180..=220).contains(&fortes), "{fortes} : {onde:?}");
    assert!(onde[..180].iter().all(|&pic| pic < 50), "{onde:?}");
}

/// Deux OGG mis bout à bout, comme une radio enregistrée : l'onde a les deux.
#[test]
fn onde_d_un_ogg_en_deux_morceaux() {
    let onde = onde(&media("enchaine.ogg"), &jeton()).unwrap();
    assert!(
        onde[20..180].iter().all(|pic| (40..100).contains(pic)),
        "{onde:?}"
    );
    assert!(onde[220..380].iter().all(|&pic| pic > 200), "{onde:?}");
}

/// Coupé n'importe où, un fichier rend ce qu'il a, ou un échec ; il ne boucle pas.
#[test]
fn son_tronque() {
    let dossier = tempfile::tempdir().unwrap();
    for nom in ["chanson.mp3", "son-seul.mp4"] {
        let entier = fs::read(media(nom)).unwrap();
        for part in 1..16 {
            let chemin = poser(dossier.path(), nom, &entier[..entier.len() * part / 16]);
            match onde(&chemin, &jeton()) {
                Ok(onde) => assert_eq!(onde.len(), COLONNES_ONDE),
                Err(echec) => assert_eq!(echec, Echec::Illisible),
            }
            super::etiquettes(&chemin, 96, &jeton());
        }
        let presque = poser(dossier.path(), nom, &entier[..entier.len() * 15 / 16]);
        assert!(onde(&presque, &jeton()).is_ok() || nom.ends_with("mp4"));
    }
}

/// Un codage que symphonia ne décode pas n'est pas un fichier abîmé.
#[test]
fn sans_decodeur_il_n_a_pas_d_onde() {
    let dossier = tempfile::tempdir().unwrap();
    let chemin = poser(dossier.path(), "a.opus", fabriques::opus());
    assert_eq!(onde(&chemin, &jeton()), Err(Echec::SansLecteur));
}
