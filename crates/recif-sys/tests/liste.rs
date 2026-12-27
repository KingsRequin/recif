//! Tests de la liste d'un dossier (accès réel au disque, dans un dossier temporaire).

use std::ffi::OsString;
use std::fs;
use std::ops::ControlFlow;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use recif_core::entree::{Entree, attr};
use recif_sys::essais::{jonction, nom_court};
use recif_sys::liste::{
    ErreurListe, Relu, compter_elements, lire_entree, lister, relire, vraie_casse,
};
use recif_sys::temps::date_locale;
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM, FILE_FLAGS_AND_ATTRIBUTES, GetFileAttributesW,
    INVALID_FILE_ATTRIBUTES, SetFileAttributesW,
};
use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
use windows::core::PCWSTR;

fn tout_lister(dossier: &Path, voir_caches: bool) -> Result<Vec<Entree>, ErreurListe> {
    let mut tout = Vec::new();
    lister(dossier, voir_caches, 1000, &mut |lot| {
        tout.extend(lot);
        ControlFlow::Continue(())
    })?;
    Ok(tout)
}

fn noms(entrees: &[Entree]) -> Vec<String> {
    let mut v: Vec<String> = entrees
        .iter()
        .map(|e| e.nom_affiche().into_owned())
        .collect();
    v.sort();
    v
}

