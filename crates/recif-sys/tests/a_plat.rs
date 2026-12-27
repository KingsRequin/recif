//! Tests de la lecture d'un dossier à plat (accès réel au disque, dans un dossier temporaire).

use std::cell::Cell;
use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use recif_core::entree::Entree;
use recif_sys::essais::jonction;
use recif_sys::liste::{
    BilanAPlat, BilanDeFouille, Entrer, ErreurListe, fouiller, lire_entree_a_plat, lister_a_plat,
};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAGS_AND_ATTRIBUTES, FILE_LIST_DIRECTORY, FILE_SHARE_NONE, OPEN_EXISTING,
    SetFileAttributesW,
};
use windows::core::HSTRING;

const TOUT: usize = usize::MAX;

/// Tous les fichiers, dans l'ordre de la lecture, et son bilan.
fn tout(dossier: &Path, voir_caches: bool, limite: usize) -> (Vec<Entree>, BilanAPlat) {
    let mut entrees = Vec::new();
    let bilan = lister_a_plat(dossier, voir_caches, 256, limite, &|| true, &mut |lot| {
        assert!(!lot.is_empty(), "un lot vide ne se remet pas");
        entrees.extend(lot);
        ControlFlow::Continue(())
    });
    (entrees, bilan.expect("lecture"))
}

fn noms(entrees: &[Entree]) -> Vec<&str> {
    let mut noms: Vec<&str> = entrees.iter().map(|e| e.nom.to_str().unwrap()).collect();
    noms.sort_unstable();
    noms
}

fn dossiers(noms: &[&str]) -> BTreeSet<OsString> {
    noms.iter().map(OsString::from).collect()
}

/// Écrit ces fichiers sous `racine`, avec les dossiers qu'il leur faut.
fn remplir(racine: &Path, fichiers: &[&str]) {
    for fichier in fichiers {
        let chemin = racine.join(fichier);
        fs::create_dir_all(chemin.parent().unwrap()).unwrap();
        fs::write(chemin, fichier).unwrap();
    }
}

fn poser_attributs(chemin: &Path, attributs: FILE_FLAGS_AND_ATTRIBUTES) {
    // SAFETY: la chaîne vit pendant l'appel.
    unsafe { SetFileAttributesW(&HSTRING::from(chemin), attributs) }.expect("attributs posés");
}

#[test]
fn a_plat_rend_les_fichiers_seuls() {
    let tmp = tempfile::tempdir().unwrap();
    let racine = tmp.path();
    remplir(
        racine,
        &[
            "note.txt",
            r"été\note.txt",
            r"été\2026\plage.jpg",
            r"secret\cache.txt",
            r"protege\non.txt",
        ],
    );
    fs::create_dir(racine.join("vide")).unwrap();
    poser_attributs(&racine.join("secret"), FILE_ATTRIBUTE_HIDDEN);
    poser_attributs(
        &racine.join("protege"),
        FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM,
    );

    let (entrees, bilan) = tout(racine, false, TOUT);
    assert_eq!(
        noms(&entrees),
        ["note.txt", r"été\2026\plage.jpg", r"été\note.txt"]
    );
    assert!(entrees.iter().all(|e| !e.est_dossier));
    // Le dossier montré d'abord, puis niveau par niveau.
    assert_eq!(entrees[0].nom, "note.txt");
    assert_eq!(entrees[2].nom, r"été\2026\plage.jpg");
    assert_eq!(entrees[2].taille, r"été\2026\plage.jpg".len() as u64);
    assert_eq!(
        bilan,
        BilanAPlat {
            dossiers: dossiers(&["", "été", r"été\2026", "vide"]),
            illisibles: 0,
            limite_atteinte: false,
        }
    );
    // Un dossier caché seulement avec les fichiers cachés, un protégé jamais (R828).
    let (entrees, bilan) = tout(racine, true, TOUT);
    assert!(noms(&entrees).contains(&r"secret\cache.txt"));
    assert!(!noms(&entrees).contains(&r"protege\non.txt"));
    assert!(bilan.dossiers.contains(OsStr::new("secret")));

    // Le dossier montré, lui, dit son erreur.
    let absent = lister_a_plat(&racine.join("absent"), true, 1, TOUT, &|| true, &mut |_| {
        ControlFlow::Continue(())
    });
    assert_eq!(absent, Err(ErreurListe::Introuvable));
}

