//! Sur de vrais fichiers temporaires ; un essai écoute les ouvertures et les morceaux lus, et agit entre deux.

use std::cell::{Cell, RefCell};
use std::fs;
use std::io::{Seek, Write};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use tempfile::TempDir;

use super::*;
use crate::essais::{creuser, jonction};

const TOUT: u64 = u64::MAX;
/// Contre un blocage seulement.
const GARDE_FOU: Duration = Duration::from_secs(60);

/// Un jeton, et de quoi le périmer.
fn jeton() -> (Jeton, Arc<AtomicU64>) {
    let courante = Arc::new(AtomicU64::new(1));
    (Jeton::new(Arc::clone(&courante), 1), courante)
}

fn lire(chemin: &Path, jusqu_a: u64) -> Result<Empreinte, PasLu> {
    empreinte(chemin, jusqu_a, &jeton().0)
}

fn comparer(a: &Path, b: &Path, jeton: &Jeton) -> Result<Lus, PasLu> {
    pareils(a, b, false, jeton, &|_| None, &mut |_| {}).map(|(dit, _)| dit)
}

fn dossier_avec(fichiers: &[(&str, &[u8])]) -> (TempDir, Vec<PathBuf>) {
    let dossier = tempfile::tempdir().unwrap();
    let poser = |(nom, contenu): &(&str, &[u8])| {
        let chemin = dossier.path().join(nom);
        fs::write(&chemin, contenu).unwrap();
        chemin
    };
    let chemins = fichiers.iter().map(poser).collect();
    (dossier, chemins)
}

/// L'entrée que la liste donnerait d'un fichier.
fn entree(attributs: u32) -> Entree {
    Entree {
        nom: "a".into(),
        taille: 1,
        attributs,
        ..Entree::default()
    }
}

/// Toute ouverture est une faute.
fn rien_ne_s_ouvre() -> Ecoute {
    ecouter(|evenement| panic!("{evenement:?}"))
}

fn attribuer(chemin: &Path, attributs: u32) {
    crate::attributs::poser(chemin, attributs).unwrap();
}

