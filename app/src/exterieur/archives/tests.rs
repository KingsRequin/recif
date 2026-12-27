//! Le travail d'une archive, étape par étape, dans un dossier d'essai.

use std::cell::Cell;
use std::fs;
use std::path::Path;

use recif_apercu::processus::essais::en_fil;
use recif_core::extraction::Mot;
use recif_sys::enfant::lancer;
use recif_sys::operations::{Bilan, BilanDArchive, Manque, Provisoire};

use super::suivi::{Arret, Suivi};
use super::*;

struct Banc {
    dossier: tempfile::TempDir,
    accords: Accords,
    annulation: Annulation,
    provisoires: Arc<Provisoires>,
}

impl Banc {
    fn new() -> Self {
        let dossier = tempfile::tempdir().unwrap();
        for (nom, contenu) in [(r"d\a.txt", "aaa"), (r"d\e\b.txt", "bb"), (r"d\c.txt", "")] {
            let chemin = dossier.path().join(nom);
            fs::create_dir_all(chemin.parent().unwrap()).unwrap();
            fs::write(chemin, contenu).unwrap();
        }
        fs::create_dir(dossier.path().join("arrivée")).unwrap();
        Self {
            dossier,
            accords: Accords::default(),
            annulation: Annulation::new(),
            provisoires: Arc::default(),
        }
    }

    fn chemin(&self, nom: &str) -> PathBuf {
        self.dossier.path().join(nom)
    }

    fn compression(&self) -> Demande {
        Demande::Compresser {
            sources: vec![self.chemin("d")],
            archive: self.chemin(r"arrivée\d.zip"),
        }
    }

    fn extraction(&self, archive: &Path) -> Demande {
        Demande::Extraire {
            archive: archive.to_owned(),
            dossier: self.chemin("arrivée"),
        }
    }

    fn mener(
        &self,
        demande: &Demande,
        place: &dyn Fn(&Path) -> Option<u64>,
        rappel: &dyn Fn(Avancee),
    ) -> Bilan {
        let lecteur: Lancer = Box::new(|| en_fil(enfant::servir));
        let travail = Travail {
            accords: &self.accords,
            lecteur: &lecteur,
            moyens: Moyens {
                annulation: &self.annulation,
                provisoires: &self.provisoires,
                place,
                rappel,
                delais: [Duration::ZERO; 2],
            },
        };
        travail.mener(demande)
    }

    fn arrives(&self) -> Vec<OsString> {
        let lus = fs::read_dir(self.chemin("arrivée")).unwrap();
        lus.map(|e| e.unwrap().file_name()).collect()
    }
}

fn donnees(nom: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../crates/recif-apercu/tests/donnees")
        .join(nom)
}

const GRANDE: fn(&Path) -> Option<u64> = |_| Some(1 << 40);

/// Un zip de `d`, posé hors de l'arrivée.
fn zip_de(banc: &Banc) -> PathBuf {
    let demande = Demande::Compresser {
        sources: vec![banc.chemin("d")],
        archive: banc.chemin("source.zip"),
    };
    let bilan = banc.mener(&demande, &GRANDE, &|_| {});
    assert_eq!(bilan.crees, [banc.chemin("source.zip")]);
    bilan.crees[0].clone()
}

/// L'arrêt tombe à chaque avancée et à chaque relevé de la place, tour à tour : rien n'arrive, rien ne traîne.
#[test]
fn arreter_ne_laisse_rien() {
    for quoi in ["zip", "extraire", "rar"] {
        let mut finie = false;
        let mut arretees = 0;
        for etape in 0..200 {
            let banc = Banc::new();
            let demande = match quoi {
                "zip" => banc.compression(),
                "extraire" => banc.extraction(&zip_de(&banc)),
                _ => banc.extraction(&donnees("version.rar")),
            };
            let reste = Cell::new(etape);
            let passer = || {
                if reste.get() == 0 {
                    banc.annulation.annuler();
                }
                reste.set(reste.get() - 1);
            };
            let place = |_: &Path| {
                passer();
                Some(1 << 40)
            };
            let bilan = banc.mener(&demande, &place, &|_| passer());
            assert!(bilan.erreurs.is_empty(), "{quoi}, {etape} : {bilan:?}");
            if !bilan.annulee {
                assert_eq!(banc.arrives().len(), 1, "{quoi}, {etape}");
                finie = true;
                break;
            }
            arretees += 1;
            assert_eq!(banc.arrives(), Vec::<OsString>::new(), "{quoi}, {etape}");
            assert!(bilan.faite.is_none() && bilan.crees.is_empty());
        }
        assert!(finie && arretees > 2, "{quoi} : {arretees}");
    }
}

