//! Ce que la relecture laisse partir, sur de vrais fichiers et une corbeille inventée.

use std::iter::repeat;

use recif_core::corbeille::Fiche;
use recif_core::doublons::{Garder, Groupes};
use recif_sys::contenu;
use recif_sys::corbeille::PasDAccueil;
use recif_sys::liste::chemin_etendu;
use recif_sys::operations::{Garant, Garants};

use super::super::relecture::{DeLaRelecture, DemandeDeRelecture, Refus, Relus, mener};
use super::*;
use crate::exterieur::{Corbeille, FausseCorbeille};

struct Essai {
    tmp: TempDir,
    fausse: Arc<FausseCorbeille>,
    courante: Arc<AtomicU64>,
    demande: DemandeDeRelecture,
}

impl Essai {
    /// Cherche dans ces fichiers, et coche tout sauf le plus récent ; le disque a une corbeille.
    fn de(fichiers: &[(&str, &[u8])]) -> Self {
        let tmp = remplir(fichiers);
        let mut groupes = Groupes::default();
        for groupe in trouver(tmp.path()).0 {
            groupes.ajouter(groupe);
        }
        groupes.cocher_sauf(Garder::Recent);
        Self::avec(tmp, groupes)
    }

    fn avec(tmp: TempDir, groupes: Groupes) -> Self {
        let (fausse, courante) = (Arc::<FausseCorbeille>::default(), Arc::default());
        let essai = Self {
            demande: DemandeDeRelecture {
                dossier: tmp.path().to_path_buf(),
                groupes,
                corbeille: Corbeille::Fausse(Arc::clone(&fausse)),
                prevenu: false,
                jeton: Jeton::new(Arc::clone(&courante), 0),
            },
            courante,
            fausse,
            tmp,
        };
        let ou = essai.dans("corbeille de l'essai");
        essai.fausse.poser_un_disque(essai.volume(), &ou).unwrap();
        essai
    }

    fn volume(&self) -> &Path {
        self.tmp.path().ancestors().last().unwrap()
    }

    fn dans(&self, nom: &str) -> PathBuf {
        self.tmp.path().join(nom)
    }

    fn messages(&self) -> Vec<DeLaRelecture> {
        let dits = RefCell::new(Vec::new());
        mener(&self.demande, &|dit| dits.borrow_mut().push(dit));
        dits.into_inner()
    }

    fn fin(&self) -> Result<Relus, Refus> {
        match self.messages().pop() {
            Some(DeLaRelecture::Fin(fin)) => fin,
            autre => panic!("pas de fin : {autre:?}"),
        }
    }
}

impl Relus {
    /// Les groupes d'où un fichier part, puis combien de fichiers partent.
    fn partent(&self) -> (Vec<usize>, usize) {
        let mut groupes: Vec<_> = self.partants.iter().map(|p| p.groupe).collect();
        groupes.dedup();
        (groupes, self.partants.len())
    }
}

const GRAND: &[u8] = b"le grand contenu";
const PETIT: &[u8] = b"abc";

/// Deux groupes : le grand, puis le petit.
fn deux_groupes() -> Essai {
    Essai::de(&[("a", GRAND), ("b", GRAND), ("c", PETIT), ("d", PETIT)])
}

#[test]
fn ce_qui_est_reste_pareil_part_avec_tous_ses_noms() {
    let tmp = remplir(&[("a", GRAND), ("b", GRAND), ("c", GRAND)]);
    fs::hard_link(tmp.path().join("a"), tmp.path().join("a bis")).unwrap();
    let mut groupes = Groupes::default();
    let groupe = trouver(tmp.path()).0.remove(0);
    let rang = |nom: &str| {
        let a_ce_nom = |e: &recif_core::doublons::Exemplaire| {
            e.chemins.iter().any(|chemin| chemin.ends_with(nom))
        };
        groupe.exemplaires().iter().position(a_ce_nom).unwrap()
    };
    let (a, c) = (rang("a"), rang("c"));
    let g = groupes.ajouter(groupe);
    assert!(groupes.cocher(g, a) && groupes.cocher(g, c));
    let essai = Essai::avec(tmp, groupes);
    let messages = essai.messages();
    let Some(DeLaRelecture::Avance { total, .. }) = messages.first() else {
        panic!("{messages:?}");
    };
    assert_eq!(*total, 3 * GRAND.len() as u64, "tous se relisent");
    let premier = messages.iter().find_map(|dit| match dit {
        DeLaRelecture::Controle { faits, total } => Some((*faits, *total)),
        _ => None,
    });
    assert_eq!(premier, Some((1, 4)), "le premier nom revu se dit");
    let relus = essai.fin().unwrap();
    let mut cibles = relus.cibles.clone();
    cibles.sort();
    assert_eq!(cibles, ["a", "a bis", "c"].map(|nom| essai.dans(nom)));
    assert_eq!((relus.partent(), &relus.ecartes), ((vec![g], 2), &vec![]));
    let siens: Vec<_> = relus.partants.iter().flat_map(|p| &p.chemins).collect();
    assert_eq!(siens, relus.cibles.iter().collect::<Vec<_>>());
    // « b » reste, et répond de tous ces noms.
    let etat = contenu::etat(&essai.dans("b")).unwrap();
    let garant = Arc::new(Garant {
        chemin: essai.dans("b"),
        identite: etat.identite.unwrap(),
        taille: etat.taille,
        modifie: etat.modifie,
        change: etat.change,
    });
    let attendus = relus.cibles.iter().cloned().zip(repeat(garant));
    assert_eq!(relus.garants, attendus.collect::<Garants>());
}