#[test]
fn l_empreinte_est_celle_du_contenu_lu() {
    let gros = vec![7_u8; MORCEAU * 2 + 5];
    let mut autre_fin = gros.clone();
    *autre_fin.last_mut().unwrap() = 8;
    let (_garde, c) = dossier_avec(&[
        ("abc", b"abc"),
        ("gros", &gros),
        ("autre", &autre_fin),
        ("vide", b""),
    ]);
    let hexa = |chemin: &Path, jusqu_a| {
        let somme = lire(chemin, jusqu_a).unwrap().somme;
        somme.map(|octet| format!("{octet:02x}")).concat()
    };
    // Les valeurs de référence du SHA-256.
    assert_eq!(
        hexa(&c[0], TOUT),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        hexa(&c[3], TOUT),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    // Le début est le même, pas le tout.
    let debut = gros.len() as u64 - 1;
    assert_eq!(hexa(&c[1], debut), hexa(&c[2], debut));
    assert_ne!(hexa(&c[1], TOUT), hexa(&c[2], TOUT));
    let attendu: [u8; 32] = Sha256::digest(&gros).into();
    assert_eq!(lire(&c[1], TOUT).unwrap().somme, attendu);
    let etat = lire(&c[1], TOUT).unwrap().etat;
    assert_eq!((etat.taille, etat.liens), (gros.len() as u64, 1));
    assert_eq!(Ok(etat), super::etat(&c[1]));
}

/// L'avance s'arrête à ce qui est demandé.
#[test]
fn l_avance_dit_chaque_octet_lu() {
    let (_garde, c) = dossier_avec(&[("a", &vec![1; MORCEAU * 2])]);
    let mut pas = Vec::new();
    let voulu = MORCEAU as u64 + 10;
    empreinte_suivie(&c[0], voulu, &jeton().0, &mut |octets| pas.push(octets)).unwrap();
    assert_eq!(pas, [MORCEAU as u64, 10]);
}

#[test]
fn un_fichier_du_nuage_ne_s_ouvre_jamais() {
    let (garde, c) = dossier_avec(&[("a", b"x"), ("b", b"x")]);
    let _ecoute = rien_ne_s_ouvre();
    // La liste le disait déjà : le disque n'est même pas interrogé.
    for nuage in [0x1000, 0x4_0000, 0x40_0000] {
        assert_eq!(
            lisible(
                &entree(nuage),
                Path::new(r"C:\absent"),
                Path::new(r"C:\absent\a")
            ),
            Err(Saut::Nuage)
        );
    }
    // Il y est parti depuis que la liste l'a vu.
    attribuer(&c[0], attr::HORS_LIGNE);
    assert_eq!(
        lisible_si(&mut |_| true, &entree(0), garde.path(), &c[0]),
        Err(Saut::Nuage)
    );
    assert_eq!(etat(&c[0]), Err(Saut::Nuage));
    assert_eq!(lire(&c[0], TOUT), Err(PasLu::Saute(Saut::Nuage)));
    // Pas même l'autre, le premier dit.
    assert_eq!(
        comparer(&c[0], &c[1], &jeton().0),
        Err(PasLu::Saute(Saut::Nuage))
    );
}

/// Le second fichier parti au nuage, le premier s'est ouvert pour ses attributs, mais rien ne s'est lu.
#[test]
fn rien_ne_se_lit_si_l_autre_est_dans_le_nuage() {
    let (_garde, c) = dossier_avec(&[("a", b"x"), ("b", b"x")]);
    attribuer(&c[1], attr::HORS_LIGNE);
    let nuage = c[1].clone();
    let _ecoute = ecouter(move |evenement| match evenement {
        Evenement::Ouverture(chemin) => assert_ne!(chemin, nuage),
        Evenement::Morceau(_) => panic!("lu"),
    });
    assert_eq!(
        comparer(&c[0], &c[1], &jeton().0),
        Err(PasLu::Saute(Saut::Nuage))
    );
}

#[test]
fn un_disque_arrete_ne_se_lit_pas_sans_geste() {
    let (garde, c) = dossier_avec(&[("a", b"x")]);
    let demandes = RefCell::new(Vec::new());
    let repondre = |reponse: bool| {
        lisible_si(
            &mut |chemin| {
                demandes.borrow_mut().push(chemin.to_path_buf());
                reponse
            },
            &entree(0),
            garde.path(),
            &c[0],
        )
    };
    let ecoute = rien_ne_s_ouvre();
    assert_eq!(repondre(false), Err(Saut::DisqueArrete));
    assert_eq!(repondre(true), Ok(()));
    drop(ecoute);
    assert_eq!(*demandes.borrow(), [c[0].clone(), c[0].clone()]);
}

#[test]
fn rien_ne_se_lit_a_travers_un_lien() {
    let (dossier, c) = dossier_avec(&[("a", b"x")]);
    let ailleurs = tempfile::tempdir().unwrap();
    fs::create_dir(ailleurs.path().join("sous")).unwrap();
    fs::write(ailleurs.path().join(r"sous\a"), b"x").unwrap();
    let lien = dossier.path().join("lien");
    jonction(&lien, ailleurs.path());
    let _ecoute = rien_ne_s_ouvre();
    let racine = dossier.path();
    let dedans = lien.join(r"sous\a");
    assert_eq!(sans_lien(racine, &c[0]), Ok(()));
    // Un dossier de sa route est devenu une jonction depuis la liste.
    assert_eq!(sans_lien(racine, &dedans), Err(Saut::Lien));
    assert_eq!(sans_lien(&lien, &dedans), Ok(()), "choisie elle-même");
    assert_eq!(etat(&lien), Err(Saut::Lien));
    assert_eq!(lire(&lien, TOUT), Err(PasLu::Saute(Saut::Lien)));
    // Le geste ne vaut que pour ce que son dossier contient.
    assert_eq!(sans_lien(ailleurs.path(), &c[0]), Err(Saut::Illisible));
    // Sans geste non plus, même quand le disque d'en face tourne.
    let sans_geste =
        |racine: &Path, chemin: &Path| lisible_si(&mut |_| true, &entree(0), racine, chemin);
    assert_eq!(sans_geste(racine, &c[0]), Ok(()));
    assert_eq!(sans_geste(racine, &dedans), Err(Saut::Lien));
    assert_eq!(sans_geste(&lien, &dedans), Ok(()));
}

#[test]
fn ce_qui_n_est_pas_un_fichier_lisible_se_saute() {
    let (dossier, c) = dossier_avec(&[("a", b"x")]);
    let illisible = Err(PasLu::Saute(Saut::Illisible));
    assert_eq!(lire(dossier.path(), TOUT), illisible, "un dossier");
    assert_eq!(lire(&dossier.path().join("absent"), TOUT), illisible);
    // Tenu par un programme qui ne partage rien.
    let _tenu = OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&c[0])
        .unwrap();
    assert_eq!(lire(&c[0], TOUT), illisible);
}