/// D'autres remplissent le disque pendant le travail : il s'arrête, le dit, et rend tout.
#[test]
fn un_disque_qui_se_remplit_arrete_tout() {
    let banc = Banc::new();
    let zip = zip_de(&banc);
    for demande in [
        banc.compression(),
        banc.extraction(&zip),
        banc.extraction(&donnees("version.rar")),
    ] {
        let banc = Banc {
            annulation: Annulation::new(),
            dossier: tempfile::tempdir_in(banc.dossier.path()).unwrap(),
            ..Banc::new()
        };
        let demande = match demande {
            Demande::Compresser { sources, .. } => Demande::Compresser {
                sources,
                archive: banc.chemin(r"arrivée\d.zip"),
            },
            Demande::Extraire { archive, .. } => banc.extraction(&archive),
            _ => unreachable!(),
        };
        fs::create_dir(banc.chemin("arrivée")).unwrap();
        let releves = Cell::new(0);
        let place = |_: &Path| {
            releves.set(releves.get() + 1);
            Some(if releves.get() == 1 { 1 << 40 } else { 1 << 10 })
        };
        let bilan = banc.mener(&demande, &place, &|_| {});
        assert!(!bilan.annulee);
        assert_eq!(
            bilan.erreurs,
            ["Il n'y a pas assez de place sur le disque."]
        );
        assert_eq!(banc.arrives(), Vec::<OsString>::new());
    }
}

/// Le disque est déjà trop plein : rien ne commence.
#[test]
fn sans_place_rien_ne_commence() {
    let banc = Banc::new();
    let zip = zip_de(&banc);
    let place = |_: &Path| Some(1);
    let bilan = banc.mener(&banc.extraction(&zip), &place, &|_| {});
    assert_eq!(
        bilan.erreurs,
        ["Il n'y a pas assez de place sur le disque."]
    );
    assert_eq!(banc.arrives(), Vec::<OsString>::new());
}

/// Un lecteur qui panique rend une archive abîmée, et le provisoire part.
#[test]
fn un_lecteur_qui_panique_dit_l_archive_abimee() {
    let banc = Banc::new();
    let lecteur: Lancer = Box::new(|| panic!("panique d'essai"));
    let travail = Travail {
        accords: &banc.accords,
        lecteur: &lecteur,
        moyens: Moyens {
            annulation: &banc.annulation,
            provisoires: &banc.provisoires,
            place: &GRANDE,
            rappel: &|_| {},
            delais: [Duration::ZERO; 2],
        },
    };
    let bilan = travail.mener(&banc.extraction(&donnees("version.rar")));
    assert_eq!(bilan.erreurs, ["Cette archive est abîmée."]);
    assert_eq!(banc.arrives(), Vec::<OsString>::new());
}

#[test]
fn un_mot_de_passe_se_demande_puis_sert() {
    let mut banc = Banc::new();
    let demande = banc.extraction(&donnees("comment-hpw-password.rar"));
    let manque = |banc: &Banc| {
        let bilan = banc.mener(&demande, &GRANDE, &|_| {});
        assert!(bilan.erreurs.is_empty() && !bilan.annulee, "{bilan:?}");
        bilan.archive.unwrap().manque
    };
    assert_eq!(manque(&banc), Some(Manque::MotDePasse(Mot::Absent)));
    assert_eq!(banc.arrives(), Vec::<OsString>::new());
    banc.accords.secret = Secret::new("faux".to_owned());
    assert_eq!(manque(&banc), Some(Manque::MotDePasse(Mot::Faux)));
    assert!(!format!("{:?}", banc.accords).contains("faux\""));
    banc.accords.secret = Secret::new("password".to_owned());
    assert_eq!(manque(&banc), None);
    assert_eq!(banc.arrives().len(), 1);
}

/// L'avancée va de zéro à tout, sans reculer.
#[test]
fn l_avancee_se_dit() {
    let banc = Banc::new();
    let dites = std::cell::RefCell::new(Vec::new());
    let noter = |avancee| {
        if let Avancee::Progression { fait, total } = avancee {
            dites.borrow_mut().push(f64::from(fait) / f64::from(total));
        }
    };
    banc.mener(&banc.compression(), &GRANDE, &noter);
    let dites = dites.into_inner();
    assert!(dites.is_sorted(), "{dites:?}");
    assert_eq!(dites.last(), Some(&1.0));
}