/// Un nom trop long suffit : le fichier entier reste, et ne se lit même pas.
#[test]
fn un_nom_trop_long_garde_son_fichier() {
    let tmp = remplir(&[("a", GRAND), ("b", GRAND), ("c", GRAND)]);
    let long = (0..3).fold(tmp.path().to_path_buf(), |ou, _| ou.join("l".repeat(90)));
    fs::create_dir_all(chemin_etendu(&long)).unwrap();
    fs::hard_link(tmp.path().join("a"), chemin_etendu(&long.join("a"))).unwrap();
    let mut groupes = Groupes::default();
    let groupe = trouver(tmp.path()).0.remove(0);
    let deux_noms = |e: &recif_core::doublons::Exemplaire| e.chemins.len() == 2;
    let a = groupe.exemplaires().iter().position(deux_noms).unwrap();
    let g = groupes.ajouter(groupe);
    assert!(groupes.cocher(g, a) && groupes.cocher(g, (a + 1) % 3));
    let mut essai = Essai::avec(tmp, groupes);
    let relus = essai.fin().unwrap();
    assert_eq!((relus.partent(), relus.trop_longs), ((vec![g], 1), 1));
    assert_eq!(relus.partants[0].rang, (a + 1) % 3);

    essai.demande.groupes.decocher(g, (a + 1) % 3);
    let _ecoute = ecouter(|evenement| panic!("{evenement:?}"));
    let relus = essai.fin().unwrap();
    assert_eq!((relus.cibles.len(), relus.trop_longs), (0, 1));
    fs::remove_dir_all(chemin_etendu(&essai.dans(&"l".repeat(90)))).unwrap();
}

/// Un geste sur un fichier du grand groupe, à son chemin.
type Geste = fn(&Path);

fn dates_remises(chemin: &Path, contenu: &[u8]) {
    let avant = fs::metadata(chemin).unwrap().modified().unwrap();
    fs::write(chemin, contenu).unwrap();
    let fichier = fs::File::options().write(true).open(chemin).unwrap();
    fichier.set_modified(avant).unwrap();
}

/// Ce qui peut arriver à un fichier entre la recherche et la corbeille.
const GESTES: [(&str, Geste); 7] = [
    ("réécrit, sa date remise", |chemin| {
        dates_remises(chemin, b"le GRAND contenu")
    }),
    ("allongé", |chemin| {
        fs::write(chemin, "plus long que lui").unwrap()
    }),
    ("parti", |chemin| fs::remove_file(chemin).unwrap()),
    ("remplacé par sa copie", |chemin| {
        let copie = chemin.with_extension("copie");
        fs::copy(chemin, &copie).unwrap();
        fs::remove_file(chemin).unwrap();
        fs::rename(copie, chemin).unwrap();
    }),
    ("devenu un dossier", |chemin| {
        fs::remove_file(chemin).unwrap();
        fs::create_dir(chemin).unwrap();
    }),
    ("un nom de plus", |chemin| {
        fs::hard_link(chemin, chemin.with_extension("bis")).unwrap()
    }),
    ("parti dans le nuage", |chemin| {
        cacher(chemin, attr::HORS_LIGNE)
    }),
];

#[test]
fn un_fichier_qui_a_change_ecarte_son_groupe_entier() {
    for (quoi, geste) in GESTES {
        // Celui qui part, ou celui qui reste.
        for nom in ["a", "b"] {
            let essai = deux_groupes();
            geste(&essai.dans(nom));
            let relus = essai.fin().unwrap();
            assert_eq!(
                (relus.partent(), &relus.ecartes),
                ((vec![1], 1), &vec![0]),
                "{nom} {quoi}"
            );
            assert_eq!(relus.cibles.len(), 1);
            assert!(relus.cibles[0].ends_with("c") || relus.cibles[0].ends_with("d"));
        }
    }
}