/// Un fichier creux n'occupe que ce qui y a été écrit.
#[test]
fn un_fichier_creux_dit_la_place_qu_il_prend() {
    let (_garde, c) = dossier_avec(&[("creux", b""), ("plein", &vec![1; MORCEAU])]);
    creuser(&c[0], 64 * 1024 * 1024);
    let mut creux = OpenOptions::new().write(true).open(&c[0]).unwrap();
    creux.write_all(&[1; MORCEAU]).unwrap();
    // Windows ne compte la place d'un fichier creux qu'une fois écrite pour de bon.
    creux.sync_all().unwrap();
    drop(creux);
    let etats = [&c[0], &c[1]].map(|chemin| etat(chemin).unwrap());
    assert_eq!(etats[0].taille, 64 * 1024 * 1024);
    assert_eq!(etats.map(|etat| etat.place), [MORCEAU as u64; 2]);
}

/// Un nom à point final, qu'un chemin ordinaire confond avec son voisin sans point.
#[test]
fn un_nom_que_windows_corrige_se_lit_lui_meme() {
    let (dossier, c) = dossier_avec(&[("a", b"x")]);
    let point = dossier.path().join("a.");
    let brut = |chemin: &Path| PathBuf::from(format!(r"\\?\{}", chemin.display()));
    fs::write(brut(&point), b"y").unwrap();
    let lues = [&c[0], &point].map(|chemin| lire(chemin, TOUT).unwrap());
    fs::remove_file(brut(&point)).unwrap();
    assert_ne!(lues[0].somme, lues[1].somme);
    assert_ne!(lues[0].etat.identite, lues[1].etat.identite);
}

/// Fait `geste` au premier morceau lu.
fn au_premier_morceau(geste: impl Fn() + 'static) -> Ecoute {
    let fait = Cell::new(false);
    ecouter(move |evenement| {
        if matches!(evenement, Evenement::Morceau(_)) && !fait.replace(true) {
            geste();
        }
    })
}

// Quand on remet la date de modification, seul ChangeTime trahit la réécriture.
// Attendre sur un témoin du même volume que le disque distingue les deux instants,
// même sur une machine virtuelle. Aucun changement de date imposé au fichier testé.
fn attendre_le_pas_du_disque(chemin: &Path) {
    let avant = etat(chemin).unwrap().change;
    let temoin = tempfile::NamedTempFile::new_in(chemin.parent().unwrap()).unwrap();
    let debut = std::time::Instant::now();
    while etat(temoin.path()).unwrap().change == avant {
        assert!(
            debut.elapsed() < GARDE_FOU,
            "l’horloge du disque reste immobile"
        );
        std::thread::sleep(Duration::from_millis(1));
        fs::write(temoin.path(), b"x").unwrap();
    }
}

#[test]
fn un_fichier_qui_change_pendant_la_lecture_n_a_pas_d_empreinte() {
    let contenu = vec![1_u8; MORCEAU * 3];
    type Geste = fn(&Path);
    let gestes: [(&str, Geste); 5] = [
        ("il grandit", |a| {
            let mut fichier = OpenOptions::new().append(true).open(a).unwrap();
            fichier.write_all(b"x").unwrap();
        }),
        ("il raccourcit", |a| {
            let fichier = OpenOptions::new().write(true).open(a).unwrap();
            fichier.set_len(MORCEAU as u64 + 1).unwrap();
        }),
        ("même taille, et sa date remise", |a| {
            attendre_le_pas_du_disque(a);
            let mut fichier = OpenOptions::new().write(true).open(a).unwrap();
            let date = fichier.metadata().unwrap().modified().unwrap();
            fichier.write_all(b"x").unwrap();
            fichier.set_modified(date).unwrap();
        }),
        ("un autre prend sa place", |a| {
            let autre = a.with_extension("tmp");
            fs::copy(a, &autre).unwrap();
            fs::rename(&autre, a).unwrap();
        }),
        ("il disparaît", |a| fs::remove_file(a).unwrap()),
    ];
    for (quoi, geste) in gestes {
        for debut in [TOUT, 10] {
            let (_garde, c) = dossier_avec(&[("a", &contenu)]);
            let a = c[0].clone();
            let ecoute = au_premier_morceau(move || geste(&a));
            assert_eq!(lire(&c[0], debut), Err(PasLu::Change), "{quoi}");
            drop(ecoute);
            let (_garde, c) = dossier_avec(&[("a", &contenu), ("b", &contenu)]);
            let b = c[1].clone();
            let _ecoute = au_premier_morceau(move || geste(&b));
            assert_eq!(
                comparer(&c[0], &c[1], &jeton().0),
                Err(PasLu::Change),
                "{quoi}"
            );
        }
    }
}

