//! Un partage : ce qu'un fil retenu garde, et les parents que la surveillance y retient.

use std::sync::OnceLock;
use std::sync::atomic::AtomicU32;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::IO::{GetOverlappedResult, OVERLAPPED};

use super::*;
use crate::liste::{lire_entree, lire_entree_a_plat, lister, vraie_casse};
use crate::operations::{Annulation, Avancee, Demande, Options, lancer};
use crate::patience::{Place, abandonnes, dit_muet};
use recif_core::entree::Entree;

const COURT: Duration = Duration::from_millis(10);

fn partage(nom: &str) -> Partage {
    partage_de(Path::new(&format!(r"\\essai-surveillance\{nom}"))).unwrap()
}

/// Les octets que Windows a écrits dans le tampon du fil abandonné.
static ECRITS: OnceLock<AtomicU32> = OnceLock::new();

/// Une annulation sans effet, comme sur un partage muet : seule la lecture finie d'elle-même revient.
unsafe fn sans_annulation(dossier: HANDLE, recouvrement: *mut OVERLAPPED) {
    let mut octets = 0u32;
    // SAFETY: ceux de la lecture en cours, que son propriétaire garde jusqu'au retour.
    unsafe { GetOverlappedResult(dossier, recouvrement, &mut octets, true) }.unwrap();
    ECRITS
        .get_or_init(AtomicU32::default)
        .store(octets, Ordering::SeqCst);
}

#[test]
fn le_tampon_vit_tant_que_windows_peut_y_ecrire() {
    let tmp = tempfile::tempdir().unwrap();
    let p = partage("tampon");
    let reglages = Reglages {
        patience: COURT,
        fin_d_une_lecture: sans_annulation,
        ..SANS_VERROU
    };
    // L'ouverture, elle, a tout son temps : un partage de ce PC ne se borne qu'à l'arrêt.
    let mut surveillant = surveiller_sur(
        None,
        tmp.path(),
        reglages,
        dans_la_corbeille,
        Box::new(|_| {}),
    )
    .unwrap();
    surveillant.partage = Some(p.clone());
    let controle = Arc::downgrade(&surveillant.controle);
    lancer_ailleurs(move || drop(surveillant))
        .recv_timeout(GARDE_FOU)
        .expect("le lâcher rend la main");
    assert_eq!(abandonnes(&p), 1, "le fil retenu compte dans son partage");
    assert!(controle.strong_count() > 0, "il garde ce qu'il tient");
    assert!(ECRITS.get().is_none(), "sa lecture est toujours en cours");
    // Windows y écrit enfin : dans un tampon toujours à lui.
    fs::write(tmp.path().join("f.txt"), b"x").unwrap();
    let limite = std::time::Instant::now() + GARDE_FOU;
    while abandonnes(&p) > 0 || controle.strong_count() > 0 {
        assert!(std::time::Instant::now() < limite, "le fil finit ensuite");
        thread::sleep(Duration::from_millis(1));
    }
    assert!(ECRITS.get().unwrap().load(Ordering::SeqCst) > 0);
}

#[test]
fn un_partage_deja_muet_refuse_la_surveillance() {
    let tmp = tempfile::tempdir().unwrap();
    let p = partage("muet");
    let _places = [Place::d_un_abandon(&p), Place::d_un_abandon(&p)];
    let rappel = Box::new(|_| {});
    let Err(refus) = surveiller_sur(Some(p), tmp.path(), REGLAGES, dans_la_corbeille, rappel)
    else {
        panic!("deux fils y sont déjà retenus");
    };
    assert!(dit_muet(&refus), "{refus}");
}

#[test]
fn un_partage_muet_ne_dit_pas_un_element_absent() {
    let dossier = Path::new(r"\\essai-surveillance\sans-reponse");
    let p = partage_de(dossier).unwrap();
    let _places = [Place::d_un_abandon(&p), Place::d_un_abandon(&p)];
    let seul = lire_entree(&dossier.join("a.txt"), false);
    let a_plat = lire_entree_a_plat(dossier, "a.txt".as_ref(), false);
    for lu in [seul, a_plat] {
        assert!(lu.is_err_and(|e| dit_muet(&e)));
    }
}

