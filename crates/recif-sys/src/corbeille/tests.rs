//! Les essais de la corbeille, sur de fausses racines ; la mesure de la vraie, en lecture seule, est
//! `#[ignore]`.

use std::cell::RefCell;
use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::panic::catch_unwind;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use recif_core::corbeille::{Fiche, Jete};
use recif_core::entree::millisecondes_unix;

use super::lecture::lire_avec;
use super::*;

/// Une clé USB, une carte ou un partage effacent pour de bon ; un disque branché en USB est fixe.
#[test]
fn seul_un_disque_fixe_a_une_corbeille() {
    use recif_core::disque::GenreDisque;
    let genre = |lettre| match lettre {
        'C' => Some(GenreDisque::Fixe),
        'E' => Some(GenreDisque::Amovible),
        'N' => Some(GenreDisque::Reseau),
        _ => None,
    };
    let sans = |chemin: &str| sans_corbeille(Path::new(chemin), genre);
    assert!(!sans(r"C:\a\x.txt"));
    for chemin in [r"E:\x.txt", r"N:\x.txt", r"\\srv\partage\x.txt", r"Z:\x"] {
        assert!(sans(chemin), "{chemin}");
    }
}
use crate::disques::lettres_logiques;
use crate::essais::{fiche_de_corbeille, nom_casse};

/// Une date de suppression, en `FILETIME`.
const JETE_LE: u64 = 134_426_736_000_000_000;

/// Une fausse corbeille, dans un dossier temporaire.
struct Fausse {
    _tmp: tempfile::TempDir,
    racine: Racine,
}

impl Fausse {
    fn nouvelle() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let dossier = tmp.path().join(DOSSIER).join("S-1-5-21-1");
        fs::create_dir_all(&dossier).unwrap();
        let volume = tmp.path().to_path_buf();
        Self {
            _tmp: tmp,
            racine: Racine { volume, dossier },
        }
    }

    fn contenu(&self, suite: &str) -> PathBuf {
        self.racine.dossier.join(format!("$R{suite}"))
    }

    fn fiche(&self, suite: &str) -> PathBuf {
        self.racine.dossier.join(format!("$I{suite}"))
    }

    fn jeter(&self, suite: &str, taille: u64) {
        fs::write(self.contenu(suite), "").unwrap();
        self.ecrire_la_fiche(suite, taille);
    }

    fn ecrire_la_fiche(&self, suite: &str, taille: u64) {
        fs::write(
            self.fiche(suite),
            fiche_de_corbeille(&origine(suite), JETE_LE, taille),
        )
        .unwrap();
    }

    fn attendu(&self, suite: &str, taille: u64) -> Jete {
        Jete {
            contenu: self.contenu(suite),
            origine: origine(suite),
            supprime_ms: millisecondes_unix(JETE_LE),
            taille,
            est_dossier: false,
        }
    }

    /// Tout ce que la lecture rend, le shell ne devant pas servir.
    fn tout_lire(&self) -> (Vec<Jete>, Orphelins) {
        let mut tout = Vec::new();
        let orphelins = lire(&self.racine, |lot| {
            tout.extend(lot);
            true
        });
        (tout, orphelins.unwrap())
    }
}

fn origine(suite: &str) -> PathBuf {
    Path::new(r"D:\Vacances").join(suite)
}

/// Le message de la panique de `f`.
fn panique_de(f: impl FnOnce() + std::panic::UnwindSafe) -> String {
    let panique = catch_unwind(f).expect_err("le garde-fou panique");
    *panique.downcast::<String>().expect("un message")
}

// Les racines.