/// Un programme écrit sans avoir encore fermé le fichier.
#[test]
fn une_ecriture_pas_encore_fermee_se_voit() {
    let (_garde, c) = dossier_avec(&[("a", &vec![1; MORCEAU * 2])]);
    let mut ecrivain = OpenOptions::new().write(true).open(&c[0]).unwrap();
    assert!(lire(&c[0], TOUT).is_ok(), "ouvert ailleurs, il se lit");
    let _ecoute = au_premier_morceau({
        let ecrivain = RefCell::new(ecrivain.try_clone().unwrap());
        move || ecrivain.borrow_mut().write_all(b"x").unwrap()
    });
    assert_eq!(lire(&c[0], TOUT), Err(PasLu::Change));
    ecrivain.rewind().unwrap();
}

#[test]
fn l_arret_se_fait_au_morceau_suivant() {
    let (_garde, c) = dossier_avec(&[("a", &vec![1; MORCEAU * 8]), ("b", &vec![1; MORCEAU * 8])]);
    let lire_et_arreter = |lire: &dyn Fn(&Jeton) -> Option<PasLu>| {
        let (jeton, courante) = jeton();
        let morceaux = Rc::new(Cell::new(0));
        let vus = Rc::clone(&morceaux);
        let _ecoute = ecouter(move |evenement| {
            if matches!(evenement, Evenement::Morceau(_)) {
                vus.set(vus.get() + 1);
                courante.store(2, Ordering::Release);
            }
        });
        assert_eq!(lire(&jeton), Some(PasLu::Arrete));
        morceaux.get()
    };
    assert_eq!(
        lire_et_arreter(&|jeton| empreinte(&c[0], TOUT, jeton).err()),
        1
    );
    assert_eq!(
        lire_et_arreter(&|jeton| comparer(&c[0], &c[1], jeton).err()),
        1
    );
}

#[test]
fn deux_fichiers_pareils_ou_non() {
    let gros = vec![3_u8; MORCEAU * 2 + 1];
    let mut fin = gros.clone();
    *fin.last_mut().unwrap() = 4;
    let (dossier, c) = dossier_avec(&[
        ("a", &gros),
        ("b", &gros),
        ("fin", &fin),
        ("court", b"x"),
        ("vide", b""),
        ("vide2", b""),
    ]);
    let dit = |a: usize, b: usize| comparer(&c[a], &c[b], &jeton().0);
    assert_eq!(dit(0, 1), Ok(Lus::Pareils(Source::Windows)));
    assert_eq!(dit(0, 2), Ok(Lus::Differents));
    assert_eq!(dit(4, 5), Ok(Lus::Pareils(Source::Windows)));
    // Rien à lire pour le dire : pas la même taille, ou le même fichier.
    let lien = dossier.path().join("lien");
    fs::hard_link(&c[0], &lien).unwrap();
    let _ecoute = ecouter(|evenement| assert!(!matches!(evenement, Evenement::Morceau(_))));
    assert_eq!(dit(0, 3), Ok(Lus::Differents));
    assert_eq!(comparer(&c[0], &lien, &jeton().0), Ok(Lus::Meme));
}

fn comparer_du_disque(a: &Path, b: &Path) -> Lus {
    let mut lus = 0;
    let dit = pareils(a, b, true, &jeton().0, &|_| None, &mut |octets| {
        lus += octets
    });
    let (dit, [etat, _]) = dit.unwrap();
    assert!(lus <= etat.taille, "{lus} octets");
    if matches!(dit, Lus::Pareils(_)) {
        assert_eq!(lus, etat.taille);
    }
    dit
}

