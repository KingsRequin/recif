//! Des recherches entières, sur de vrais dossiers temporaires et sur le fil de l'essai, qui écoute chaque ouverture.

mod mesures;
mod relecture;

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use essais_par_regles::prelude::*;
use recif_core::entree::attr;
use recif_sys::contenu::{Ecoute, Etat, Evenement, ecouter};
use recif_sys::essais::jonction;
use tempfile::TempDir;

use super::*;

const D: usize = DEBUT as usize;
/// Où sont les dossiers des essais : `%TEMP%` est dans `AppData`, un dossier technique.
const REEL: &str = r"D:\essai";

fn demande(dossier: &Path) -> (DemandeDeDoublons, Arc<AtomicU64>) {
    let courante = Arc::new(AtomicU64::new(1));
    let demande = DemandeDeDoublons {
        dossier: dossier.to_path_buf(),
        voir_caches: false,
        jeton: Jeton::new(Arc::clone(&courante), 1),
    };
    (demande, courante)
}

/// Tout ce que dit la recherche de `demande`.
fn messages(demande: &DemandeDeDoublons, memoire: usize) -> Vec<DesDoublons> {
    let dits = RefCell::new(Vec::new());
    mener(demande, Path::new(REEL), memoire, &|dit| {
        dits.borrow_mut().push(dit)
    });
    dits.into_inner()
}

/// Les groupes trouvés, et le bilan.
fn trouver_avec(demande: &DemandeDeDoublons, memoire: usize) -> (Vec<Groupe>, Bilan) {
    let mut dits = messages(demande, memoire);
    let Some(DesDoublons::Fin(Ok(bilan))) = dits.pop() else {
        panic!("pas de fin : {dits:?}");
    };
    let groupes = dits.into_iter().filter_map(|dit| match dit {
        DesDoublons::Trouves(groupes) => Some(groupes),
        _ => None,
    });
    (groupes.flatten().collect(), bilan)
}

fn trouver(dossier: &Path) -> (Vec<Groupe>, Bilan) {
    trouver_avec(&demande(dossier).0, MEMOIRE)
}

/// Les noms de chaque fichier de chaque groupe, « = » entre les noms d'un même fichier.
fn noms(dossier: &Path, groupes: &[Groupe]) -> Vec<Vec<String>> {
    let nom = |chemin: &PathBuf| chemin.strip_prefix(dossier).unwrap().display().to_string();
    let groupe = |groupe: &Groupe| {
        let un = |e: &recif_core::doublons::Exemplaire| {
            e.chemins.iter().map(nom).collect::<Vec<_>>().join("=")
        };
        groupe.exemplaires().iter().map(un).collect()
    };
    groupes.iter().map(groupe).collect()
}

fn remplir(fichiers: &[(&str, &[u8])]) -> TempDir {
    let dossier = tempfile::tempdir().unwrap();
    for (nom, contenu) in fichiers {
        ecrire(&dossier.path().join(nom), contenu);
    }
    dossier
}

fn ecrire(chemin: &Path, contenu: &[u8]) {
    fs::create_dir_all(chemin.parent().unwrap()).unwrap();
    fs::write(chemin, contenu).unwrap();
}

/// `taille` octets, dont celui de `place` est différent.
fn contenu(taille: usize, place: Option<usize>) -> Vec<u8> {
    let mut contenu = vec![1; taille];
    if let Some(place) = place {
        contenu[place] = 2;
    }
    contenu
}

fn cacher(chemin: &Path, attributs: u32) {
    recif_sys::attributs::poser(chemin, attributs).unwrap();
}