/// Là, absente, ou d'un volume qui ne répond pas : une corbeille absente n'est pas une erreur.
#[test]
fn une_corbeille_est_la_absente_ou_illisible() {
    let tmp = tempfile::tempdir().unwrap();
    let racine = |nom: &str| Racine {
        volume: tmp.path().join(nom),
        dossier: tmp.path().join(nom).join(DOSSIER).join("S-1-5-21-7"),
    };
    // Celle d'un volume monté dans un dossier s'écrit parfois en majuscules.
    let monte = tmp.path().join("monte").join("$RECYCLE.BIN");
    fs::create_dir_all(monte.join("S-1-5-21-7")).unwrap();
    // La corbeille d'un autre compte ; aucune ; un fichier à ce nom.
    fs::create_dir_all(tmp.path().join("autre").join(DOSSIER).join("S-1-5-21-8")).unwrap();
    fs::create_dir(tmp.path().join("sans")).unwrap();
    fs::create_dir_all(tmp.path().join("fichier").join(DOSSIER)).unwrap();
    fs::write(racine("fichier").dossier, "").unwrap();
    assert!(presence(&racine("monte")).unwrap());
    for nom in ["autre", "sans", "fichier"] {
        assert!(!presence(&racine(nom)).unwrap(), "{nom}");
    }
    assert!(presence(&racine("debranche")).is_err());
}