/// Ajoute `ajout` aux attributs de `chemin`, dans le processus (sans lancer `attrib`). Sur une
/// jonction, ce sont ceux du lien lui-même, comme `attrib /L`.
fn ajouter_attributs(chemin: &Path, ajout: FILE_FLAGS_AND_ATTRIBUTES) {
    let large: Vec<u16> = chemin.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: `large` est terminé par 0 et vit pendant les deux appels.
    unsafe {
        let actuels = GetFileAttributesW(PCWSTR(large.as_ptr()));
        assert_ne!(actuels, INVALID_FILE_ATTRIBUTES, "{}", chemin.display());
        SetFileAttributesW(
            PCWSTR(large.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(actuels | ajout.0),
        )
        .expect("attributs posés");
    }
}

#[test]
fn lots_de_1000_donnent_1000_1000_500() {
    let tmp = tempfile::tempdir().unwrap();
    for i in 0..2500 {
        fs::write(tmp.path().join(format!("f{i:04}.txt")), b"").unwrap();
    }
    let mut tailles = Vec::new();
    lister(tmp.path(), true, 1000, &mut |lot| {
        tailles.push(lot.len());
        ControlFlow::Continue(())
    })
    .unwrap();
    assert_eq!(tailles, vec![1000, 1000, 500]);
}

#[test]
fn rappel_qui_s_arrete_ne_recoit_plus_rien() {
    let tmp = tempfile::tempdir().unwrap();
    for i in 0..2500 {
        fs::write(tmp.path().join(format!("f{i:04}.txt")), b"").unwrap();
    }
    let mut tailles = Vec::new();
    let resultat = lister(tmp.path(), true, 1000, &mut |lot| {
        tailles.push(lot.len());
        ControlFlow::Break(())
    });
    assert_eq!(resultat, Ok(()), "un arrêt demandé n'est pas une erreur");
    assert_eq!(tailles, vec![1000], "ni lot suivant ni reste partiel");
}

#[test]
fn dossier_vide_ne_rappelle_jamais() {
    let tmp = tempfile::tempdir().unwrap();
    let mut appels = 0;
    lister(tmp.path(), true, 1000, &mut |_| {
        appels += 1;
        ControlFlow::Continue(())
    })
    .unwrap();
    assert_eq!(appels, 0);
}

#[test]
fn lot_de_zero_vaut_un() {
    let tmp = tempfile::tempdir().unwrap();
    fs::write(tmp.path().join("a"), b"").unwrap();
    fs::write(tmp.path().join("b"), b"").unwrap();
    let mut tailles = Vec::new();
    lister(tmp.path(), true, 0, &mut |lot| {
        tailles.push(lot.len());
        ControlFlow::Continue(())
    })
    .unwrap();
    assert_eq!(tailles, vec![1, 1]);
}

#[test]
fn un_fichier_cache_n_apparait_qu_avec_voir_caches() {
    let tmp = tempfile::tempdir().unwrap();
    fs::write(tmp.path().join("visible.txt"), b"x").unwrap();
    let cache = tmp.path().join("cache.txt");
    fs::write(&cache, b"x").unwrap();
    ajouter_attributs(&cache, FILE_ATTRIBUTE_HIDDEN);

    let sans = tout_lister(tmp.path(), false).unwrap();
    assert_eq!(noms(&sans), vec!["visible.txt"]);
    let avec = tout_lister(tmp.path(), true).unwrap();
    assert_eq!(noms(&avec), vec!["cache.txt", "visible.txt"]);
    let c = avec.iter().find(|e| e.nom == "cache.txt").unwrap();
    assert_ne!(c.attributs & attr::CACHE, 0);
    assert!(!c.est_dossier);
    assert_eq!(c.taille, 1);
}

#[test]
fn un_protege_ne_se_montre_jamais() {
    let tmp = tempfile::tempdir().unwrap();
    let proteges = FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM;
    let elements = [
        ("vu.txt", FILE_FLAGS_AND_ATTRIBUTES(0)),
        ("cache.txt", FILE_ATTRIBUTE_HIDDEN),
        ("systeme.txt", FILE_ATTRIBUTE_SYSTEM),
        ("desktop.ini", proteges),
        ("$RECYCLE.BIN", proteges),
    ];
    for (nom, ajout) in elements {
        let chemin = tmp.path().join(nom);
        if nom.starts_with('$') {
            fs::create_dir(&chemin).unwrap();
        } else {
            fs::write(&chemin, b"x").unwrap();
        }
        ajouter_attributs(&chemin, ajout);
    }
    for (voir_caches, attendus) in [
        (false, vec!["systeme.txt", "vu.txt"]),
        (true, vec!["cache.txt", "systeme.txt", "vu.txt"]),
    ] {
        assert_eq!(
            noms(&tout_lister(tmp.path(), voir_caches).unwrap()),
            attendus
        );
        let compte = compter_elements(tmp.path(), voir_caches).unwrap();
        assert_eq!(compte, attendus.len() as u64);
        // Un seul nom relu, comme le fait la surveillance.
        for (nom, _) in elements {
            let lue = lire_entree(&tmp.path().join(nom), voir_caches).unwrap();
            assert_eq!(lue.is_some(), attendus.contains(&nom), "{nom}");
        }
    }
}

/// Une jonction de test, retirée sans suivre le lien quand le test finit, même en échec.
struct Jonction(PathBuf);

impl Jonction {
    fn creer(lien: &Path, cible: &Path) -> Self {
        jonction(lien, cible);
        Self(lien.to_path_buf())
    }
}

impl Drop for Jonction {
    fn drop(&mut self) {
        // `remove_dir` retire le lien lui-même, jamais le contenu de sa cible.
        let _ = fs::remove_dir(&self.0);
    }
}

#[test]
fn jonction_de_compatibilite_jamais_rendue_jonction_ordinaire_oui() {
    let tmp = tempfile::tempdir().unwrap();
    let cible = tmp.path().join("cible");
    fs::create_dir(&cible).unwrap();
    let compat = tmp.path().join("Application Data");
    let ordinaire = tmp.path().join("raccourci");
    let _compat = Jonction::creer(&compat, &cible);
    let _ordinaire = Jonction::creer(&ordinaire, &cible);
    ajouter_attributs(&compat, FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM);

    let sans = tout_lister(tmp.path(), false).unwrap();
    let avec = tout_lister(tmp.path(), true).unwrap();
    assert_eq!(noms(&sans), vec!["cible", "raccourci"]);
    assert_eq!(noms(&avec), vec!["cible", "raccourci"]);
    let j = avec.iter().find(|e| e.nom == "raccourci").unwrap();
    assert_ne!(j.attributs & attr::POINT_ANALYSE, 0);
}

#[test]
fn noms_difficiles_emoji_pourcent_et_chemin_long() {
    let tmp = tempfile::tempdir().unwrap();
    fs::write(tmp.path().join("fête 🎉.txt"), b"").unwrap();
    fs::write(tmp.path().join("100%.txt"), b"").unwrap();
    let tout = tout_lister(tmp.path(), true).unwrap();
    assert_eq!(noms(&tout), vec!["100%.txt", "fête 🎉.txt"]);

    // Fichier au bout d'un chemin de plus de 300 caractères.
    let mut long: PathBuf = PathBuf::from(format!(r"\\?\{}", tmp.path().display()));
    for _ in 0..4 {
        long.push("d".repeat(80));
    }
    fs::create_dir_all(&long).unwrap();
    fs::write(long.join("profond.txt"), b"abc").unwrap();
    assert!(long.as_os_str().len() > 300);

    // Passé sans préfixe : la fonction doit le poser seule.
    let sans_prefixe = PathBuf::from(
        long.to_string_lossy()
            .strip_prefix(r"\\?\")
            .unwrap()
            .to_string(),
    );
    let tout = tout_lister(&sans_prefixe, true).unwrap();
    assert_eq!(noms(&tout), vec!["profond.txt"]);
    assert_eq!(tout[0].taille, 3);
    // Et avec le préfixe déjà posé.
    let tout = tout_lister(&long, true).unwrap();
    assert_eq!(noms(&tout), vec!["profond.txt"]);
}

/// a, U+D800 seul, b, « .txt » : un nom qui n'est pas de l'Unicode valide.
fn nom_casse() -> OsString {
    OsString::from_wide(&[0x61, 0xD800, 0x62, 0x2E, 0x74, 0x78, 0x74])
}

#[test]
fn nom_hors_unicode_garde_ses_unites() {
    let tmp = tempfile::tempdir().unwrap();
    fs::File::create(tmp.path().join(nom_casse())).unwrap();
    let entrees = tout_lister(tmp.path(), true).unwrap();
    assert_eq!(entrees.len(), 1);
    assert_eq!(entrees[0].nom, nom_casse());
    assert_eq!(entrees[0].nom_affiche(), "a\u{FFFD}b.txt");
    // Le nom rendu retrouve le fichier : rien n'a été remplacé en route.
    assert!(tmp.path().join(&entrees[0].nom).exists());
}

#[test]
fn erreurs_absent_fichier_acces_refuse() {
    let tmp = tempfile::tempdir().unwrap();
    let absent = tmp.path().join("nexiste-pas");
    assert!(matches!(
        tout_lister(&absent, true),
        Err(ErreurListe::Introuvable)
    ));
    let fichier = tmp.path().join("f.txt");
    fs::write(&fichier, b"").unwrap();
    assert!(matches!(
        tout_lister(&fichier, true),
        Err(ErreurListe::PasUnDossier)
    ));
    assert!(matches!(
        tout_lister(Path::new(r"C:\System Volume Information"), true),
        Err(ErreurListe::AccesRefuse)
    ));
}

#[test]
fn messages_en_francais() {
    assert_eq!(
        ErreurListe::AccesRefuse.to_string(),
        "Accès refusé à ce dossier"
    );
    assert_eq!(
        ErreurListe::Introuvable.to_string(),
        "Ce dossier n'existe plus"
    );
    assert_eq!(
        ErreurListe::PasUnDossier.to_string(),
        "Ce n'est pas un dossier"
    );
    assert_eq!(
        ErreurListe::Autre(5).to_string(),
        "Impossible de lire ce dossier (erreur 5)"
    );
    assert_eq!(
        ErreurListe::Interne.to_string(),
        "Erreur interne de Récif : ce dossier n'a pas pu être lu"
    );
}

#[test]
fn comptage() {
    let tmp = tempfile::tempdir().unwrap();
    assert_eq!(compter_elements(tmp.path(), false).unwrap(), 0);
    fs::write(tmp.path().join("a"), b"").unwrap();
    fs::create_dir(tmp.path().join("d")).unwrap();
    let cache = tmp.path().join("c");
    fs::write(&cache, b"").unwrap();
    ajouter_attributs(&cache, FILE_ATTRIBUTE_HIDDEN);
    assert_eq!(compter_elements(tmp.path(), false).unwrap(), 2);
    assert_eq!(compter_elements(tmp.path(), true).unwrap(), 3);
    assert!(matches!(
        compter_elements(&tmp.path().join("absent"), false),
        Err(ErreurListe::Introuvable)
    ));
}

#[test]
fn lire_une_entree_comme_la_liste() {
    let tmp = tempfile::tempdir().unwrap();
    fs::write(tmp.path().join("a.txt"), b"abc").unwrap();
    fs::create_dir(tmp.path().join("sous")).unwrap();
    let cache = tmp.path().join("cache.txt");
    fs::write(&cache, b"x").unwrap();
    ajouter_attributs(&cache, FILE_ATTRIBUTE_HIDDEN);
    let long = tmp.path().join("b".repeat(120)).join("c".repeat(120));
    fs::create_dir_all(&long).unwrap();

    let a = lire_entree(&tmp.path().join("a.txt"), false)
        .unwrap()
        .expect("a.txt");
    let liste = tout_lister(tmp.path(), false).unwrap();
    assert_eq!(Some(&a), liste.iter().find(|e| e.nom == "a.txt"));
    assert_eq!(a.taille, 3);
    assert!(
        lire_entree(&tmp.path().join("sous"), false)
            .unwrap()
            .is_some_and(|e| e.est_dossier)
    );
    // Caché : seulement avec `voir_caches`, comme dans la liste.
    assert_eq!(lire_entree(&cache, false).unwrap(), None);
    assert!(lire_entree(&cache, true).unwrap().is_some());
    assert_eq!(
        lire_entree(&tmp.path().join("absent"), false).unwrap(),
        None
    );
    // Un chemin de plus de 260 caractères se lit aussi.
    assert!(
        lire_entree(&long, false)
            .unwrap()
            .is_some_and(|e| e.nom == OsString::from("c".repeat(120)))
    );
}

#[test]
fn entrees_ont_dates_et_dossiers() {
    let tmp = tempfile::tempdir().unwrap();
    fs::create_dir(tmp.path().join("sous")).unwrap();
    let tout = tout_lister(tmp.path(), true).unwrap();
    let e = &tout[0];
    assert!(e.est_dossier);
    assert_eq!(e.taille, 0);
    assert!(e.modifie_ms > 1_700_000_000_000);
    assert!(e.modifie.annee >= 2024);
}

#[test]
fn date_locale_coherente() {
    let filetime: u64 = 133_731_000_000_000_000;
    let (ms, local) = date_locale(filetime);
    assert_eq!(ms, (filetime / 10_000) as i64 - 11_644_473_600_000);
    assert_eq!(local.annee, 2024);
    assert!((1..=12).contains(&local.mois));
    assert!((1..=31).contains(&local.jour));
    assert!(local.heure < 24 && local.minute < 60);
    // Décalage réel du fuseau du PC : heure d'hiver ou heure d'été, sans figer l'heure.
    let mut fuseau = TIME_ZONE_INFORMATION::default();
    // SAFETY: `fuseau` est une structure locale valide pour la durée de l'appel.
    unsafe { GetTimeZoneInformation(&mut fuseau) };
    let attendu = |biais: i32| i64::from(-biais).rem_euclid(1440);
    let hiver = attendu(fuseau.Bias + fuseau.StandardBias);
    let ete = attendu(fuseau.Bias + fuseau.DaylightBias);
    let local_minutes = i64::from(local.heure) * 60 + i64::from(local.minute);
    let utc_minutes = ms.rem_euclid(86_400_000) / 60_000;
    let ecart = (local_minutes - utc_minutes).rem_euclid(1440);
    assert!(
        ecart == hiver || ecart == ete,
        "écart {ecart} min, attendu {hiver} ou {ete}"
    );
}

#[test]
fn date_locale_ne_panique_pas_aux_extremes() {
    let _ = date_locale(0);
    let _ = date_locale(u64::MAX);
}

#[test]
fn jonction_cassee_rend_introuvable() {
    let tmp = tempfile::tempdir().unwrap();
    let cible = tmp.path().join("cible");
    let lien = tmp.path().join("lien");
    fs::create_dir(&cible).unwrap();
    let _lien = Jonction::creer(&lien, &cible);
    fs::remove_dir(&cible).unwrap();
    assert!(matches!(
        tout_lister(&lien, true),
        Err(ErreurListe::Introuvable)
    ));
}

#[test]
fn vraie_casse_de_chaque_nom_et_du_disque() {
    let tmp = tempfile::tempdir().unwrap();
    fs::create_dir_all(tmp.path().join("Dossier Mixte").join("Sous")).unwrap();
    let base = vraie_casse(tmp.path()).unwrap();
    let tape = PathBuf::from(base.to_str().unwrap().to_lowercase())
        .join("dossier mixte")
        .join("SOUS");
    assert_eq!(
        vraie_casse(&tape).unwrap(),
        base.join("Dossier Mixte").join("Sous")
    );
    assert_eq!(
        vraie_casse(Path::new(r"c:\windows")).unwrap(),
        PathBuf::from(r"C:\Windows")
    );
    assert_eq!(
        vraie_casse(Path::new(r"c:\")).unwrap(),
        PathBuf::from(r"C:\")
    );
}

#[test]
fn vraie_casse_d_un_nom_court_rend_le_nom_long() {
    // Un dossier au nom long créé ici, et son nom court demandé au volume : le test ne dépend
    // pas de l'écriture du chemin de %TEMP% (PETITR~1 ou non).
    let tmp = tempfile::tempdir().unwrap();
    let long = vraie_casse(tmp.path())
        .unwrap()
        .join("Dossier au nom bien long");
    fs::create_dir(&long).unwrap();
    let Some(court) = nom_court(&long) else {
        eprintln!(
            "{} : pas de noms courts 8.3 sur ce volume, rien à vérifier",
            long.display()
        );
        return;
    };
    assert!(court.to_str().unwrap().contains('~'), "{court:?}");
    assert_eq!(vraie_casse(&court).unwrap(), long);
}

#[test]
fn vraie_casse_refuse_absent_et_jokers() {
    let tmp = tempfile::tempdir().unwrap();
    fs::create_dir(tmp.path().join("Images")).unwrap();
    assert!(vraie_casse(&tmp.path().join("absent")).is_err());
    // « Ima* » trouverait « Images » : un joker n'est jamais un nom.
    assert!(vraie_casse(&tmp.path().join("Ima*")).is_err());
    assert!(vraie_casse(&tmp.path().join("Image?")).is_err());
}

/// Seul « il n'existe pas » dit qu'un élément est parti.
#[test]
fn relire_ne_dit_absent_que_ce_qui_n_existe_pas() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("Été.txt"), "ab").unwrap();
    let Relu::La(entree) = relire(&tmp.path().join("ÉTÉ.TXT")) else {
        panic!("il est là");
    };
    assert_eq!((entree.nom.to_str(), entree.taille), (Some("Été.txt"), 2));
    assert_eq!(relire(&tmp.path().join("absent")), Relu::Absent);
    assert_eq!(relire(&tmp.path().join(r"absent\x.txt")), Relu::Absent);
    // Aucun dossier ne liste un disque entier ; il est là, et rien n'y est caché.
    let racine = tmp.path().ancestors().last().unwrap();
    let Relu::La(entree) = relire(racine) else {
        panic!("il est là");
    };
    assert_eq!(entree.nom, racine.as_os_str());
    assert!(entree.est_dossier && attr::est_montre(entree.attributs, false));
    // Un nom que Windows refuse ne dit rien.
    assert_eq!(relire(&tmp.path().join("a|b")), Relu::Illisible);
    // Un dossier fermé ne dit pas ce qu'il contient.
    let ferme = Path::new(r"C:\System Volume Information\x");
    assert_eq!(relire(ferme), Relu::Refuse);
}