/// Une opération de Récif, lancée comme par l'appli, et sa fin.
fn mener_ici(racine: &Path, demande: Demande) -> crate::operations::Bilan {
    let options = Options {
        sans_fenetre: true,
        racine: Some(racine.to_path_buf()),
        ramasse: true,
        ..Options::default()
    };
    let (envoi, fin) = mpsc::channel();
    let rappel = Box::new(move |avancee| {
        if let Avancee::Fin(bilan) = avancee {
            let _ = envoi.send(*bilan);
        }
    });
    lancer(demande, options, Annulation::new(), rappel).unwrap();
    fin.recv_timeout(GARDE_FOU).expect("l'opération finit")
}

#[test]
fn recif_renomme_un_parent_que_sa_surveillance_retenait() {
    let tmp = tempfile::tempdir().unwrap();
    let racine = nom_long(tmp.path());
    let (a, voisin) = (racine.join("a"), racine.join("ab"));
    let b = a.join("b");
    fs::create_dir_all(&b).unwrap();
    fs::create_dir(&voisin).unwrap();
    let (_surveillant, reception) = surveiller_vers_canal_regle(&b, SANS_VERROU);
    let (_a_cote, rien) = surveiller_vers_canal_regle(&voisin, SANS_VERROU);
    let demande = Demande::Renommer {
        chemin: a.clone(),
        nom: "z".to_owned().into(),
    };
    let bilan = mener_ici(&racine, demande);
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    assert!(racine.join("z").join("b").is_dir() && !a.exists());
    // Son dossier n'est plus là : tout est à relire, et elle s'arrête.
    arret_apres_relecture(&reception);
    assert_eq!(
        rien.try_recv(),
        Err(TryRecvError::Empty),
        "le voisin ne lâche rien"
    );
}

#[test]
fn une_operation_refusee_rend_la_surveillance() {
    let tmp = tempfile::tempdir().unwrap();
    let b = tmp.path().join("a").join("b");
    fs::create_dir_all(&b).unwrap();
    let (_surveillant, reception) = surveiller_vers_canal_regle(&b, SANS_VERROU);
    let laches = lacher_sous(&[tmp.path().join("A")]);
    assert!(ouverture_exclusive(&b), "sa poignée est fermée");
    drop(laches);
    assert_eq!(
        lot_suivant(&reception),
        [ARelire],
        "ce qui s'est passé entre-temps"
    );
    fs::write(b.join("f.txt"), b"x").unwrap();
    let lot = lot_suivant(&reception);
    assert!(lot.contains(&Ajoute(s("f.txt"))), "{lot:?}");
    // Le dossier lui-même ne se retient pas, et ce qu'il contient ne le regarde pas.
    drop(lacher_sous(&[b.clone(), b.join("c")]));
    fs::write(b.join("g.txt"), b"x").unwrap();
    let lot = lot_suivant(&reception);
    assert!(!lot.contains(&ARelire), "{lot:?}");
}