/// Les fichiers sont les mêmes, mais un lien y mène : ils sont ailleurs.
#[test]
fn un_dossier_devenu_jonction_ecarte_son_groupe() {
    let fichiers = [(r"g\a", GRAND), (r"g\b", GRAND), ("c", PETIT), ("d", PETIT)];
    let (essai, ailleurs) = (Essai::de(&fichiers), tempfile::tempdir().unwrap());
    let parti = ailleurs.path().join("g");
    fs::rename(essai.dans("g"), &parti).unwrap();
    jonction(&essai.dans("g"), &parti);
    let relus = essai.fin().unwrap();
    assert_eq!((relus.partent(), &relus.ecartes), ((vec![1], 1), &vec![0]));
}

#[test]
fn un_fichier_tenu_ecarte_son_groupe() {
    let essai = deux_groupes();
    let mut options = fs::File::options();
    let _tenu = options.read(true).share_mode(0).open(essai.dans("b"));
    assert_eq!(essai.fin().unwrap().ecartes, [0]);
}

/// Les lectures peuvent durer : ce qui change pendant celle d'un autre groupe se voit encore.
#[test]
fn un_changement_pendant_les_lectures_se_voit() {
    for (quoi, geste) in GESTES {
        let essai = deux_groupes();
        let (a, fait) = (essai.dans("a"), Cell::new(false));
        let _ecoute = ecouter(move |evenement| {
            let Evenement::Morceau(chemin) = evenement else {
                return;
            };
            let du_petit = chemin.ends_with("c") || chemin.ends_with("d");
            if du_petit && !fait.replace(true) {
                geste(&a);
            }
        });
        let relus = essai.fin().unwrap();
        let vu = (relus.partent(), &relus.ecartes);
        assert_eq!(vu, ((vec![1], 1), &vec![0]), "{quoi}");
    }
}

/// Même si tout ce que le disque dit des fichiers n'a pas bougé, ce sont leurs contenus qui décident.
#[test]
fn des_contenus_differents_ne_partent_jamais() {
    let tmp = remplir(&[("a", b"abc"), ("b", b"abc"), ("c", b"xyz"), ("d", b"xyz")]);
    let trouves = trouver(tmp.path()).0;
    let premier = |i: usize| trouves[i].exemplaires()[0].clone();
    let melange = Groupe::nouveau(3, vec![premier(0), premier(1)]).unwrap();
    let mut groupes = Groupes::default();
    let g = groupes.ajouter(melange);
    groupes.cocher(g, 0);
    let relus = Essai::avec(tmp, groupes).fin().unwrap();
    assert_eq!(
        relus,
        Relus {
            ecartes: vec![g],
            ..Relus::default()
        }
    );
}

#[test]
fn sans_corbeille_rien_ne_se_lit_et_rien_ne_part() {
    let mut essai = deux_groupes();
    let volume = essai.volume().to_path_buf();
    // Deux fichiers cochés, 19 octets.
    essai.fausse.regler(&volume, Some(19));
    assert_eq!(essai.fin().unwrap().partent(), (vec![0, 1], 2));
    // Il y en a déjà un octet : Windows l'effacerait.
    let ancien = Fiche {
        origine: r"C:\ancien.txt".into(),
        supprime_ms: 1_700_000_000_000,
        taille: 1,
    };
    essai.fausse.retirer_le_disque(&volume);
    let racine = (essai.fausse)
        .poser_un_disque(&volume, &essai.dans("une autre"))
        .unwrap();
    (essai.fausse)
        .jeter(&racine, &ancien, |ou| fs::write(ou, "x"))
        .unwrap();
    essai.fausse.regler(&volume, Some(19));
    assert_eq!(essai.fin(), Err(Refus::PresquePleine));
    essai.demande.prevenu = true;
    assert_eq!(essai.fin().unwrap().partent().1, 2);
    essai.demande.prevenu = false;
    essai.fausse.regler(&volume, Some(20));
    assert_eq!(essai.fin().unwrap().partent().1, 2);
    let _ecoute = ecouter(|evenement| panic!("{evenement:?}"));
    essai.fausse.regler(&volume, Some(18));
    assert_eq!(essai.fin(), Err(Refus::TropPetite { place: 18 }));
    essai.fausse.regler(&volume, None);
    assert_eq!(essai.fin(), Err(Refus::Corbeille(PasDAccueil::Coupee)));
    essai.fausse.retirer_le_disque(&volume);
    assert_eq!(
        essai.fin(),
        Err(Refus::Corbeille(PasDAccueil::SansCorbeille))
    );
}

#[test]
fn arretee_la_relecture_se_tait() {
    let essai = deux_groupes();
    let courante = Arc::clone(&essai.courante);
    let _ecoute = ecouter(move |evenement| {
        if matches!(evenement, Evenement::Morceau(_)) {
            assert_eq!(courante.swap(1, Ordering::Release), 0, "elle continue");
        }
    });
    assert_eq!(essai.messages(), []);
}