/// Du disque même, tout se lit par secteurs entiers : chaque taille autour d'un secteur et d'un morceau.
#[test]
fn du_disque_chaque_taille_se_compare_jusqu_au_dernier_octet() {
    let secteurs = [512, 4096].into_iter().flat_map(|s| [s - 1, s, s + 1]);
    let morceaux = [1, 3].map(|n| n * MORCEAU_DU_DISQUE);
    let morceaux = morceaux.into_iter().flat_map(|m| [m - 1, m, m + 1]);
    for taille in [0, 1].into_iter().chain(secteurs).chain(morceaux) {
        let contenu: Vec<u8> = (0..taille).map(|i| (i % 251) as u8).collect();
        let mut autre = contenu.clone();
        if let Some(dernier) = autre.last_mut() {
            *dernier ^= 1;
        }
        let (_garde, c) = dossier_avec(&[("a", &contenu), ("b", &contenu), ("autre", &autre)]);
        let dit = comparer_du_disque(&c[0], &c[1]);
        assert!(matches!(dit, Lus::Pareils(_)), "{taille} : {dit:?}");
        // NTFS garde un tout petit fichier avec son nom, en mémoire.
        if taille == 0 || taille >= 4095 {
            assert_eq!(dit, Lus::Pareils(Source::Disque), "{taille}");
        }
        if taille > 0 {
            assert_eq!(
                comparer_du_disque(&c[0], &c[2]),
                Lus::Differents,
                "{taille}"
            );
        }
    }
}

/// Ce que Windows a pu rendre de sa mémoire ne se dit pas lu sur le disque.
#[test]
fn ce_qui_ne_vient_pas_du_disque_ne_se_dit_pas_en_venir() {
    let gros = [7; 10_000];
    let (dossier, c) = dossier_avec(&[
        ("a", &gros),
        ("b", &gros),
        ("petit", b"abc"),
        ("petit2", b"abc"),
    ]);
    let windows = Lus::Pareils(Source::Windows);
    assert_eq!(
        comparer_du_disque(&c[2], &c[3]),
        windows,
        "dans la table des fichiers"
    );
    fs::write(dossier.path().join("creux"), b"").unwrap();
    creuser(&dossier.path().join("creux"), 1 << 20);
    fs::write(dossier.path().join("plein"), vec![0; 1 << 20]).unwrap();
    let [creux, plein] = ["creux", "plein"].map(|nom| dossier.path().join(nom));
    assert_eq!(comparer_du_disque(&creux, &plein), windows, "creux");
    let local = crate::liste::vraie_casse(&c[1]).unwrap();
    let texte = local.to_str().unwrap();
    let partage = PathBuf::from(format!(r"\\localhost\{}$\{}", &texte[..1], &texte[3..]));
    if fs::metadata(&partage).is_err() {
        eprintln!("pas de partage d'administration ici, rien à vérifier");
        return;
    }
    assert_eq!(comparer_du_disque(&c[0], &partage), windows, "partage");
}

/// Un volume qui refuse la lecture directe : le fichier se lit quand même, d'où il en était, et ne se dit pas lu sur le
/// disque.
#[test]
fn un_refus_fait_lire_comme_d_ordinaire() {
    let contenu: Vec<u8> = (0..10_001).map(|i| (i % 251) as u8).collect();
    let (_garde, c) = dossier_avec(&[("a", &contenu)]);
    let mut lecture = Lecture::ouvrir(&c[0], true).unwrap();
    assert!(lecture.du_disque());
    let mut morceau = Tampon::pour(contenu.len() as u64, &[&lecture]);
    lecture.lire(&mut morceau, 4096, &jeton().0).unwrap();
    assert_eq!(&morceau.octets()[..4096], &contenu[..4096]);
    // Une demande que Windows refuse : pas un nombre entier de secteurs.
    lecture.secteur = Some(1);
    lecture.lire(&mut morceau, 5905, &jeton().0).unwrap();
    assert_eq!(&morceau.octets()[..5905], &contenu[4096..]);
    assert!(!lecture.du_disque());
}