/// Le partage d'administration de ce PC : ce que Windows y fait vraiment.
#[test]
#[ignore = "réseau : le partage d'administration de ce PC"]
fn sur_un_vrai_partage() {
    let tmp = tempfile::tempdir().unwrap();
    let local = vraie_casse(tmp.path()).unwrap();
    let en_partage = |chemin: &Path| {
        let texte = chemin.to_str().unwrap();
        PathBuf::from(format!(r"\\localhost\{}$\{}", &texte[..1], &texte[3..]))
    };
    let dossier = local.join("Un Parent").join("Un Dossier Long");
    fs::create_dir_all(&dossier).unwrap();
    for i in 0..200 {
        fs::write(dossier.join(format!("f{i:03}.txt")), b"x").unwrap();
    }
    let distant = en_partage(&dossier);
    assert!(partage_de(&distant).is_some());
    let mut noms = Vec::new();
    lister(&distant, false, 1000, &mut |lot: Vec<Entree>| {
        noms.extend(lot.into_iter().map(|e| e.nom));
        ControlFlow::Continue(())
    })
    .expect("le partage d'administration se lit");
    assert_eq!(noms.len(), 200);

    let (surveillant, reception) = surveiller_vers_canal(&distant);
    println!("chemin réel : {:?}", surveillant.chemin_reel());
    println!("suivi : {:?}", surveillant.suivi_du_chemin());
    println!("parents : {:?}", surveillant.parents_retenus());
    fs::write(distant.join("neuf.txt"), b"x").unwrap();
    let lot = lot_suivant(&reception);
    assert!(lot.contains(&Ajoute(s("neuf.txt"))), "{lot:?}");
    let parent = distant.parent().unwrap().to_path_buf();
    // Un partage refuse toujours le verrou.
    let retenus = surveillant.parents_retenus().expect("le refus est dit");
    assert!(retenus.volume_sans_verrou, "{retenus:?}");
    let autre = parent.with_file_name("Autre");
    fs::rename(&parent, &autre).expect_err("la surveillance retient le parent");
    let laches = lacher_sous(std::slice::from_ref(&parent));
    fs::rename(&parent, &autre).expect("lâchée, le parent se renomme");
    fs::rename(&autre, &parent).unwrap();
    drop(laches);
    assert_eq!(lot_suivant(&reception), [ARelire]);
    drop(surveillant);

    let faux = PathBuf::from(
        distant
            .to_str()
            .unwrap()
            .replace("Un Dossier Long", "un dossier LONG"),
    );
    let court = PathBuf::from(
        distant
            .to_str()
            .unwrap()
            .replace("Un Dossier Long", "UNDOSS~1"),
    );
    for (quoi, chemin) in [("casse fausse", faux), ("nom court", court)] {
        if !chemin.is_dir() {
            println!("{quoi} : ce volume n'en a pas");
            continue;
        }
        let (surveillant, reception) = surveiller_vers_canal(&chemin);
        println!(
            "{quoi} : chemin réel {:?}, vraie casse {:?}",
            surveillant.chemin_reel(),
            vraie_casse(&chemin)
        );
        assert_eq!(surveillant.chemin_reel(), Some(distant.as_path()), "{quoi}");
        fs::write(dossier.join(format!("{quoi}.txt")), b"x").unwrap();
        println!("{quoi} : {:?}", lot_suivant(&reception));
        surveillant.verifier_chemin();
        println!(
            "{quoi}, chemin vérifié : {:?}",
            reception.recv_timeout(Duration::from_secs(1))
        );
    }
}

#[test]
fn deux_operations_sous_le_meme_parent_n_en_rouvrent_la_poignee_qu_a_la_fin() {
    let tmp = tempfile::tempdir().unwrap();
    let b = tmp.path().join("a").join("b");
    fs::create_dir_all(&b).unwrap();
    let (_surveillant, reception) = surveiller_vers_canal_regle(&b, SANS_VERROU);
    let parent = [tmp.path().join("a")];
    let (longue, courte) = (lacher_sous(&parent), lacher_sous(&parent));
    drop(courte);
    // Rouverte, elle ferait tout relire.
    let rien = reception.recv_timeout(Duration::from_millis(500));
    assert_eq!(rien, Err(RecvTimeoutError::Timeout));
    assert!(ouverture_exclusive(&b), "la première opération dure encore");
    drop(longue);
    assert_eq!(lot_suivant(&reception), [ARelire]);
}

#[test]
fn une_surveillance_armee_pendant_une_operation_attend_sa_fin() {
    let tmp = tempfile::tempdir().unwrap();
    let b = tmp.path().join("a").join("b");
    fs::create_dir_all(&b).unwrap();
    let laches = lacher_sous(&[tmp.path().join("a")]);
    let (_surveillant, reception) = surveiller_vers_canal_regle(&b, SANS_VERROU);
    assert!(ouverture_exclusive(&b), "elle ne retient pas le parent");
    drop(laches);
    assert_eq!(lot_suivant(&reception), [ARelire]);
}

/// Un partage refuse toujours le verrou, par le code d'un refus passager.
#[test]
#[ignore = "réseau : le partage d'administration de ce PC"]
fn un_vrai_partage_ne_se_redemande_pas_le_verrou() {
    let tmp = tempfile::tempdir().unwrap();
    let texte = nom_long(tmp.path()).to_str().unwrap().to_owned();
    let distant = PathBuf::from(format!(r"\\localhost\{}$\{}", &texte[..1], &texte[3..]));
    let lecture = Lecture::ouvrir(&distant, FSCTL_REQUEST_OPLOCK, true, REGLAGES).unwrap();
    println!("refus : {:?}", lecture.verrou.as_ref().err());
    assert!(lecture.verrou.is_err() && lecture.relance.is_none());
}