#[test]
fn des_copies_se_groupent_ou_qu_elles_soient() {
    let gros = contenu(D * 5, None);
    let tmp = remplir(&[
        ("petit.txt", b"abc"),
        (r"a\copie renommée.dat", b"abc"),
        (r"a\b\gros.bin", &gros),
        ("gros.bin", &gros),
        ("seul", b"abcd"),
        ("vide", b""),
        ("vide 2", b""),
    ]);
    let (groupes, bilan) = trouver(tmp.path());
    // Le plus gros gain d'abord.
    assert_eq!(
        noms(tmp.path(), &groupes),
        [
            ["gros.bin", r"a\b\gros.bin"],
            ["petit.txt", r"a\copie renommée.dat"]
        ]
    );
    assert_eq!(
        [groupes[0].taille(), groupes[1].taille()],
        [D as u64 * 5, 3]
    );
    let exemplaire = &groupes[0].exemplaires()[0];
    let lu = contenu::etat(&exemplaire.chemins[0]).unwrap();
    assert_eq!(
        (
            Some(exemplaire.identite),
            exemplaire.liens,
            exemplaire.modifie,
            exemplaire.change
        ),
        (lu.identite, 1, lu.modifie, lu.change)
    );
    assert!(exemplaire.date.annee >= 2026);
    assert_eq!(
        (bilan.fichiers, bilan.sautes, bilan.incomplet),
        (7, Sautes::default(), false)
    );
}

#[test]
fn meme_taille_meme_debut_contenu_different() {
    let taille = D + 1;
    let fin = contenu(taille, Some(D));
    let tmp = remplir(&[
        ("a", &contenu(taille, None)),
        ("fin", &fin),
        ("debut", &contenu(taille, Some(0))),
    ]);
    assert_eq!(trouver(tmp.path()).0, []);
    // Une vraie copie de l'un ne ramène pas l'autre.
    ecrire(&tmp.path().join("fin 2"), &fin);
    let (groupes, _) = trouver(tmp.path());
    assert_eq!(noms(tmp.path(), &groupes), [["fin", "fin 2"]]);
}

#[test]
fn un_lien_physique_n_est_pas_un_doublon() {
    let tmp = remplir(&[("a", b"abc"), (r"sous\z", b"")]);
    let dans = |nom: &str| tmp.path().join(nom);
    fs::hard_link(dans("a"), dans("b")).unwrap();
    // Un seul fichier : rien à comparer, donc rien à lire.
    let ecoute = ecouter(|evenement| assert!(!matches!(evenement, Evenement::Morceau(_))));
    assert_eq!(trouver(tmp.path()).0, []);
    drop(ecoute);
    // Une vraie copie : les deux noms du premier restent ensemble.
    ecrire(&dans(r"sous\copie"), b"abc");
    let (groupes, _) = trouver(tmp.path());
    assert_eq!(noms(tmp.path(), &groupes), [["a=b", r"sous\copie"]]);
    assert_eq!(groupes[0].gain(), 3);
    // Un autre nom hors du dossier de la recherche : le jeter ne rendrait rien.
    fs::hard_link(dans(r"sous\copie"), dans("ailleurs")).unwrap();
    let (groupes, _) = trouver(&dans("sous"));
    assert_eq!(groupes, []);
    ecrire(&dans(r"sous\copie 2"), b"abc");
    let (groupes, _) = trouver(&dans("sous"));
    assert_eq!(groupes[0].exemplaires()[0].liens, 2);
}

#[test]
fn un_fichier_du_nuage_ne_s_ouvre_jamais() {
    let tmp = remplir(&[("a", b"abc"), ("b", b"abc"), ("c", b"abc")]);
    for nom in ["a", "b"] {
        cacher(&tmp.path().join(nom), attr::HORS_LIGNE);
    }
    let _ecoute = ecouter(|evenement| panic!("{evenement:?}"));
    let (groupes, bilan) = trouver(tmp.path());
    assert_eq!(groupes, []);
    assert_eq!(
        bilan.sautes,
        Sautes {
            nuage: 2,
            ..Sautes::default()
        }
    );
}

/// Le parcours l'a vu sur le disque ; il part pendant que les autres se lisent.
#[test]
fn un_fichier_parti_au_nuage_depuis_le_parcours_ne_se_lit_pas() {
    let tmp = remplir(&[("a", b"abc"), ("b", b"abc"), ("c", b"abc")]);
    let c = tmp.path().join("c");
    let parti = Cell::new(false);
    let _ecoute = ecouter(move |evenement| match evenement {
        Evenement::Morceau(chemin) => {
            assert_ne!(chemin, c, "lu");
            if !parti.replace(true) {
                cacher(&c, attr::HORS_LIGNE);
            }
        }
        Evenement::Ouverture(chemin) => assert!(chemin != c || !parti.get(), "ouvert"),
    });
    let (groupes, bilan) = trouver(tmp.path());
    assert_eq!(noms(tmp.path(), &groupes), [["a", "b"]]);
    assert_eq!(
        bilan.sautes,
        Sautes {
            nuage: 1,
            ..Sautes::default()
        }
    );
}