/// Grandi ou raccourci depuis son ouverture, il a changé.
#[test]
fn du_disque_un_fichier_qui_change_de_taille_se_voit() {
    for taille in [9_000, 11_000] {
        let (_garde, c) = dossier_avec(&[("a", &[7; 10_000])]);
        let mut lecture = Lecture::ouvrir(&c[0], true).unwrap();
        fs::write(&c[0], vec![7; taille]).unwrap();
        let mut morceau = Tampon::pour(10_000, &[&lecture]);
        assert_eq!(
            lecture.lire(&mut morceau, 10_000, &jeton().0),
            Err(PasLu::Change)
        );
    }
}

/// Deux fichiers lus pareils ne se relisent pas tant qu'aucun n'a changé ; chaque morceau lu se compte une fois.
#[test]
fn ce_qui_a_ete_lu_pareil_ne_se_relit_pas() {
    let gros = vec![3_u8; MORCEAU + 1];
    let (_garde, c) = dossier_avec(&[("a", &gros), ("b", &gros)]);
    let lire = |connus: &Option<[Etat; 2]>| {
        let mut lus = 0;
        let deja = |etats: &[Etat; 2]| (connus.as_ref() == Some(etats)).then_some(Source::Windows);
        let rendu = pareils(&c[0], &c[1], false, &jeton().0, &deja, &mut |octets| {
            lus += octets
        });
        (rendu.unwrap(), lus)
    };
    let ((dit, etats), lus) = lire(&None);
    assert_eq!(
        (dit, lus),
        (Lus::Pareils(Source::Windows), gros.len() as u64)
    );
    assert_eq!(
        lire(&Some(etats)),
        ((Lus::Pareils(Source::Windows), etats), 0)
    );
    // Écrit par-dessus, sa date remise : son dernier changement le dit.
    attendre_le_pas_du_disque(&c[1]);
    let date = fs::metadata(&c[1]).unwrap().modified().unwrap();
    fs::write(&c[1], &gros).unwrap();
    let b = File::options().write(true).open(&c[1]).unwrap();
    b.set_modified(date).unwrap();
    drop(b);
    assert_eq!(lire(&Some(etats)).1, gros.len() as u64);
}

/// Rend la réponse d'une lecture de `b`, qui ne doit rien lire, menée pendant qu'une lecture de `a` tient le disque ;
/// `pendant` se fait une fois `b` en train de s'ouvrir. Le tour de `a` se rend ensuite, ou seulement après la réponse.
fn pendant_une_autre_lecture(
    a: &Path,
    b: &Path,
    jeton: &Jeton,
    pendant: impl FnOnce(),
    rendre_le_tour_d_abord: bool,
) -> Result<Empreinte, PasLu> {
    let (dire, entendre) = mpsc::channel();
    let (rendre, attendre) = mpsc::channel::<()>();
    std::thread::scope(|fils| {
        fils.spawn(move || {
            let _ecoute = au_premier_morceau(move || {
                dire.send(()).unwrap();
                attendre.recv_timeout(GARDE_FOU).unwrap();
            });
            assert!(lire(a, TOUT).is_ok());
        });
        entendre.recv_timeout(GARDE_FOU).unwrap();
        let (ouvert, s_est_ouvert) = mpsc::channel();
        let seconde = fils.spawn(move || {
            let _ecoute = ecouter(move |evenement| match evenement {
                Evenement::Ouverture(_) => ouvert.send(()).unwrap(),
                Evenement::Morceau(_) => panic!("lu"),
            });
            empreinte(b, TOUT, jeton)
        });
        s_est_ouvert.recv_timeout(GARDE_FOU).unwrap();
        pendant();
        if rendre_le_tour_d_abord {
            rendre.send(()).unwrap();
            return seconde.join().unwrap();
        }
        let reponse = seconde.join().unwrap();
        rendre.send(()).unwrap();
        reponse
    })
}

/// Une lecture tient le disque : l'autre attend, et s'arrête sans attendre son tour.
#[test]
fn une_seule_lecture_a_la_fois_par_disque() {
    let (_garde, c) = dossier_avec(&[("a", b"x"), ("b", b"x")]);
    let (jeton, courante) = jeton();
    let arreter = || courante.store(2, Ordering::Release);
    let reponse = pendant_une_autre_lecture(&c[0], &c[1], &jeton, arreter, false);
    assert_eq!(reponse, Err(PasLu::Arrete));
    // Le tour est rendu.
    assert!(lire(&c[1], TOUT).is_ok());
}