#[test]
fn une_entree_se_relit_comme_la_liste_a_plat() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["a.txt", r"sous\b.txt"]);
    jonction(&tmp.path().join("lien"), &tmp.path().join("sous"));
    let (entrees, _) = tout(tmp.path(), false, TOUT);
    for entree in &entrees {
        let relue = lire_entree_a_plat(tmp.path(), &entree.nom, false).unwrap();
        assert_eq!(relue.as_ref(), Some(entree));
    }
    let relire = |nom: &str| lire_entree_a_plat(tmp.path(), OsStr::new(nom), false).unwrap();
    // La casse du disque pour l'élément lui-même.
    assert_eq!(relire(r"sous\B.TXT").unwrap().nom, r"sous\b.txt");
    assert!(relire("sous").is_some_and(|e| e.est_dossier));
    assert_eq!(relire("lien"), None, "un lien ne se lirait pas");
    assert_eq!(relire(r"sous\parti.txt"), None);
}

#[test]
fn une_jonction_vers_le_parent_ne_boucle_pas() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &[r"sous\a.txt"]);
    jonction(&tmp.path().join(r"sous\retour"), tmp.path());
    let (entrees, bilan) = tout(tmp.path(), true, 1000);
    assert_eq!(noms(&entrees), [r"sous\a.txt"]);
    assert_eq!(bilan.dossiers, dossiers(&["", "sous"]));
    assert_eq!(bilan.illisibles, 0);
}

#[test]
fn un_lien_de_dossier_n_est_pas_suivi() {
    let tmp = tempfile::tempdir().unwrap();
    let ailleurs = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["a.txt"]);
    remplir(ailleurs.path(), &["b.txt"]);
    let lien = tmp.path().join("lien");
    // Sans le mode développeur ni droits d'administrateur, Windows refuse un lien symbolique : une
    // jonction prend sa place, et l'étiquette d'un lien se juge dans `seul_un_autre_nom_est_un_lien`.
    if std::os::windows::fs::symlink_dir(ailleurs.path(), &lien).is_err() {
        jonction(&lien, ailleurs.path());
    }
    assert!(lien.join("b.txt").exists(), "le lien mène au dossier");
    let (entrees, bilan) = tout(tmp.path(), true, TOUT);
    assert_eq!(noms(&entrees), ["a.txt"]);
    assert_eq!(bilan.dossiers, dossiers(&[""]));
}

#[test]
fn la_limite_arrete_la_lecture() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(
        tmp.path(),
        &["a.txt", r"1\b.txt", r"1\c.txt", r"1\2\d.txt", r"1\2\e.txt"],
    );
    let (entrees, bilan) = tout(tmp.path(), true, 2);
    assert_eq!(entrees.len(), 2);
    assert_eq!(entrees[0].nom, "a.txt", "les plus proches d'abord");
    assert!(bilan.limite_atteinte);
    assert!(!bilan.dossiers.contains(OsStr::new(r"1\2")));
    // Juste ce qu'il y a : rien ne manque, rien n'est à dire.
    let (entrees, bilan) = tout(tmp.path(), true, 5);
    assert_eq!(entrees.len(), 5);
    assert!(!bilan.limite_atteinte);
}

#[test]
fn l_arret_se_voit_avant_le_dossier_suivant() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["a.txt", r"1\b.txt", r"2\c.txt"]);
    // L'arrêt arrive pendant la lecture du dossier montré.
    let continuer = Cell::new(true);
    let mut lots = Vec::new();
    let bilan = lister_a_plat(
        tmp.path(),
        true,
        256,
        TOUT,
        &|| continuer.get(),
        &mut |lot| {
            lots.push(noms(&lot).join("|"));
            continuer.set(false);
            ControlFlow::Continue(())
        },
    )
    .unwrap();
    assert_eq!(lots, ["a.txt"]);
    assert_eq!(bilan.dossiers, dossiers(&[""]));
    // Le rappel arrête aussi, sans rien recevoir de plus.
    let mut appels = 0;
    lister_a_plat(tmp.path(), true, 1, TOUT, &|| true, &mut |_| {
        appels += 1;
        ControlFlow::Break(())
    })
    .unwrap();
    assert_eq!(appels, 1);
    // Au milieu d'un dossier sans fichier, plein de sous-dossiers.
    let large = tmp.path().join("large");
    for i in 0..600 {
        fs::create_dir_all(large.join(i.to_string())).unwrap();
    }
    let regards = Cell::new(0);
    lister_a_plat(
        &large,
        true,
        256,
        TOUT,
        &|| {
            regards.set(regards.get() + 1);
            regards.get() < 2
        },
        &mut |_| ControlFlow::Continue(()),
    )
    .unwrap();
    assert_eq!(regards.get(), 2, "arrêtée avant la fin du premier dossier");
}