#[test]
fn une_jonction_en_boucle_se_termine() {
    let tmp = remplir(&[(r"a\x", b"abc")]);
    let ailleurs = remplir(&[("x", b"abc")]);
    jonction(&tmp.path().join(r"a\boucle"), tmp.path());
    jonction(&tmp.path().join("ailleurs"), ailleurs.path());
    let (groupes, bilan) = trouver(tmp.path());
    assert_eq!((groupes, bilan.fichiers), (vec![], 1));
    // Choisie elle-même, une jonction s'ouvre.
    ecrire(&ailleurs.path().join("y"), b"abc");
    let (groupes, _) = trouver(&tmp.path().join("ailleurs"));
    assert_eq!(noms(&tmp.path().join("ailleurs"), &groupes), [["x", "y"]]);
}

/// Un dossier du parcours devient une jonction avant les lectures : l'autre disque ne se touche pas.
#[test]
fn un_dossier_devenu_jonction_ne_se_suit_pas() {
    let tmp = remplir(&[("a", b"abc"), (r"z\b", b"abc")]);
    let ailleurs = remplir(&[("b", b"abc")]);
    let (z, cible) = (tmp.path().join("z"), ailleurs.path().to_path_buf());
    let b = z.join("b");
    // Avant que ses fichiers soient regardés, puis entre ce regard et leur lecture.
    for a_la_lecture in [false, true] {
        let (z, b, cible) = (z.clone(), b.clone(), cible.clone());
        let avant = z.with_extension("avant");
        let remettre = (avant.clone(), z.clone());
        let fait = Cell::new(false);
        let ecoute = ecouter(move |evenement| {
            let (Evenement::Ouverture(chemin) | Evenement::Morceau(chemin)) = evenement;
            assert!(chemin != b || !fait.get(), "ouvert à travers la jonction");
            let moment = matches!(evenement, Evenement::Morceau(_)) == a_la_lecture;
            if moment && !fait.replace(true) {
                fs::rename(&z, &avant).unwrap();
                jonction(&z, &cible);
            }
        });
        let (groupes, bilan) = trouver(tmp.path());
        assert_eq!((groupes, bilan.sautes.changes), (vec![], 1));
        drop(ecoute);
        fs::remove_dir(&remettre.1).unwrap();
        fs::rename(&remettre.0, &remettre.1).unwrap();
    }
}

#[test]
fn les_dossiers_techniques_et_ce_qui_est_cache_se_comptent() {
    let tmp = remplir(&[
        ("a", b"abc"),
        (r"node_modules\a", b"abc"),
        (r"b\AppData\a", b"abc"),
        (r"$Recycle.Bin\a", b"abc"),
        ("caché", b"abc"),
        (r"dossier caché\a", b"abc"),
    ]);
    for nom in ["caché", "dossier caché"] {
        cacher(&tmp.path().join(nom), attr::CACHE);
    }
    // Comme Windows le fait : caché et système.
    let corbeille = tmp.path().join("$Recycle.Bin");
    cacher(&corbeille, attr::CACHE | attr::SYSTEME);
    let (groupes, bilan) = trouver(tmp.path());
    assert_eq!(groupes, []);
    let sautes = Sautes {
        dossiers_techniques: 2,
        proteges: 1,
        caches: 2,
        ..Sautes::default()
    };
    assert_eq!(bilan.sautes, sautes);
    // Montrés dans la liste, ceux qui sont cachés se cherchent.
    let (mut avec, _) = demande(tmp.path());
    avec.voir_caches = true;
    let (groupes, bilan) = trouver_avec(&avec, MEMOIRE);
    assert_eq!(
        noms(tmp.path(), &groupes),
        [["a", "caché", r"dossier caché\a"]]
    );
    assert_eq!(
        bilan.sautes,
        Sautes {
            caches: 0,
            ..sautes
        }
    );
    // Un dossier technique choisi lui-même se cherche, avec tout ce qu'il contient.
    let fin = RefCell::new(None);
    mener(
        &demande(tmp.path()).0,
        Path::new(r"D:\projet\target"),
        MEMOIRE,
        &|dit| {
            *fin.borrow_mut() = Some(dit);
        },
    );
    let Some(DesDoublons::Fin(Ok(bilan))) = fin.take() else {
        panic!("pas de fin");
    };
    assert_eq!((bilan.sautes.dossiers_techniques, bilan.fichiers), (0, 4));
    // `$Recycle.Bin`, lui, jamais, même s'il a perdu ses attributs.
    cacher(&corbeille, attr::DOSSIER);
    let bilan = trouver(tmp.path()).1;
    assert_eq!(bilan.sautes.dossiers_techniques, 3);
}