/// Seule l'instance ouvre le fichier des provisoires : un second Récif effacerait ceux de l'autre.
#[test]
fn seule_l_instance_ouvre_les_provisoires() {
    let banc = Banc::new();
    let fichier = banc.chemin("archives.json");
    fs::write(&fichier, "[{").unwrap();
    charger(Some(fichier.clone()), false);
    assert_eq!(fs::read_to_string(&fichier).unwrap(), "[{");
    charger(Some(fichier.clone()), true);
    assert!(!fichier.exists() && banc.chemin("archives.json.bak").exists());
    PROVISOIRES.take();
}

#[test]
fn seul_son_argument_fait_un_enfant() {
    assert!(servir([OsString::from("--autre")].into_iter()).is_none());
    assert!(servir(std::iter::empty()).is_none());
}

/// Un tar d'un seul fichier vide, sans la marque qui le finit.
pub(crate) fn tar_sans_fin() -> [u8; 512] {
    let mut entete = [0; 512];
    entete[..5].copy_from_slice(b"a.txt");
    entete[124..135].fill(b'0');
    entete[156] = b'0';
    entete[257..265].copy_from_slice(b"ustar\x0000");
    // La somme se compte avec des espaces à sa place.
    entete[148..156].fill(b' ');
    let somme: u32 = entete.iter().map(|octet| u32::from(*octet)).sum();
    entete[148..155].copy_from_slice(format!("{somme:06o}\0").as_bytes());
    entete
}

#[test]
fn un_tar_sans_fin_le_dit_dans_son_bilan() {
    let banc = Banc::new();
    let tar = banc.chemin("a.tar");
    fs::write(&tar, tar_sans_fin()).unwrap();
    let bilan = banc.mener(&banc.extraction(&tar), &GRANDE, &|_| {});
    assert_eq!(banc.arrives(), ["a.txt"], "{bilan:?}");
    let archive = bilan.archive.unwrap();
    assert!(archive.fin_incertaine && !archive.est_complet());
}

/// L'arrêt demandé pendant que l'archive finit de s'écrire : elle est entière, elle n'arrive pas. Le disque plein, qui arrête
/// aussi, garde sa phrase.
#[test]
fn un_arret_entre_l_ecriture_et_l_arrivee_s_entend() {
    for plein in [false, true] {
        let banc = Banc::new();
        let lecteur: Lancer = Box::new(|| unreachable!());
        let travail = Travail {
            accords: &banc.accords,
            lecteur: &lecteur,
            moyens: Moyens {
                annulation: &banc.annulation,
                provisoires: &banc.provisoires,
                place: &|_| Some(1),
                rappel: &|_| {},
                delais: [Duration::ZERO; 2],
            },
        };
        let provisoire: Provisoire = banc.provisoires.creer(&banc.chemin("arrivée")).unwrap();
        let ecrite = provisoire.contenu().join("archive");
        fs::write(&ecrite, "zip").unwrap();
        let arrivee = banc.chemin("arrivée");
        let mut suivi = Suivi::nouveau(travail.moyens, &arrivee, 10);
        if plein {
            suivi.passer(0, None);
        } else {
            banc.annulation.annuler();
        }
        let arrivant = (&*ecrite, "a.zip".as_ref());
        let fini = travail.arriver(&provisoire, arrivant, BilanDArchive::default(), &suivi);
        drop(provisoire);
        assert_eq!(banc.arrives(), Vec::<OsString>::new());
        let attendu = match plein {
            true => Arret::Echec("Il n'y a pas assez de place sur le disque.".to_owned()),
            false => Arret::Demande,
        };
        assert_eq!(fini.err(), Some(attendu));
    }
}

/// Celui d'un Récif tué, ou d'une autre archive en cours, dans un dossier compressé.
#[test]
fn aucun_provisoire_n_entre_dans_un_zip() {
    let banc = Banc::new();
    let autre = banc.provisoires.creer(&banc.chemin("d")).unwrap();
    fs::write(autre.contenu().join("moitié.txt"), "x").unwrap();
    let bilan = banc.mener(&banc.compression(), &GRANDE, &|_| {});
    assert_eq!(bilan.archive.unwrap().fichiers, 3, "a, b et c");
}