#[test]
fn un_sous_dossier_illisible_se_compte() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["a.txt", r"ferme\b.txt", r"ouvert\c.txt"]);
    // Tenu sans partage : Windows refuse de le lister tant que cette poignée est ouverte.
    let ferme = HSTRING::from(tmp.path().join("ferme").as_path());
    // SAFETY: la chaîne vit pendant l'appel ; la poignée est fermée plus bas.
    let poignee = unsafe {
        CreateFileW(
            &ferme,
            FILE_LIST_DIRECTORY.0,
            FILE_SHARE_NONE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    }
    .expect("le dossier s'ouvre sans partage");
    let (entrees, bilan) = tout(tmp.path(), true, TOUT);
    let (fouilles, de_fouille) = fouille(tmp.path(), TOUT);
    // SAFETY: la poignée ouverte plus haut, fermée une fois.
    unsafe { CloseHandle(poignee) }.unwrap();
    assert_eq!(noms(&entrees), ["a.txt", r"ouvert\c.txt"]);
    assert_eq!(bilan.illisibles, 1);
    assert_eq!(bilan.dossiers, dossiers(&["", "ouvert"]));
    // Le dossier fermé se voit ; ce qu'il contient est sauté.
    assert_eq!(fouilles, ["a.txt", "ferme", "ouvert", r"ouvert\c.txt"]);
    assert_eq!(de_fouille.illisibles, 1);

    // Disparu entre sa découverte et sa lecture, un sous-dossier n'est pas illisible.
    let mut vus = Vec::new();
    let parti = tmp.path().join("ferme");
    let bilan = lister_a_plat(tmp.path(), true, 256, TOUT, &|| true, &mut |lot| {
        if parti.exists() {
            fs::remove_dir_all(&parti).unwrap();
        }
        vus.extend(lot);
        ControlFlow::Continue(())
    })
    .unwrap();
    assert_eq!(noms(&vus), ["a.txt", r"ouvert\c.txt"]);
    assert_eq!(bilan.illisibles, 0);
}

#[test]
fn un_chemin_de_plus_de_260_se_lit() {
    let tmp = tempfile::tempdir().unwrap();
    let sous: PathBuf = (0..4).map(|_| "d".repeat(80)).collect();
    let etendu = PathBuf::from(format!(r"\\?\{}", tmp.path().display()));
    fs::create_dir_all(etendu.join(&sous)).unwrap();
    fs::write(etendu.join(&sous).join("fin.txt"), b"abc").unwrap();

    let (entrees, bilan) = tout(tmp.path(), true, TOUT);
    assert_eq!(entrees.len(), 1);
    assert_eq!(entrees[0].nom, sous.join("fin.txt").into_os_string());
    assert_eq!(bilan.dossiers.len(), 5);
    let relue = lire_entree_a_plat(tmp.path(), &entrees[0].nom, true).unwrap();
    assert_eq!(relue.as_ref(), Some(&entrees[0]));
    fs::remove_dir_all(etendu.join("d".repeat(80))).unwrap();
}

/// Les éléments que rend une fouille qui entre partout, dans l'ordre, et son bilan.
fn fouille(dossier: &Path, limite: usize) -> (Vec<String>, BilanDeFouille) {
    let mut vus = Vec::new();
    let bilan = fouiller(
        dossier,
        limite,
        &|| true,
        &|_| Entrer::Maintenant,
        &mut |e| {
            vus.push(e.nom.into_string().unwrap());
            ControlFlow::Continue(())
        },
    );
    (vus, bilan.expect("fouille"))
}