/// Sans `\\?\`, « a. » mène à « a », un autre fichier : jeter le premier jetterait le second.
#[test]
fn aucun_chemin_rendu_ne_mene_a_un_autre_fichier() {
    let tmp = remplir(&[("a", b"unique"), (r"d\x", b"autres"), ("b", b"copies")]);
    let brut = |nom: &str| PathBuf::from(format!(r"\\?\{}", tmp.path().join(nom).display()));
    let corriges = ["a.", "a ", r"d.\x", r"d \x"];
    for dossier in ["d.", "d "] {
        fs::create_dir(brut(dossier)).unwrap();
    }
    for nom in corriges {
        fs::write(brut(nom), b"copies").unwrap();
    }
    let (seul, seul_bilan) = trouver(tmp.path());
    // Un doublon au nom ordinaire, lui, se trouve.
    ecrire(&tmp.path().join("c"), b"copies");
    let (avec, _) = trouver(tmp.path());
    // Le ménage du dossier temporaire ne sait pas nommer ceux-là.
    for nom in corriges {
        fs::remove_file(brut(nom)).unwrap();
    }
    for dossier in ["d.", "d "] {
        fs::remove_dir(brut(dossier)).unwrap();
    }
    assert_eq!(noms(tmp.path(), &seul), Vec::<Vec<String>>::new());
    assert_eq!(
        seul_bilan.sautes,
        Sautes {
            corriges: 4,
            ..Sautes::default()
        }
    );
    assert_eq!(noms(tmp.path(), &avec), [["b", "c"]]);
}