/// Une grosse lecture rend le tour, une petite passe et fait `geste` pendant qu'elle lit, puis la grosse finit. Rend
/// combien de morceaux celle-ci a lus depuis, et sa réponse.
fn pendant_un_tres_gros_fichier(geste: fn(&Path)) -> (usize, Result<Empreinte, PasLu>) {
    let (dossier, c) = dossier_avec(&[("petit", b"x")]);
    let (petit, gros) = (&c[0], dossier.path().join("gros"));
    // 64 Mio jamais écrits : rien ne se lit vraiment sur le disque.
    fs::File::create(&gros)
        .unwrap()
        .set_len(256 * MORCEAU as u64)
        .unwrap();
    let (dire, entendre) = mpsc::channel();
    let (ouvert, s_est_ouvert) = mpsc::channel();
    let petit_lu = Arc::new(AtomicU64::new(0));
    std::thread::scope(|fils| {
        let lu = Arc::clone(&petit_lu);
        let grosse = fils.spawn(|| {
            let commence = Cell::new(false);
            let depuis = Rc::new(Cell::new(0));
            let lus = Rc::clone(&depuis);
            let _ecoute = ecouter(move |evenement| {
                if !matches!(evenement, Evenement::Morceau(_)) {
                    return;
                }
                if !commence.replace(true) {
                    dire.send(()).unwrap();
                    s_est_ouvert.recv_timeout(GARDE_FOU).unwrap();
                }
                if lu.load(Ordering::Acquire) == 1 {
                    lus.set(lus.get() + 1);
                } else {
                    // Le temps que l'autre se mette à attendre.
                    std::thread::sleep(Duration::from_millis(20));
                }
            });
            let reponse = lire(&gros, TOUT);
            (depuis.get(), reponse)
        });
        entendre.recv_timeout(GARDE_FOU).unwrap();
        let gros = gros.clone();
        let _ecoute = ecouter(move |evenement| match evenement {
            Evenement::Ouverture(_) => ouvert.send(()).unwrap(),
            Evenement::Morceau(_) => geste(&gros),
        });
        assert!(lire(petit, TOUT).is_ok());
        petit_lu.store(1, Ordering::Release);
        grosse.join().unwrap()
    })
}

#[test]
fn un_tres_gros_fichier_laisse_passer_les_autres() {
    let (depuis, reponse) = pendant_un_tres_gros_fichier(|_| {});
    assert!(
        depuis > 0,
        "la petite lecture a attendu la fin de la grosse"
    );
    // Coupée, la lecture est restée entière.
    let attendu: [u8; 32] = Sha256::digest(vec![0; 256 * MORCEAU]).into();
    assert_eq!(reponse.unwrap().somme, attendu);
}

/// Vu dès que son tour revient, et non au bout de ce qui reste à lire.
#[test]
fn change_pendant_que_l_autre_lit_il_ne_se_lit_plus() {
    let (depuis, reponse) = pendant_un_tres_gros_fichier(|gros| {
        let mut gros = OpenOptions::new().write(true).open(gros).unwrap();
        gros.write_all(b"x").unwrap();
    });
    assert_eq!((depuis, reponse), (0, Err(PasLu::Change)));
}

#[test]
fn parti_au_nuage_en_attendant_son_tour_il_ne_se_lit_pas() {
    let (_garde, c) = dossier_avec(&[("a", b"x"), ("b", b"x")]);
    let partir = || {
        attribuer(&c[1], attr::HORS_LIGNE);
    };
    let reponse = pendant_une_autre_lecture(&c[0], &c[1], &jeton().0, partir, true);
    assert!(
        matches!(reponse, Err(PasLu::Change | PasLu::Saute(Saut::Nuage))),
        "{reponse:?}"
    );
}

#[test]
fn en_fond_se_rend() {
    use windows::Win32::System::Threading::{GetCurrentThread, GetThreadPriority};
    // SAFETY: la pseudo-poignée du fil courant est toujours valable.
    let priorite = || unsafe { GetThreadPriority(GetCurrentThread()) };
    let avant = priorite();
    let garde = en_fond();
    let dedans = priorite();
    drop(en_fond());
    assert_eq!(priorite(), dedans, "une seconde garde ne la rend pas");
    drop(garde);
    assert!(dedans < avant, "{dedans} et {avant}");
    assert_eq!(priorite(), avant);
}