#[test]
fn la_fouille_rend_aussi_les_dossiers_et_les_liens_sans_les_suivre() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["a.txt", r"sous\b.txt", r"secret\c.txt"]);
    jonction(&tmp.path().join(r"sous\retour"), tmp.path());
    poser_attributs(&tmp.path().join("secret"), FILE_ATTRIBUTE_HIDDEN);
    let mut dossiers = Vec::new();
    let bilan = fouiller(
        tmp.path(),
        TOUT,
        &|| true,
        &|_| Entrer::Maintenant,
        &mut |e| {
            dossiers.push((e.nom.into_string().unwrap(), e.est_dossier));
            ControlFlow::Continue(())
        },
    );
    dossiers.sort();
    let attendus = [
        ("a.txt", false),
        ("secret", true),
        (r"secret\c.txt", false),
        ("sous", true),
        (r"sous\b.txt", false),
        (r"sous\retour", true),
    ];
    assert_eq!(dossiers, attendus.map(|(nom, d)| (nom.to_owned(), d)));
    let bilan = bilan.unwrap();
    assert_eq!((bilan.regardes, bilan.limite_atteinte), (6, false));
}

/// Un élément protégé de Windows (caché et système) ne se rend jamais ; un dossier n'en vaut qu'un.
#[test]
fn la_fouille_compte_les_elements_proteges() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(
        tmp.path(),
        &["a.txt", "desktop.ini", r"1\desktop.ini", r"protégé\b.txt"],
    );
    let protege = FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM;
    for nom in ["desktop.ini", r"1\desktop.ini", "protégé"] {
        poser_attributs(&tmp.path().join(nom), protege);
    }
    let (vus, bilan) = fouille(tmp.path(), TOUT);
    assert_eq!(vus, ["1", "a.txt"]);
    assert_eq!((bilan.regardes, bilan.proteges), (2, 3));
}

#[test]
fn la_fouille_choisit_ou_entrer_et_dans_quel_ordre() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(
        tmp.path(),
        &[r"apres\1\x.txt", r"jamais\y.txt", r"zone\1\2\z.txt"],
    );
    let entrer = |e: &Entree| match e.nom.to_str() {
        Some("apres") => Entrer::Apres,
        Some("jamais") => Entrer::Non,
        _ => Entrer::Maintenant,
    };
    let mut vus = Vec::new();
    fouiller(tmp.path(), TOUT, &|| true, &entrer, &mut |e| {
        vus.push(e.nom.into_string().unwrap());
        ControlFlow::Continue(())
    })
    .unwrap();
    // Ce qui attend ne se lit qu'une fois le reste fini, si profond soit-il.
    let attendus = [
        "apres",
        "jamais",
        "zone",
        r"zone\1",
        r"zone\1\2",
        r"zone\1\2\z.txt",
        r"apres\1",
        r"apres\1\x.txt",
    ];
    assert_eq!(vus, attendus);
}

#[test]
fn la_fouille_compte_ce_qu_elle_regarde_et_s_arrete_a_la_limite() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["a.txt", r"1\b.txt", r"1\c.txt"]);
    let (vus, bilan) = fouille(tmp.path(), 3);
    assert_eq!((vus.len(), bilan.regardes), (3, 3));
    assert!(bilan.limite_atteinte);
    let (vus, bilan) = fouille(tmp.path(), 4);
    assert_eq!((vus.len(), bilan.regardes), (4, 4));
    assert!(!bilan.limite_atteinte, "juste ce qu'il y a");
    // Personne n'en veut plus : ni un élément de trop, ni le dossier suivant.
    let mut vus = 0;
    fouiller(
        tmp.path(),
        TOUT,
        &|| true,
        &|_| Entrer::Maintenant,
        &mut |_| {
            vus += 1;
            ControlFlow::Break(())
        },
    )
    .unwrap();
    assert_eq!(vus, 1);
    let absent = fouiller(
        &tmp.path().join("absent"),
        9,
        &|| true,
        &|_| Entrer::Non,
        &mut |_| ControlFlow::Continue(()),
    );
    assert_eq!(absent, Err(ErreurListe::Introuvable));
}
