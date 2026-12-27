//! Le parcours d'un dossier, dans un dossier temporaire à chaque essai.

use std::fs::{self, File};
use std::os::windows::fs::OpenOptionsExt;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::Instant;

use tempfile::TempDir;
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_SYSTEM,
    FILE_FLAGS_AND_ATTRIBUTES, SetFileAttributesW,
};
use windows::core::HSTRING;

use super::*;
use crate::image::tests::mesures::memoire;

fn jeton() -> Jeton {
    Jeton::new(Arc::new(AtomicU64::new(1)), 1)
}

fn jeton_perime() -> Jeton {
    Jeton::new(Arc::new(AtomicU64::new(2)), 1)
}

/// Un dossier temporaire et ses fichiers, chacun de sa taille ; « nom/ » est un dossier.
fn dossier(elements: &[(&str, usize)]) -> TempDir {
    let racine = tempfile::tempdir().unwrap();
    for &(nom, taille) in elements {
        let chemin = racine.path().join(nom);
        if nom.ends_with('/') {
            fs::create_dir_all(chemin).unwrap();
        } else {
            fs::create_dir_all(chemin.parent().unwrap()).unwrap();
            fs::write(chemin, vec![b'x'; taille]).unwrap();
        }
    }
    racine
}

fn marquer(chemin: &Path, attribut: FILE_FLAGS_AND_ATTRIBUTES) {
    // SAFETY: chemin en UTF-16 terminé, vivant pendant l'appel.
    unsafe { SetFileAttributesW(&HSTRING::from(chemin.as_os_str()), attribut) }.unwrap();
}

/// Le parcours entier, borné comme dans l'appli.
fn parcouru(racine: &Path) -> FicheDossier {
    parcourir(racine, false, BORNE_DOSSIER, &jeton()).unwrap()
}

/// Les noms des éléments à montrer.
fn noms(fiche: &FicheDossier) -> Vec<String> {
    let nom = |c: &PathBuf| c.file_name().unwrap().to_string_lossy().into_owned();
    fiche.a_montrer.iter().map(nom).collect()
}

const EXEMPLE: [(&str, usize); 5] = [
    ("a.txt", 10),
    ("b.txt", 20),
    ("c.txt", 30),
    ("Sous/d.txt", 5),
    ("Vide/", 0),
];

#[test]
fn compte_dossiers_et_fichiers_et_taille() {
    let racine = dossier(&EXEMPLE);
    let attendue = FicheDossier {
        dossiers: 2,
        fichiers: 3,
        taille: Some(65),
        ..FicheDossier::default()
    };
    assert_eq!(parcouru(racine.path()), attendue);
}

#[test]
fn les_enfants_se_comptent_sans_la_taille() {
    let racine = dossier(&EXEMPLE);
    let attendue = FicheDossier {
        dossiers: 2,
        fichiers: 3,
        ..FicheDossier::default()
    };
    assert_eq!(
        enfants(racine.path(), false, &jeton()).unwrap(),
        attendue,
        "ni taille, ni borne : elle reste à calculer"
    );
}

#[test]
fn taille_de_dossier_bornee() {
    let noms: Vec<String> = (0..15).map(|i| format!("{i}.txt")).collect();
    let elements: Vec<(&str, usize)> = noms.iter().map(|n| (n.as_str(), 1)).collect();
    let racine = dossier(&elements);
    let fiche = |borne| parcourir(racine.path(), false, borne, &jeton()).unwrap();
    assert!(fiche(10).borne_atteinte);
    assert_eq!(fiche(10).taille, None);
    assert_eq!(fiche(10).fichiers, 15, "les enfants directs, tous comptés");
    // La borne exacte est permise.
    assert!(!fiche(15).borne_atteinte);
    assert_eq!(fiche(15).taille, Some(15));
    // Elle compte tout l'arbre, pas les seuls enfants.
    let profond = dossier(&[("a/1", 1), ("a/2", 1), ("a/3", 1)]);
    let fiche = parcourir(profond.path(), false, 3, &jeton()).unwrap();
    assert!(fiche.borne_atteinte);
}