/// Ce que prend un parcours, réserves de Rust et de Windows comprises, tient dans ce qui en est compté.
#[test]
fn la_table_des_tailles_compte_dans_la_memoire() {
    // Juste après une puissance de deux, les listes viennent de doubler leur réserve.
    let nombre = 2 * (512 + 1);
    let nom = |rang: usize| std::ffi::OsString::from(rang.to_string()).into_boxed_os_str();
    let mut candidats = Vec::new();
    for rang in 0..nombre {
        candidats.push(Candidat {
            nom: nom(rang),
            taille: rang as u64 / 2,
        });
    }
    let compte: usize = candidats.iter().map(|c| releve::cout(&c.nom)).sum();
    let noms: usize = candidats.iter().map(|c| c.nom.len() + 16).sum();
    let liste = candidats.capacity() * size_of::<Candidat>();
    let tailles = par_taille(&mut candidats);
    assert_eq!(tailles.len(), nombre / 2);
    let table = tailles.capacity() * size_of::<&[Candidat]>();
    assert!(
        noms + liste + table <= compte,
        "{noms} + {liste} + {table} > {compte}"
    );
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

#[test]
fn un_fichier_qui_change_n_est_le_doublon_de_personne() {
    // Il change après la lecture de son début, avant celle du tout ; puis juste avant sa seule lecture.
    for taille in [D * 2, 10] {
        let pareil = contenu(taille, None);
        let tmp = remplir(&[("a", &pareil), ("b", &pareil), ("c", &pareil)]);
        let c = tmp.path().join("c");
        // Sur une machine virtuelle, création et réécriture peuvent avoir exactement la même
        // date. On impose un changement visible au disque, sans modifier la taille ni le contenu.
        let apres = fs::metadata(&c).unwrap().modified().unwrap() + Duration::from_secs(60);
        let ecoute = au_premier_morceau(move || {
            let mut fichier = fs::OpenOptions::new().write(true).open(&c).unwrap();
            std::io::Write::write_all(&mut fichier, &[1]).unwrap();
            fichier.set_modified(apres).unwrap();
        });
        let (groupes, bilan) = trouver(tmp.path());
        drop(ecoute);
        // Son contenu est resté le même, mais rien ne le dit.
        assert_eq!(noms(tmp.path(), &groupes), [["a", "b"]]);
        assert_eq!(
            bilan.sautes,
            Sautes {
                changes: 1,
                ..Sautes::default()
            }
        );
    }
}

#[test]
fn un_fichier_illisible_n_est_le_doublon_de_personne() {
    let tmp = remplir(&[("a", b"abc"), ("b", b"abc")]);
    let mut tenir = fs::OpenOptions::new();
    let _tenu = tenir
        .read(true)
        .share_mode(0)
        .open(tmp.path().join("b"))
        .unwrap();
    let (groupes, bilan) = trouver(tmp.path());
    assert_eq!(groupes, []);
    assert_eq!(
        bilan.sautes,
        Sautes {
            illisibles: 1,
            ..Sautes::default()
        }
    );
}

/// Sur FAT ou un partage, le numéro peut manquer ou se répéter : ce qui n'est pas sûr se saute.
#[test]
fn sans_numero_sur_un_doute_suffit() {
    let etat = |identite, numero_sur, liens| Etat {
        identite,
        numero_sur,
        liens,
        taille: 3,
        place: 8,
        modifie: 1,
        change: 1,
    };
    let garder = |etats: &[Etat]| {
        let (mut fichiers, mut sautes) = (Fichiers::default(), Sautes::default());
        for (rang, &etat) in etats.iter().enumerate() {
            fichiers.ajouter(rang.to_string().into(), etat, &mut sautes);
        }
        let gardes = fichiers.finir(&mut sautes);
        let noms = gardes.iter().map(|f| f.chemins.len()).collect::<Vec<_>>();
        assert_eq!(
            noms.iter().sum::<usize>() + sautes.sans_numero + sautes.changes,
            etats.len()
        );
        (noms, sautes.sans_numero, sautes.changes)
    };
    let (un, deux) = (Some((1, 1)), Some((1, 2)));
    assert_eq!(
        garder(&[etat(un, true, 2), etat(un, true, 2), etat(deux, true, 1)]),
        (vec![2, 1], 0, 0)
    );
    assert_eq!(
        garder(&[etat(un, false, 1), etat(deux, false, 1)]),
        (vec![1, 1], 0, 0)
    );
    assert_eq!(
        garder(&[etat(un, false, 2), etat(deux, false, 1)]),
        (vec![1], 1, 0),
        "deux noms"
    );
    assert_eq!(
        garder(&[etat(None, false, 1), etat(None, false, 1)]),
        (vec![], 2, 0),
        "aucun numéro"
    );
    assert_eq!(
        garder(&[etat(un, false, 1), etat(un, false, 1)]),
        (vec![], 2, 0),
        "le même"
    );
    // Plus de noms que son disque ne lui en connaît, ou deux états : il a changé entre les deux.
    assert_eq!(
        garder(&[etat(un, true, 1), etat(un, true, 1)]),
        (vec![], 0, 2)
    );
    assert_eq!(
        garder(&[etat(un, true, 2), etat(un, true, 3)]),
        (vec![], 0, 2)
    );
}

#[test]
fn arretee_la_recherche_ne_lit_plus_et_se_tait() {
    let gros = contenu(D * 40, None);
    let tmp = remplir(&[("a", &gros), ("b", &gros), ("c", b"abc"), ("d", b"abc")]);
    // Au premier morceau d'un début, puis au milieu d'un gros fichier.
    for dernier in [1, 4] {
        let (demande, courante) = demande(tmp.path());
        let (morceaux, dits, apres) = (Rc::new(Cell::new(0)), Cell::new(0), Cell::new(0));
        let vus = Rc::clone(&morceaux);
        let arret = Arc::clone(&courante);
        let _ecoute = ecouter(move |evenement| {
            if matches!(evenement, Evenement::Morceau(_)) {
                vus.set(vus.get() + 1);
                if vus.get() == dernier {
                    arret.store(2, Ordering::Release);
                }
            }
        });
        mener(&demande, Path::new(REEL), MEMOIRE, &|_| {
            dits.set(dits.get() + 1);
            apres.set(apres.get() + usize::from(demande.jeton.perime()));
        });
        assert_eq!((morceaux.get(), apres.get()), (dernier, 0));
        assert!(dits.get() > 0);
    }
}

#[test]
fn arretee_pendant_le_parcours_elle_n_ouvre_rien() {
    let tmp = remplir(&[("a", b"abc"), (r"x\a", b"abc")]);
    let (demande, courante) = demande(tmp.path());
    let _ecoute = ecouter(|evenement| panic!("{evenement:?}"));
    let dits = Cell::new(0);
    mener(&demande, Path::new(REEL), MEMOIRE, &|_| {
        dits.set(dits.get() + 1);
        courante.store(2, Ordering::Release);
    });
    assert_eq!(dits.get(), 1);
}

#[test]
fn la_memoire_est_bornee_et_le_manque_se_dit() {
    let nom = |i: usize| format!("fichier {i:03}");
    let tmp = tempfile::tempdir().unwrap();
    for i in 0..100 {
        ecrire(&tmp.path().join(nom(i)), b"abc");
    }
    let un = releve::cout(OsStr::new("fichier 000"));
    let demande = demande(tmp.path()).0;
    let (groupes, bilan) = trouver_avec(&demande, un * 10);
    assert_eq!(groupes[0].exemplaires().len(), 10);
    assert!(bilan.incomplet);
    // Juste assez.
    let (groupes, bilan) = trouver_avec(&demande, un * 100);
    assert_eq!(
        (groupes[0].exemplaires().len(), bilan.incomplet),
        (100, false)
    );
}

#[test]
fn la_progression_avance_jusqu_au_bout() {
    let gros = contenu(D * 20, None);
    let tmp = remplir(&[
        ("a", &gros),
        ("b", &gros),
        ("début", &contenu(D * 20, Some(0))),
        ("fin", &contenu(D * 20, Some(D * 20 - 1))),
        ("c", b"abc"),
        ("d", b"abc"),
        ("e", b"abd"),
        ("seul", b"abcde"),
    ]);
    fs::hard_link(tmp.path().join("a"), tmp.path().join("a 2")).unwrap();
    let dits = messages(&demande(tmp.path()).0, MEMOIRE);
    assert!(
        matches!(dits[0], DesDoublons::Parcours { .. }),
        "{:?}",
        dits[0]
    );
    let mut lectures = dits.iter().filter_map(|dit| match dit {
        DesDoublons::Lecture { faits, total } => Some((*faits, *total)),
        _ => None,
    });
    let attendu = 5 * 20 * DEBUT + 9;
    assert!(lectures.clone().all(|(_, total)| total == attendu));
    assert!(lectures.clone().is_sorted());
    assert_eq!(lectures.next_back(), Some((attendu, attendu)));
    assert!(matches!(dits.last(), Some(DesDoublons::Fin(Ok(_)))));
}

/// Ils annoncent beaucoup, et ne rendraient presque rien : ils se lisent après les autres.
#[test]
fn les_fichiers_creux_se_lisent_en_dernier() {
    let plein = contenu(D * 5, None);
    let tmp = remplir(&[("a", b""), ("b", b""), ("c", &plein), ("d", &plein)]);
    for nom in ["a", "b"] {
        recif_sys::essais::creuser(&tmp.path().join(nom), 100 * DEBUT);
    }
    let dits = messages(&demande(tmp.path()).0, MEMOIRE);
    let (groupes, bilan) = trouver(tmp.path());
    assert_eq!(noms(tmp.path(), &groupes), [["c", "d"], ["a", "b"]]);
    assert_eq!(bilan.sautes, Sautes::default());
    let mut faits = dits.iter().filter_map(|dit| match dit {
        DesDoublons::Lecture { faits, total } => Some((*faits, *total)),
        _ => None,
    });
    let tout = 2 * 105 * DEBUT;
    assert_eq!(faits.next_back(), Some((tout, tout)));
}

#[test]
fn un_dossier_absent_se_dit() {
    let tmp = tempfile::tempdir().unwrap();
    let dits = messages(&demande(&tmp.path().join("absent")).0, MEMOIRE);
    assert_eq!(
        dits.last(),
        Some(&DesDoublons::Fin(Err(ErreurListe::Introuvable)))
    );
}

/// Sur son ouvrier, une panique donne quand même une fin.
#[test]
fn la_fin_vient_toujours() {
    let tmp = remplir(&[("a", b"abc"), ("b", b"abc")]);
    for panique in [false, true] {
        let (dire, entendre) = mpsc::channel();
        let retour: Retour<DesDoublons> = Arc::new(move |dit| {
            if panique && matches!(dit, DesDoublons::Trouves(_)) {
                panic!("panique voulue");
            }
            let _ = dire.send(dit);
        });
        chercher(demande(tmp.path()).0, retour);
        // Contre un blocage seulement.
        let suivant = || entendre.recv_timeout(Duration::from_secs(60)).unwrap();
        let fin = std::iter::repeat_with(suivant).find_map(|dit| match dit {
            DesDoublons::Fin(fin) => Some(fin),
            _ => None,
        });
        let fin = fin.unwrap().map(|bilan| bilan.fichiers);
        assert_eq!(
            fin,
            if panique {
                Err(ErreurListe::Interne)
            } else {
                Ok(2)
            }
        );
    }
}

/// Un fichier d'un arbre tiré au hasard.
#[derive(Debug, Clone)]
struct Tire {
    dossier: usize,
    taille: usize,
    /// Où son contenu diffère : nulle part, au début, juste avant et juste après la limite du début, à la fin.
    ecart: usize,
    /// Un second nom, dans ce dossier.
    lien: Option<usize>,
}

const DOSSIERS: [&str; 4] = [".", "a", r"a\b", "c"];

impl Tire {
    fn contenu(&self) -> Vec<u8> {
        let places = [None, Some(0), Some(D - 1), Some(D), Some(self.taille - 1)];
        contenu(
            self.taille,
            places[self.ecart].filter(|&place| place < self.taille),
        )
    }
}

fn arbre() -> impl Strategy<Value = Vec<Tire>> {
    let taille = prop::sample::select(vec![1, 2, D - 1, D, D + 1, D * 2]);
    let lien = prop::option::weighted(0.2, 0..DOSSIERS.len());
    let tire = (0..DOSSIERS.len(), taille, 0..5_usize, lien);
    vec(tire, 0..14).prop_map(|tires| {
        let tire = |(dossier, taille, ecart, lien)| Tire {
            dossier,
            taille,
            ecart,
            lien,
        };
        tires.into_iter().map(tire).collect()
    })
}

proptest::proptest! {
    #![proptest_config(reglages(60))]

    /// Chaque groupe a des contenus égaux, et aucun jumeau ne manque.
    #[test]
    fn les_groupes_sont_ceux_des_contenus(tires in arbre()) {
        let tmp = tempfile::tempdir().unwrap();
        let racine = tmp.path();
        // Le contenu, puis les noms de chaque fichier.
        let mut attendus: HashMap<Vec<u8>, BTreeSet<BTreeSet<PathBuf>>> = HashMap::new();
        for (rang, tire) in tires.iter().enumerate() {
            let chemin = racine.join(DOSSIERS[tire.dossier]).join(format!("f{rang}"));
            let contenu = tire.contenu();
            ecrire(&chemin, &contenu);
            let mut noms = BTreeSet::from([chemin.clone()]);
            if let Some(dossier) = tire.lien {
                let lien = racine.join(DOSSIERS[dossier]).join(format!("lien{rang}"));
                fs::create_dir_all(lien.parent().unwrap()).unwrap();
                fs::hard_link(&chemin, &lien).unwrap();
                noms.insert(lien);
            }
            attendus.entry(contenu).or_default().insert(noms);
        }
        let attendus: BTreeSet<_> = attendus.into_values().filter(|fichiers| fichiers.len() > 1).collect();
        let (groupes, bilan) = trouver(racine);
        let trouves: Vec<BTreeSet<BTreeSet<PathBuf>>> = groupes
            .iter()
            .map(|g| g.exemplaires().iter().map(|e| e.chemins.iter().cloned().collect()).collect())
            .collect();
        prop_assert_eq!(trouves.len(), attendus.len());
        prop_assert_eq!(trouves.into_iter().collect::<BTreeSet<_>>(), attendus);
        prop_assert_eq!(bilan.sautes, Sautes::default());
    }
}