/// « ici. » n'est pas « ici » : l'archive se lit dans l'un, et y arrive.
#[test]
fn un_dossier_fini_par_un_point_garde_ses_archives() {
    let banc = Banc::new();
    let zip = fs::read(zip_de(&banc)).unwrap();
    fs::create_dir(banc.chemin("ici")).unwrap();
    fs::write(banc.chemin(r"ici\x.zip"), "un autre").unwrap();
    let exact = PathBuf::from(format!(r"\\?\{}", banc.chemin("ici.").display()));
    fs::create_dir(&exact).unwrap();
    fs::write(exact.join("x.zip"), zip).unwrap();
    let demande = Demande::Extraire {
        archive: banc.chemin(r"ici.\x.zip"),
        dossier: banc.chemin("ici."),
    };
    let bilan = banc.mener(&demande, &GRANDE, &|_| {});
    let recu = fs::read_to_string(exact.join(r"d\a.txt"));
    // Et retour : « ici. » se compresse avec son vrai contenu.
    let demande = Demande::Compresser {
        sources: vec![banc.chemin("ici.")],
        archive: banc.chemin(r"arrivée\ici.zip"),
    };
    let compresse = banc.mener(&demande, &GRANDE, &|_| {});
    fs::remove_dir_all(&exact).unwrap();
    assert_eq!(recu.ok().as_deref(), Some("aaa"), "{bilan:?}");
    assert_eq!(bilan.crees, [banc.chemin(r"ici.\d")]);
    let fichiers = compresse.archive.map(|archive| archive.fichiers);
    assert_eq!(
        (compresse.erreurs, fichiers),
        (vec![], Some(4)),
        "x.zip, a, b et c"
    );
    let voisin: Vec<_> = (fs::read_dir(banc.chemin("ici")).unwrap())
        .map(|entree| entree.unwrap().file_name())
        .collect();
    assert_eq!(voisin, ["x.zip"], "« ici » ne reçoit rien");
    assert_eq!(
        fs::read_to_string(banc.chemin(r"ici\x.zip")).unwrap(),
        "un autre"
    );
}

/// Dans « ici. », le premier volume se cherche là, pas dans « ici ».
#[test]
fn un_volume_dans_un_dossier_fini_par_un_point_y_trouve_le_premier() {
    let banc = Banc::new();
    let exact = PathBuf::from(format!(r"\\?\{}", banc.chemin("ici.").display()));
    fs::create_dir(&exact).unwrap();
    let mut volume = fs::read(donnees("version.rar")).unwrap();
    volume[7..12].copy_from_slice(&PREMIER_VOLUME);
    fs::write(exact.join("x.part1.rar"), volume).unwrap();
    fs::write(exact.join("x.part2.rar"), "la suite").unwrap();
    let mener = |nom: &str| {
        let demande = Demande::Extraire {
            archive: banc.chemin("ici.").join(nom),
            dossier: banc.chemin("ici."),
        };
        banc.mener(&demande, &GRANDE, &|_| {})
    };
    let bilan = mener("x.part2.rar");
    // « ici » a l'archive que « ici. » n'a pas.
    fs::create_dir(banc.chemin("ici")).unwrap();
    fs::write(banc.chemin(r"ici\parti.zip"), "").unwrap();
    let absente = mener("parti.zip");
    fs::remove_dir_all(&exact).unwrap();
    assert_eq!((bilan.erreurs, bilan.crees.len()), (vec![], 1));
    assert_eq!(absente.erreurs, ["Cette archive n'est plus là."]);
}

const MARQUE: &str = "recif-qui-compresse";

/// Un Récif qui compresse, et reste au milieu tant qu'on ne le tue pas.
#[test]
#[ignore = "processus d'essai, lancé par recif_tue_en_pleine_archive"]
fn un_recif_qui_compresse() {
    if !std::env::args().any(|a| a == MARQUE) {
        return;
    }
    let mut dossier = String::new();
    io::stdin().read_line(&mut dossier).unwrap();
    let dossier = PathBuf::from(dossier.trim());
    let provisoires = Provisoires::lire(dossier.join("archives.json")).unwrap();
    let lecteur: Lancer = Box::new(|| unreachable!());
    let travail = Travail {
        accords: &Accords::default(),
        lecteur: &lecteur,
        moyens: Moyens {
            annulation: &Annulation::new(),
            provisoires: &Arc::new(provisoires),
            place: &GRANDE,
            rappel: &|_| {
                println!("{MARQUE} écrit");
                std::thread::sleep(Duration::from_secs(60));
            },
            delais: [Duration::ZERO; 2],
        },
    };
    travail.mener(&Demande::Compresser {
        sources: vec![dossier.join("d")],
        archive: dossier.join(r"arrivée\d.zip"),
    });
}