#[test]
fn jonction_non_suivie() {
    let ailleurs = dossier(&[("gros.bin", 1000)]);
    let racine = dossier(&[("a.txt", 7)]);
    recif_sys::essais::jonction(&racine.path().join("Lien"), ailleurs.path());
    let fiche = parcouru(racine.path());
    assert_eq!(fiche.taille, Some(7));
    assert_eq!(
        (fiche.dossiers, fiche.fichiers),
        (1, 1),
        "la jonction elle-même compte"
    );
    assert!(
        !fiche.partielle,
        "rien ne manque : ce qu'elle montre est ailleurs"
    );
}

#[test]
fn vignettes_des_premieres_images() {
    let racine = dossier(&[
        ("img10.png", 1),
        ("img2.png", 1),
        ("img3.png", 1),
        ("img4.png", 1),
        ("img5.png", 1),
        ("img6.png", 1),
        ("img7.png", 1),
        ("img8.png", 1),
        ("a.txt", 1),
        ("Sous/img1.png", 1),
    ]);
    let attendus = [
        "img2.png", "img3.png", "img4.png", "img5.png", "img6.png", "img7.png",
    ];
    assert_eq!(noms(&parcouru(racine.path())), attendus);
    // Sept de moins : « img10 » vient après les autres.
    fs::remove_file(racine.path().join("img7.png")).unwrap();
    fs::remove_file(racine.path().join("img8.png")).unwrap();
    let premiers = enfants(racine.path(), false, &jeton()).unwrap();
    assert_eq!(noms(&premiers).last().unwrap(), "img10.png");
}

#[test]
fn un_fichier_du_nuage_se_compte_sans_vignette() {
    let racine = dossier(&[("ici.png", 3), ("nuage.png", 4), ("Nuage/a.txt", 5)]);
    marquer(&racine.path().join("nuage.png"), FILE_ATTRIBUTE_OFFLINE);
    let fiche = parcouru(racine.path());
    assert_eq!(noms(&fiche), ["ici.png"]);
    assert_eq!((fiche.fichiers, fiche.taille), (2, Some(12)));
    assert!(!fiche.partielle);
    // Un dossier du nuage ne se lit pas : Windows irait en chercher la liste.
    marquer(&racine.path().join("Nuage"), FILE_ATTRIBUTE_OFFLINE);
    let fiche = parcouru(racine.path());
    assert_eq!((fiche.dossiers, fiche.taille), (1, Some(7)));
    assert!(fiche.partielle);
}

#[test]
fn les_caches_se_comptent_comme_dans_la_liste_et_pesent_toujours() {
    let racine = dossier(&[("vu.png", 1), ("cache.png", 10), ("Cache/a.txt", 100)]);
    marquer(&racine.path().join("cache.png"), FILE_ATTRIBUTE_HIDDEN);
    marquer(&racine.path().join("Cache"), FILE_ATTRIBUTE_HIDDEN);
    let fiche = |caches| parcourir(racine.path(), caches, BORNE_DOSSIER, &jeton()).unwrap();
    let sans = fiche(false);
    assert_eq!((sans.dossiers, sans.fichiers), (0, 1));
    assert_eq!(noms(&sans), ["vu.png"]);
    let avec = fiche(true);
    assert_eq!((avec.dossiers, avec.fichiers), (1, 2));
    assert_eq!((sans.taille, avec.taille), (Some(111), Some(111)));
}

#[test]
fn un_protege_pese_sans_se_compter() {
    let racine = dossier(&[("vu.png", 1), ("protege.png", 10)]);
    let protege = FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM;
    marquer(&racine.path().join("protege.png"), protege);
    let fiche = parcourir(racine.path(), true, BORNE_DOSSIER, &jeton()).unwrap();
    assert_eq!((fiche.fichiers, fiche.taille), (1, Some(11)));
    assert_eq!(noms(&fiche), ["vu.png"]);
}