/// Un `subst` sur la racine d'un disque montre la corbeille de ce disque ; un volume ou un dossier, non.
#[test]
fn un_alias_se_reconnait_sans_lire_le_disque() {
    // Un volume sans lettre se voit là où il est monté.
    let montes = [PathBuf::from(r"C:\Montages\Disque\")];
    for alias in [
        r"\??\C:\",
        r"\??\d:",
        r"\??\C:\Montages\Disque",
        r"\??\c:\montages\disque\",
    ] {
        assert!(volumes::est_un_alias(alias, &montes), "{alias}");
    }
    for autre in [
        r"\Device\HarddiskVolume3",
        r"\??\C:\Travaux",
        r"\??\C:\Montages",
        r"\??\C:\Montages\Disque\dedans",
        r"\??\UNC\serveur\partage",
        r"\??\é",
        "",
    ] {
        assert!(!volumes::est_un_alias(autre, &montes), "{autre}");
    }
    let temporaire = std::env::temp_dir();
    let lettre = temporaire.to_str().and_then(|t| t.chars().next()).unwrap();
    let cible = volumes::cible_de_la_lettre(lettre).unwrap();
    assert!(cible.starts_with(r"\Device\"), "{cible}");
}

/// La corbeille naît quand l'utilisateur jette son premier fichier sur ce disque.
#[test]
fn la_naissance_d_une_corbeille_se_voit() {
    let fausse = Fausse::nouvelle();
    fs::remove_dir(&fausse.racine.dossier).unwrap();
    let (envoi, reception) = mpsc::channel();
    let surveillant = surveiller_la_naissance(
        &fausse.racine,
        Box::new(move |lot| {
            let _ = envoi.send(lot);
        }),
    )
    .unwrap();
    fs::create_dir(&fausse.racine.dossier).unwrap();
    reception.recv_timeout(GARDE_FOU).expect("sa naissance");
    drop(surveillant);
}

// La lecture.

#[test]
fn cinq_mille_fiches_arrivent_dans_l_ordre_par_lots_de_deux_cents() {
    let fausse = Fausse::nouvelle();
    let suites: Vec<String> = (0..5_000).map(|n| format!("{n:06}.txt")).collect();
    for (n, suite) in suites.iter().enumerate() {
        fausse.jeter(suite, n as u64);
    }
    let mut lots = Vec::new();
    let orphelins = lire(&fausse.racine, |lot| {
        lots.push(lot);
        true
    });
    assert_eq!(orphelins.unwrap(), Orphelins::default());
    assert_eq!(lots.len(), 25);
    assert!(lots.iter().all(|lot| lot.len() == 200));
    let attendus = suites.iter().enumerate();
    let attendus: Vec<Jete> = attendus
        .map(|(n, suite)| fausse.attendu(suite, n as u64))
        .collect();
    assert!(
        lots.concat() == attendus,
        "un élément manque ou change de place"
    );

    // Arrêtée au deuxième lot : aucun autre n'arrive.
    let mut recus = 0;
    lire(&fausse.racine, |_| {
        recus += 1;
        recus < 2
    })
    .unwrap();
    assert_eq!(recus, 2);
}

#[test]
fn ce_qui_n_a_pas_ses_deux_moities_ne_se_montre_pas() {
    let fausse = Fausse::nouvelle();
    fausse.jeter("A.txt", 1);
    // Restauré : Windows laisse la fiche.
    fausse.ecrire_la_fiche("RESTE.txt", 2);
    // Deux contenus sans fiche, et un dont la fiche est coupée.
    fs::write(fausse.contenu("SEUL.txt"), "").unwrap();
    fs::create_dir(fausse.contenu("SEUL")).unwrap();
    fausse.jeter("COUPE.txt", 3);
    let entiere = fs::read(fausse.fiche("COUPE.txt")).unwrap();
    fs::write(fausse.fiche("COUPE.txt"), &entiere[..40]).unwrap();
    // Rien à voir avec la corbeille.
    fs::write(fausse.racine.dossier.join("desktop.ini"), "").unwrap();

    let (tout, orphelins) = fausse.tout_lire();

    assert_eq!(tout, [fausse.attendu("A.txt", 1)]);
    assert_eq!(
        orphelins,
        Orphelins {
            sans_fiche: 2,
            illisibles: 1
        }
    );
}

#[test]
fn un_dossier_une_demi_paire_et_une_autre_casse_se_lisent() {
    let fausse = Fausse::nouvelle();
    // Un dossier : sa taille est celle de sa fiche, pas celle de ce qu'il contient.
    fs::create_dir(fausse.contenu("DOSSIER")).unwrap();
    fs::write(fausse.contenu("DOSSIER").join("x"), "xx").unwrap();
    fausse.ecrire_la_fiche("DOSSIER", 1 << 40);
    // Une extension qui n'est pas de l'Unicode valide, dans le nom du `$R` comme dans l'origine.
    let nom = |prefixe: &str| {
        let mut nom = OsString::from(prefixe);
        nom.push(nom_casse());
        fausse.racine.dossier.join(nom)
    };
    let casse = Path::new(r"D:\Vacances").join(nom_casse());
    fs::write(nom("$R"), "").unwrap();
    fs::write(nom("$I"), fiche_de_corbeille(&casse, JETE_LE, 5)).unwrap();
    // Deux moitiés qui n'ont pas la même casse.
    fs::write(fausse.racine.dossier.join("$rmixte.TXT"), "").unwrap();
    fausse.ecrire_la_fiche("MIXTE.txt", 6);

    let (mut tout, orphelins) = fausse.tout_lire();

    tout.sort_by_key(|jete| jete.taille);
    let mixte = Jete {
        contenu: fausse.racine.dossier.join("$rmixte.TXT"),
        ..fausse.attendu("MIXTE.txt", 6)
    };
    let casse = Jete {
        contenu: nom("$R"),
        origine: casse,
        ..fausse.attendu("", 5)
    };
    let dossier = Jete {
        est_dossier: true,
        ..fausse.attendu("DOSSIER", 1 << 40)
    };
    assert_eq!(tout, [casse, mixte, dossier]);
    assert_eq!(orphelins, Orphelins::default());
}

#[test]
fn un_element_a_moitie_la_se_relit() {
    let fausse = Fausse::nouvelle();
    // Lue la première, coupée ; puis de quoi faire partir un lot.
    fausse.jeter("000", 1);
    let entiere = fs::read(fausse.fiche("000")).unwrap();
    fs::write(fausse.fiche("000"), &entiere[..30]).unwrap();
    for n in 1..=200 {
        fausse.jeter(&format!("{n:03}"), 1);
    }
    // Un contenu sans sa fiche, une fiche sans son contenu, et un contenu qui repartira.
    fs::write(fausse.contenu("SANS-FICHE"), "").unwrap();
    fausse.ecrire_la_fiche("SANS-CONTENU", 1);
    fs::write(fausse.contenu("REPART"), "").unwrap();

    let mut tout = Vec::new();
    let orphelins = lire(&fausse.racine, |lot| {
        if tout.is_empty() {
            // Les moitiés qui manquaient arrivent pendant la lecture.
            fs::write(fausse.fiche("000"), &entiere).unwrap();
            fausse.ecrire_la_fiche("SANS-FICHE", 1);
            fs::write(fausse.contenu("SANS-CONTENU"), "").unwrap();
            fs::remove_file(fausse.contenu("REPART")).unwrap();
        }
        tout.extend(lot);
        true
    });

    assert_eq!(orphelins.unwrap(), Orphelins::default());
    let lus: HashSet<PathBuf> = tout.iter().map(|jete| jete.contenu.clone()).collect();
    assert_eq!((tout.len(), lus.len()), (203, 203));
    for suite in ["000", "SANS-FICHE", "SANS-CONTENU"] {
        assert!(tout.contains(&fausse.attendu(suite, 1)), "{suite}");
    }
}

#[test]
fn un_contenu_arrive_apres_sa_fiche_se_retrouve_a_la_fin() {
    let fausse = Fausse::nouvelle();
    // Lue la première, et sans contenu à ce moment-là.
    fausse.ecrire_la_fiche("000", 1);
    for n in 1..=200 {
        fausse.jeter(&format!("{n:03}"), 1);
    }
    let mut tout = Vec::new();
    let orphelins = lire(&fausse.racine, |lot| {
        fs::write(fausse.contenu("000"), "").unwrap();
        tout.extend(lot);
        true
    });
    assert_eq!(orphelins.unwrap(), Orphelins::default());
    assert_eq!(tout.len(), 201);
    assert_eq!(tout[200], fausse.attendu("000", 1));
}

#[test]
fn une_corbeille_debranchee_pendant_la_lecture_est_une_erreur() {
    let fausse = Fausse::nouvelle();
    for n in 0..250 {
        fausse.jeter(&format!("{n:03}"), 1);
    }
    let mut recus = 0;
    let lue = lire(&fausse.racine, |lot| {
        recus += lot.len();
        fs::remove_dir_all(&fausse.racine.dossier).unwrap();
        true
    });
    assert_eq!(recus, 200);
    // Une liste incomplète ne passe pas pour la corbeille entière.
    assert_eq!(lue.unwrap_err().kind(), io::ErrorKind::NotFound);
}

#[test]
fn le_shell_ne_sert_qu_a_une_version_inconnue() {
    let fausse = Fausse::nouvelle();
    fausse.jeter("CONNUE", 1);
    for suite in ["NEUVE", "PERDUE"] {
        fausse.jeter(suite, 2);
        let mut octets = fs::read(fausse.fiche(suite)).unwrap();
        octets[0] = 3;
        fs::write(fausse.fiche(suite), octets).unwrap();
    }
    fs::write(fausse.fiche("CONNUE-COUPEE"), [2, 0]).unwrap();
    fs::write(fausse.contenu("CONNUE-COUPEE"), "").unwrap();
    let demandes = RefCell::new(Vec::new());
    let mut tout = Vec::new();
    let orphelins = lire_avec(
        &fausse.racine.dossier,
        |lot| {
            tout.extend(lot);
            true
        },
        |contenu| {
            demandes.borrow_mut().push(contenu.to_path_buf());
            (contenu == fausse.contenu("NEUVE")).then(|| Fiche {
                origine: origine("NEUVE"),
                supprime_ms: millisecondes_unix(JETE_LE),
                taille: 9,
            })
        },
    );
    assert_eq!(
        tout,
        [fausse.attendu("CONNUE", 1), fausse.attendu("NEUVE", 9)]
    );
    assert_eq!(orphelins.unwrap().illisibles, 2);
    let mut demandes = demandes.into_inner();
    demandes.sort();
    assert_eq!(
        demandes,
        [fausse.contenu("NEUVE"), fausse.contenu("PERDUE")]
    );

    // Par la vraie voie, un essai n'atteint pas le shell.
    let racine = fausse.racine.clone();
    let message = panique_de(move || drop(lire(&racine, |_| true)));
    assert!(message.starts_with(GARDE_FOU_DE_LA_CORBEILLE), "{message}");
}

#[test]
fn une_corbeille_partie_est_une_erreur() {
    let fausse = Fausse::nouvelle();
    fs::remove_dir(&fausse.racine.dossier).unwrap();
    let erreur = lire(&fausse.racine, |_| true).unwrap_err();
    assert_eq!(erreur.kind(), io::ErrorKind::NotFound);
}

// Compter et vider.

/// Une racine de disque qui n'existe pas : si le garde-fou manquait, il n'y aurait rien à vider.
fn disque_absent() -> PathBuf {
    let prises = lettres_logiques();
    let libre = ('A'..='Z').rev().find(|lettre| !prises.contains(lettre));
    PathBuf::from(format!("{}:\\", libre.expect("une lettre libre")))
}

#[test]
fn chercher_compter_et_vider_la_vraie_corbeille_panique_en_essai() {
    for (quoi, message) in [
        ("chercher", panique_de(|| drop(possibles()))),
        ("compter", panique_de(|| drop(bilan(&disque_absent())))),
        ("vider", panique_de(|| drop(vider(&disque_absent())))),
    ] {
        assert!(message.starts_with(GARDE_FOU_DE_LA_CORBEILLE), "{message}");
        assert!(message.contains(quoi), "{message}");
    }
}

#[test]
fn un_chemin_douteux_ne_se_vide_ni_ne_se_compte() {
    // Une erreur, sans arriver au garde-fou : Windows n'est pas appelé. Le chemin vide vide tous les disques ;
    // un dossier de montage pourrait désigner le disque qui le porte.
    for douteux in [
        "",
        r"\",
        "C:",
        "C",
        r"C:\Montages\Sauvegarde\",
        r"\serveur\partage\",
        "C:\\\0",
    ] {
        for erreur in [
            vider(Path::new(douteux)).unwrap_err(),
            bilan(Path::new(douteux)).unwrap_err(),
        ] {
            assert_eq!(erreur.kind(), io::ErrorKind::InvalidInput, "{douteux:?}");
        }
    }
}

/// Windows dit une erreur pour une corbeille déjà vide ; celle qui ne se compte pas n'en est pas une.
#[test]
fn une_corbeille_deja_vide_n_est_pas_un_echec() {
    let disque = RacineDeDisque::de(&disque_absent()).unwrap();
    let vider = |reste: io::Result<u64>| {
        let compter = |_: &RacineDeDisque| {
            let bilan = |nombre| Bilan { nombre, taille: 0 };
            reste.map(bilan)
        };
        vider_avec(&disque, |_| Err(io::Error::other("refusé")), compter)
    };
    assert!(vider(Ok(0)).is_ok());
    for reste in [Ok(3), Err(io::Error::other("illisible"))] {
        assert_eq!(vider(reste).unwrap_err().to_string(), "refusé");
    }
}

// Surveiller.

/// Garde-fou contre un blocage : aucun essai n'attend jusque-là.
const GARDE_FOU: Duration = Duration::from_secs(30);

#[test]
fn la_surveillance_reste_vivante_quand_un_contenu_arrive() {
    let fausse = Fausse::nouvelle();
    let (envoi, reception) = mpsc::channel();
    let surveillant = surveiller(
        &fausse.racine,
        Box::new(move |lot| {
            let _ = envoi.send(lot);
        }),
    )
    .unwrap();
    // Deux fois : la première salve n'a pas arrêté la surveillance.
    for suite in ["UN.txt", "DEUX.txt"] {
        fausse.jeter(suite, 1);
        let mut attendus: HashSet<OsString> = [fausse.contenu(suite), fausse.fiche(suite)]
            .iter()
            .map(|chemin| chemin.file_name().unwrap().to_owned())
            .collect();
        while !attendus.is_empty() {
            for changement in reception.recv_timeout(GARDE_FOU).expect("une salve") {
                match changement {
                    Changement::Ajoute(nom) => {
                        attendus.remove(&nom);
                    }
                    Changement::Modifie(_) => {}
                    autre => panic!("{autre:?}"),
                }
            }
        }
        assert!(!surveillant.arretee());
    }
}

// La vraie corbeille.

/// Lit la vraie corbeille, sans rien y écrire : `cargo test -p recif-sys --release -j 1 --lib --
/// --ignored --nocapture mesure_de_la_vraie_corbeille`. N'affiche que des nombres et des durées.
#[test]
#[ignore = "lit la vraie corbeille : à lancer à la main"]
fn mesure_de_la_vraie_corbeille() {
    let ms = |depuis: Instant| depuis.elapsed().as_secs_f64() * 1000.0;
    let debut = Instant::now();
    let mut racines = relever().unwrap();
    println!("volumes : {} en {:.1} ms", racines.len(), ms(debut));
    let debut = Instant::now();
    racines.retain(|racine| presence(racine).unwrap_or_default());
    println!("racines : {} en {:.1} ms", racines.len(), ms(debut));

    let mut tout = Vec::new();
    for passage in ["premier", "second"] {
        tout.clear();
        for (rang, racine) in racines.iter().enumerate() {
            let avant = tout.len();
            let mut premier = None;
            let debut = Instant::now();
            let orphelins = lire_avec(
                &racine.dossier,
                |lot| {
                    premier.get_or_insert_with(|| ms(debut));
                    tout.extend(lot);
                    true
                },
                shell::lire,
            )
            .unwrap();
            println!(
                "{passage} passage, racine {rang} : {} éléments en {:.1} ms (premier lot : {:.1} ms), \
                 {} sans fiche, {} illisibles",
                tout.len() - avant,
                ms(debut),
                premier.unwrap_or_default(),
                orphelins.sans_fiche,
                orphelins.illisibles
            );
        }
    }
    let dossiers = tout.iter().filter(|jete| jete.est_dossier).count();
    let taille: u64 = tout.iter().map(|jete| jete.taille).sum();
    println!(
        "en tout : {} éléments, {dossiers} dossiers, {taille} octets",
        tout.len()
    );

    for racine in &racines {
        let debut = Instant::now();
        let surveillant = surveiller(racine, Box::new(|_| {})).unwrap();
        let ouverte = ms(debut);
        let verrou = surveillant.parents_retenus().is_none();
        println!("surveillance ouverte en {ouverte:.1} ms, parents libres : {verrou}");
    }

    for racine in racines.iter().filter(|racine| racine.se_vide()) {
        let debut = Instant::now();
        let bilan = compter(&RacineDeDisque::de(&racine.volume).unwrap()).unwrap();
        println!(
            "Windows compte {} éléments, {} octets en {:.1} ms",
            bilan.nombre,
            bilan.taille,
            ms(debut)
        );
    }

    // Le repli dit-il la même chose que les fiches ?
    let debut = Instant::now();
    let (mut inconnus, mut origines, mut dates, mut tailles) = (0, 0, 0, 0);
    for jete in &tout {
        let Some(fiche) = shell::lire(&jete.contenu) else {
            inconnus += 1;
            continue;
        };
        origines += usize::from(fiche.origine == jete.origine);
        dates += usize::from((fiche.supprime_ms - jete.supprime_ms).abs() < 2_000);
        tailles += usize::from(fiche.taille == jete.taille);
    }
    println!(
        "le shell : {inconnus} inconnus, {origines} origines, {dates} dates et {tailles} tailles \
         pareilles, en {:.1} ms",
        ms(debut)
    );
}