/// Tué net au milieu d'un zip : le Récif suivant efface ce qui en reste, et rien d'autre.
#[test]
fn recif_tue_en_pleine_archive() {
    use std::io::{BufRead, BufReader, Write};

    let banc = Banc::new();
    let essai = "exterieur::archives::tests::un_recif_qui_compresse";
    let arguments = ["--exact", essai, "--ignored", "--nocapture", MARQUE].map(OsString::from);
    let mut lance = lancer(&std::env::current_exe().unwrap(), &arguments).unwrap();
    writeln!(lance.entree, "{}", banc.dossier.path().display()).unwrap();
    let mut lignes = BufReader::new(lance.sortie).lines().map_while(Result::ok);
    assert!(lignes.any(|ligne| ligne.contains(MARQUE)), "il a commencé");
    lance.enfant.tuer();
    assert!(lance.enfant.code_de_fin(Duration::from_secs(20)).is_some());
    assert_eq!(banc.arrives().len(), 1, "son provisoire");

    let suivant = Provisoires::lire(banc.chemin("archives.json")).unwrap();
    let fait = suivant.faire_le_menage();
    assert_eq!((fait.effaces, fait.gardes, fait.etrangers), (1, 0, 0));
    assert_eq!(banc.arrives(), Vec::<OsString>::new());
    assert!(!banc.chemin("archives.json").exists());
    assert_eq!(fs::read_to_string(banc.chemin(r"d\a.txt")).unwrap(), "aaa");
}

/// L'en-tête de `version.rar`, à partir de sa somme, si elle était le premier volume d'une série.
const PREMIER_VOLUME: [u8; 5] = [0xb2, 0xef, 0x73, 0x01, 0x01];

/// Un volume suivant, choisi seul, s'extrait par le premier, au nom de l'archive ; sans lui, l'avis dit lequel manque.
#[test]
fn un_volume_suivant_s_extrait_par_le_premier() {
    // Le nom que dit l'avis a autant de chiffres que le volume choisi ; le premier peut en avoir moins.
    for (suivant, premier, dit) in [
        ("x.part2.rar", "x.part1.rar", "x.part1.rar"),
        ("x.part02.rar", "x.part01.rar", "x.part01.rar"),
        ("x.part10.rar", "x.part1.rar", "x.part01.rar"),
        ("x.r00", "x.rar", "x.rar"),
    ] {
        let banc = Banc::new();
        let choisi = banc.chemin(suivant);
        fs::write(&choisi, "la suite").unwrap();
        let mener = || banc.mener(&banc.extraction(&choisi), &GRANDE, &|_| {});
        let avis = mener().erreurs.join(" ");
        assert_eq!(
            avis.replace(['\u{2068}', '\u{2069}'], ""),
            format!("Il manque le premier morceau de cette archive : « {dit} ».")
        );
        let mut volume = fs::read(donnees("version.rar")).unwrap();
        volume[7..12].copy_from_slice(&PREMIER_VOLUME);
        fs::write(banc.chemin(premier), volume).unwrap();
        let bilan = mener();
        assert!(bilan.erreurs.is_empty(), "{suivant} : {bilan:?}");
        assert_eq!(banc.arrives().len(), 1, "{suivant}");
    }
}

/// Deux archives entières ont des noms de volumes : chacune s'extrait elle-même, et n'est le début de rien.
#[test]
fn une_archive_entiere_au_nom_d_un_volume_s_extrait_elle_meme() {
    let banc = Banc::new();
    let mener = |nom: &str| banc.mener(&banc.extraction(&banc.chemin(nom)), &GRANDE, &|_| {});
    fs::write(banc.chemin("x.part1.rar"), "une autre").unwrap();
    fs::copy(donnees("version.rar"), banc.chemin("x.part2.rar")).unwrap();
    let bilan = mener("x.part2.rar");
    assert!(bilan.erreurs.is_empty(), "{bilan:?}");
    fs::copy(donnees("version.rar"), banc.chemin("x.part1.rar")).unwrap();
    let bilan = mener("x.part3.rar");
    assert!(
        bilan.erreurs[0].starts_with("Il manque le premier morceau"),
        "{bilan:?}"
    );
}

#[test]
fn une_archive_partie_entre_temps_se_dit() {
    let banc = Banc::new();
    for nom in ["parti.zip", "parti.7z", "parti.tar.gz", "parti.rar"] {
        let demande = banc.extraction(&banc.chemin(nom));
        let bilan = banc.mener(&demande, &GRANDE, &|_| {});
        assert_eq!(bilan.erreurs, ["Cette archive n'est plus là."], "{nom}");
        assert_eq!(banc.arrives(), Vec::<OsString>::new());
    }
}