/// `dossier` tenu sans partage : tant que la poignée vit, Windows en refuse la lecture, comme
/// celle d'un dossier interdit.
fn interdire(dossier: &Path) -> File {
    const FILE_LIST_DIRECTORY: u32 = 1;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    File::options()
        .access_mode(FILE_LIST_DIRECTORY)
        .share_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(dossier)
        .unwrap()
}

#[test]
fn un_sous_dossier_interdit_laisse_compter_le_reste() {
    let racine = dossier(&[("a.txt", 7), ("Interdit/b.txt", 100)]);
    let interdit = racine.path().join("Interdit");
    let _tenu = interdire(&interdit);
    let fiche = parcouru(racine.path());
    let refuse = enfants(&interdit, false, &jeton());
    assert_eq!((fiche.dossiers, fiche.fichiers), (1, 1));
    assert_eq!(fiche.taille, Some(7));
    assert!(fiche.partielle, "la taille ne se dit pas exacte");
    assert_eq!(refuse, Err(Echec::Illisible), "lui-même ne se lit pas");
}

#[test]
fn parcours_annule() {
    let racine = dossier(&EXEMPLE);
    let perime = jeton_perime();
    let annule = Err(Echec::Annule);
    assert_eq!(
        parcourir(racine.path(), false, BORNE_DOSSIER, &perime),
        annule
    );
    assert_eq!(enfants(racine.path(), false, &perime), annule);
}

/// À lancer à la main, sur de vrais dossiers, en lecture seule :
/// `RECIF_DOSSIERS="C:\Windows\WinSxS;…" cargo test -p recif-apercu --release -j 1 --lib --
/// --ignored mesure_de_vrais_dossiers --nocapture`.
#[test]
#[ignore = "mesure sur les dossiers de RECIF_DOSSIERS"]
fn mesure_de_vrais_dossiers() {
    for chemin in std::env::var("RECIF_DOSSIERS").unwrap().split(';') {
        let chemin = Path::new(chemin);
        for passage in 1..=2 {
            let debut = Instant::now();
            let directs = enfants(chemin, true, &jeton()).unwrap();
            let premiers = debut.elapsed();
            let debut = Instant::now();
            let fiche = parcourir(chemin, true, BORNE_DOSSIER, &jeton()).unwrap();
            let entier = debut.elapsed();
            let debut = Instant::now();
            let sans_borne = parcourir(chemin, true, usize::MAX, &jeton()).unwrap();
            println!(
                "{} (passage {passage}) : {} dossiers et {} fichiers en {premiers:?} ; borné en \
                 {entier:?} (borne atteinte : {}, partielle : {}) ; sans borne en {:?} ({:?} \
                 octets) ; mémoire (Mo) {:?}",
                chemin.display(),
                directs.dossiers,
                directs.fichiers,
                fiche.borne_atteinte,
                fiche.partielle,
                debut.elapsed(),
                sans_borne.taille,
                memoire()
            );
        }
        // L'arrêt par le jeton, 20 ms après le départ d'un parcours sans borne.
        let courante = Arc::new(AtomicU64::new(1));
        let jeton = Jeton::new(Arc::clone(&courante), 1);
        let (fin, perime) = std::thread::scope(|s| {
            let fil = s.spawn(|| {
                let fiche = parcourir(chemin, true, usize::MAX, &jeton);
                (fiche.map(drop), Instant::now())
            });
            std::thread::sleep(std::time::Duration::from_millis(20));
            courante.store(2, std::sync::atomic::Ordering::Release);
            let perime = Instant::now();
            (fil.join().unwrap(), perime)
        });
        println!(
            "  arrêté ({:?}) en {:?}",
            fin.0,
            fin.1.duration_since(perime)
        );
    }
}
