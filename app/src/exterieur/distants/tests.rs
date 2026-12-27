//! Rapporter sur ce PC, dans un vrai dossier d'essai, depuis de faux hôtes.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use essais_par_regles::prelude::*;
use recif_core::annulation::{ALaCorbeille, Faite, Inverse};
use recif_core::chemin::CleDeChemin;
use recif_core::distant::{BilanDistant, Hote, LieuDistant, NomDistant, Panne, SiPris};
use recif_distant::Faux;
use recif_distant::faux::{DATE, Geste, chemin};
use recif_sys::operations::Provisoires;

use super::forcage::Forcer;
use super::*;

mod forcage;
mod la_bas;
mod manques;
mod pris;
mod reels;
mod source;

const GRANDE: fn(&Path) -> Option<u64> = |_| Some(1 << 40);

/// Ce que la fausse corbeille fait de ce qu'on lui donne.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Corbeille {
    Garde,
    Refuse,
    /// Windows efface pour de bon.
    Efface,
    /// L'élément y va, sans que Récif sache où.
    Egare,
    /// Ce qui y va n'en revient plus.
    Retient,
}

type Place<'a> = &'a dyn Fn(&Path) -> Option<u64>;
type Rappel<'a> = &'a dyn Fn(Avancee);

struct Banc {
    /// `arrivée`, et `corbeille`, la fausse.
    dossier: tempfile::TempDir,
    faux: Faux,
    hote: Hote,
    annulation: Annulation,
    provisoires: Arc<Provisoires>,
    si_pris: SiPris,
    pour_deplacer: bool,
    corbeille: Corbeille,
    jetes: RefCell<Vec<PathBuf>>,
    /// Combien de fois la copie attend ce qu'un autre programme tient, sans dormir.
    patience: Patience,
}

impl Banc {
    fn new() -> Self {
        let dossier = tempfile::tempdir().unwrap();
        for nom in ["arrivée", "corbeille"] {
            fs::create_dir(dossier.path().join(nom)).unwrap();
        }
        let faux = Faux::default();
        let hote = faux.serveur("alpha");
        faux.dossier(&hote, "/srv");
        Self {
            dossier,
            faux,
            hote,
            annulation: Annulation::new(),
            provisoires: Arc::default(),
            si_pris: SiPris::default(),
            pour_deplacer: false,
            corbeille: Corbeille::Garde,
            jetes: RefCell::default(),
            patience: Patience::avec(3, 2, || {}),
        }
    }

    fn fichier(&self, nom: &str, contenu: &str) {
        self.faux
            .fichier(&self.hote, format!("/srv/{nom}"), contenu);
    }

    fn arrivee(&self) -> PathBuf {
        self.dossier.path().join("arrivée")
    }

    /// La fausse corbeille : un dossier.
    fn jeter(&self, demande: Demande) -> Bilan {
        match demande {
            Demande::Corbeille { cibles } if self.corbeille == Corbeille::Efface => {
                for cible in &cibles {
                    fs::remove_file(cible).unwrap();
                }
                Bilan {
                    effaces: cibles,
                    erreurs: vec!["effacé".to_owned()],
                    ..Bilan::default()
                }
            }
            Demande::Corbeille { cibles } if self.corbeille == Corbeille::Egare => {
                for cible in &cibles {
                    let ailleurs = self.dossier.path().join("corbeille").join("égaré");
                    fs::rename(cible, ailleurs).unwrap();
                }
                Bilan::default()
            }
            Demande::Corbeille { cibles } if self.corbeille != Corbeille::Refuse => {
                let mut jetes = self.jetes.borrow_mut();
                let elements = cibles.into_iter().map(|origine| {
                    let la = self.dossier.path().join("corbeille");
                    let dans_la_corbeille = la.join(jetes.len().to_string());
                    fs::rename(&origine, &dans_la_corbeille).unwrap();
                    jetes.push(dans_la_corbeille.clone());
                    ALaCorbeille {
                        origine,
                        dans_la_corbeille,
                    }
                });
                let elements = elements.collect();
                Bilan {
                    faite: Some(Faite::Corbeille { elements }),
                    ..Bilan::default()
                }
            }
            Demande::Inverse(Inverse::Restaurer(elements))
                if self.corbeille != Corbeille::Retient =>
            {
                for e in elements {
                    fs::rename(e.dans_la_corbeille, e.origine).unwrap();
                }
                Bilan::default()
            }
            _ => Bilan::default(),
        }
    }

    fn mener(
        &self,
        noms: &[&str],
        place: &dyn Fn(&Path) -> Option<u64>,
        rappel: &dyn Fn(Avancee),
    ) -> Bilan {
        let noms = noms.iter().map(|nom| NomDistant::new(*nom).unwrap());
        self.mener_de("/srv", noms.collect(), place, rappel)
    }

    /// Avec cette corbeille.
    fn mener_avec(&self, noms: &[&str], corbeille: &dyn Fn(Demande) -> Bilan) -> Bilan {
        let noms = noms.iter().map(|nom| NomDistant::new(*nom).unwrap());
        self.mener_tout("/srv", noms.collect(), &GRANDE, &|_| {}, corbeille)
    }

    fn mener_de(
        &self,
        de: &str,
        noms: Vec<NomDistant>,
        place: &dyn Fn(&Path) -> Option<u64>,
        rappel: &dyn Fn(Avancee),
    ) -> Bilan {
        self.mener_tout(de, noms, place, rappel, &|demande| self.jeter(demande))
    }

    fn mener_tout(
        &self,
        de: &str,
        noms: Vec<NomDistant>,
        place: &dyn Fn(&Path) -> Option<u64>,
        rappel: &dyn Fn(Avancee),
        corbeille: &dyn Fn(Demande) -> Bilan,
    ) -> Bilan {
        self.mener_en_forcant(de, noms, (place, rappel, corbeille), &forcer)
    }

    /// Le disque répond ce que dit `forcer`.
    fn mener_en_forcant(
        &self,
        de: &str,
        noms: Vec<NomDistant>,
        (place, rappel, corbeille): (Place, Rappel, &dyn Fn(Demande) -> Bilan),
        forcer: Forcer,
    ) -> Bilan {
        let rapport = Rapport {
            de: LieuDistant {
                hote: self.hote.clone(),
                chemin: chemin(de),
            },
            noms,
            dossier: self.arrivee(),
            si_pris: self.si_pris,
            cites: self.presents(),
            liste_incomplete: false,
            pour_deplacer: self.pour_deplacer,
        };
        let travail = Travail {
            lieux: &self.faux,
            corbeille,
            moyens: Moyens {
                annulation: &self.annulation,
                provisoires: &self.provisoires,
                place,
                rappel,
                delais: [Duration::ZERO; 2],
            },
            patience: &self.patience,
            forcer,
        };
        mener(|| travail.rapporter(&rapport))
    }

    fn rapporter(&self, noms: &[&str]) -> Bilan {
        self.mener(noms, &GRANDE, &|_| {})
    }

    /// Tout ce qu'il y a dans l'arrivée, provisoires compris : chaque fichier et son contenu, chaque dossier et rien.
    fn arrives(&self) -> BTreeMap<String, Option<String>> {
        let mut vus = BTreeMap::new();
        let mut a_voir = vec![self.arrivee()];
        while let Some(dossier) = a_voir.pop() {
            for entree in fs::read_dir(dossier).unwrap() {
                let chemin = entree.unwrap().path();
                let nom = chemin.strip_prefix(self.arrivee()).unwrap();
                let nom = nom.to_string_lossy().into_owned();
                if chemin.is_dir() {
                    vus.insert(nom, None);
                    a_voir.push(chemin);
                } else {
                    let contenu = fs::read(&chemin).unwrap();
                    let contenu = String::from_utf8_lossy(&contenu).into_owned();
                    vus.insert(nom, Some(contenu));
                }
            }
        }
        vus
    }

    /// Ce qu'une question posée maintenant citerait.
    fn presents(&self) -> HashSet<CleDeChemin> {
        let entrees = fs::read_dir(self.arrivee()).unwrap();
        let noms = entrees.map(|entree| entree.unwrap().file_name());
        noms.map(CleDeChemin::de).collect()
    }

    fn poser(&self, nom: &str, contenu: &str) {
        fs::write(self.arrivee().join(nom), contenu).unwrap();
    }
}

fn arbre(dits: &[(&str, Option<&str>)]) -> BTreeMap<String, Option<String>> {
    let dits = dits.iter();
    dits.map(|(nom, contenu)| ((*nom).to_owned(), contenu.map(str::to_owned)))
        .collect()
}

fn distant(bilan: &Bilan) -> &BilanDistant {
    bilan.distant.as_ref().expect("un bilan distant")
}

#[test]
fn un_dossier_arrive_entier_avec_ses_dates() {
    let mut banc = Banc::new();
    banc.pour_deplacer = true;
    banc.fichier("d/a.txt", "aaa");
    banc.fichier("d/e/b.txt", "bb");
    banc.faux.dossier(&banc.hote, "/srv/d/vide");
    banc.fichier("c.txt", "");
    let avant = banc.faux.tout(&banc.hote);
    let bilan = banc.rapporter(&["d", "c.txt"]);
    let attendu = arbre(&[
        ("c.txt", Some("")),
        ("d", None),
        (r"d\a.txt", Some("aaa")),
        (r"d\e", None),
        (r"d\e\b.txt", Some("bb")),
        (r"d\vide", None),
    ]);
    assert_eq!(banc.arrives(), attendu, "{bilan:?}");
    let places = vec![banc.arrivee().join("d"), banc.arrivee().join("c.txt")];
    let copies = places.clone();
    assert_eq!(bilan.faite, Some(Faite::Copie { copies }));
    assert_eq!(bilan.crees, places);
    assert!(bilan.empreintes.iter().all(|(_, e)| e.is_some()));
    assert_eq!(bilan.empreintes.len(), 2);
    let distant = distant(&bilan);
    assert!(distant.est_complet() && distant.corriges == 0);
    let vus: HashSet<_> = distant.vus.iter().map(|o| o.chemin.affiche()).collect();
    let attendus = ["/srv/c.txt", "/srv/d/a.txt", "/srv/d/e/b.txt"].map(str::to_owned);
    assert_eq!(vus, attendus.into());
    // Chaque original avec sa copie, et chaque dossier.
    let originaux: HashSet<_> = distant
        .originaux
        .iter()
        .map(|r| r.original.chemin.affiche())
        .collect();
    assert_eq!(originaux, vus);
    for rapporte in &distant.originaux {
        let la_bas = rapporte.original.chemin.affiche().replace("/srv/", "");
        assert_eq!(
            rapporte.copie,
            banc.arrivee().join(la_bas.replace('/', "\\"))
        );
    }
    let dossiers: HashSet<_> = distant.dossiers.iter().map(|d| d.affiche()).collect();
    let attendus = ["/srv/d", "/srv/d/e", "/srv/d/vide"].map(str::to_owned);
    assert_eq!(dossiers, attendus.into());
    let venus: Vec<_> = distant.venus.iter().map(|v| v.copie.clone()).collect();
    assert_eq!(venus, places);
    let modifie = |nom| fs::metadata(banc.arrivee().join(nom)).unwrap().modified();
    let date = SystemTime::UNIX_EPOCH + Duration::from_secs(DATE as u64);
    assert_eq!(modifie(r"d\a.txt").unwrap(), date);
    assert_eq!(banc.faux.sessions_ouvertes(), 0);
    assert_eq!(banc.faux.tout(&banc.hote), avant);
}

/// La connexion se coupe après chaque octet, tour à tour : aucun nom final, aucun provisoire.
#[test]
fn coupe_a_chaque_octet_aucun_nom_final() {
    let mut coupees = 0;
    for octets in 0..100 {
        let banc = Banc::new();
        banc.faux.par_blocs_de(3);
        banc.fichier("d/a.txt", "12345");
        banc.fichier("d/b.txt", "1234567");
        banc.fichier("c.txt", "123");
        banc.faux.couper_apres(&banc.hote, octets);
        let bilan = banc.rapporter(&["d", "c.txt"]);
        if octets >= 15 {
            assert_eq!(banc.arrives().len(), 4, "{octets} : {bilan:?}");
            break;
        }
        coupees += 1;
        assert_eq!(banc.arrives(), BTreeMap::new(), "{octets}");
        assert_eq!(bilan.erreurs, [Panne::Coupee.phrase()], "{octets}");
        assert!(bilan.faite.is_none() && bilan.crees.is_empty() && !bilan.annulee);
    }
    assert_eq!(coupees, 15);
}

/// L'arrêt tombe à chaque avancée et à chaque relevé de la place, tour à tour.
#[test]
fn arreter_ne_laisse_rien() {
    let mut arretees = 0;
    for etape in 0..200 {
        let banc = Banc::new();
        banc.faux.par_blocs_de(2);
        banc.fichier("d/a.txt", "12345");
        banc.fichier("c.txt", "123");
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
        let bilan = banc.mener(&["d", "c.txt"], &place, &|_| passer());
        assert!(bilan.erreurs.is_empty(), "{etape} : {bilan:?}");
        if !bilan.annulee {
            assert_eq!(banc.arrives().len(), 3, "{etape}");
            break;
        }
        arretees += 1;
        assert_eq!(banc.arrives(), BTreeMap::new(), "{etape}");
        assert!(bilan.faite.is_none());
    }
    assert!((10..199).contains(&arretees), "{arretees}");
}

/// Un hôte qui se tait n'empêche pas d'arrêter.
#[test]
fn un_hote_muet_s_arrete_quand_meme() {
    let banc = Banc::new();
    banc.fichier("a.txt", "x");
    let (hote, annulation) = (banc.hote.clone(), banc.annulation.clone());
    banc.faux.pendant(&banc.hote, Geste::Lire, move |faux| {
        faux.taire(&hote, true);
        annulation.annuler();
    });
    let bilan = banc.rapporter(&["a.txt"]);
    assert!(bilan.annulee);
    assert_eq!(banc.arrives(), BTreeMap::new());
}

/// Un disque trop petit pour la somme des tailles : rien ne se lit. Rempli par d'autres en route : tout s'arrête.
#[test]
fn sans_place_rien_n_arrive() {
    let phrase = "Il n'y a pas assez de place sur le disque.";
    let banc = Banc::new();
    for nom in ["a", "b"] {
        banc.faux
            .gros_fichier(&banc.hote, format!("/srv/{nom}"), 600);
    }
    let bilan = banc.mener(&["a", "b"], &|_| Some(1000), &|_| {});
    assert_eq!(bilan.erreurs, [phrase]);
    assert_eq!(banc.faux.octets_lus(), 0);
    let releves = Cell::new(0);
    let place = |_: &Path| {
        releves.set(releves.get() + 1);
        Some(if releves.get() < 5 { 1 << 40 } else { 1 << 10 })
    };
    let bilan = banc.mener(&["a", "b"], &place, &|_| {});
    assert!(!bilan.annulee);
    assert_eq!(bilan.erreurs, [phrase]);
    assert_eq!(banc.arrives(), BTreeMap::new());
}

#[test]
fn a_et_a_majuscule_arrivent_tous_les_deux() {
    let banc = Banc::new();
    banc.fichier("d/a", "petit");
    banc.fichier("d/A", "grand");
    let bilan = banc.rapporter(&["d"]);
    let arrives = banc.arrives();
    let contenus: HashSet<_> = arrives.values().flatten().map(String::as_str).collect();
    assert_eq!(contenus, ["petit", "grand"].into(), "{arrives:?}");
    assert_eq!(distant(&bilan).corriges, 1);
}

/// L'avancée va de zéro à tout, sans reculer, même si un fichier échoue.
#[test]
fn l_avancee_se_dit() {
    let banc = Banc::new();
    banc.faux.par_blocs_de(2);
    banc.fichier("d/a", "123456");
    banc.fichier("d/b", "123456");
    banc.faux.rater(&banc.hote, Geste::Lire, Panne::DroitRefuse);
    let dites = RefCell::new(Vec::new());
    banc.mener(&["d"], &GRANDE, &|avancee| {
        if let Avancee::Progression { fait, total } = avancee {
            dites.borrow_mut().push(f64::from(fait) / f64::from(total));
        }
    });
    let dites = dites.into_inner();
    assert!(dites.is_sorted() && dites.len() > 5, "{dites:?}");
    assert_eq!(dites.last(), Some(&1.0));
}

/// Des noms que Windows confondrait, refuserait ou prendrait pour un chemin.
fn nom_hostile() -> impl Strategy<Value = Vec<u8>> {
    let morceau = prop::sample::select(vec![
        "\\", "..", ".", " ", ":", "C:", "\\\\?\\", ":$DATA", "CON", "nul", "a", "A", "é",
        "\u{202E}", "PROGRA~1", "\u{1}",
    ]);
    let octets = vec(morceau, 1..4).prop_map(|m| m.concat().into_bytes());
    prop_oneof![9 => octets, 1 => vec(128..=255_u8, 1..4)]
        .prop_filter("un nom", |nom| NomDistant::new(nom.clone()).is_some())
}

proptest! {
    #![proptest_config(reglages(60))]

    /// Tout arrive, chacun avec son contenu, et rien ne s'écrit hors de l'arrivée.
    #[test]
    fn aucun_nom_ne_sort_du_dossier(noms in vec(nom_hostile(), 1..8), dedans in vec(nom_hostile(), 0..5)) {
        let banc = Banc::new();
        let mut attendus = HashSet::new();
        let noms: BTreeMap<_, _> = noms.into_iter().enumerate().map(|(i, nom)| (nom, i)).collect();
        for (nom, i) in &noms {
            let chemin = [b"/srv/", &nom[..]].concat();
            if i % 2 == 0 {
                banc.faux.fichier(&banc.hote, &chemin, format!("{i}"));
                attendus.insert(format!("{i}"));
                continue;
            }
            banc.faux.dossier(&banc.hote, &chemin);
            for (j, sous) in dedans.iter().collect::<HashSet<_>>().into_iter().enumerate() {
                let chemin = [&chemin[..], b"/", sous].concat();
                banc.faux.fichier(&banc.hote, chemin, format!("{i}-{j}"));
                attendus.insert(format!("{i}-{j}"));
            }
        }
        let choisis = noms.keys().map(|nom| NomDistant::new(nom.clone()).unwrap()).collect();
        let bilan = banc.mener_de("/srv", choisis, &GRANDE, &|_| {});
        prop_assert!(distant(&bilan).est_complet(), "{:?}", bilan);
        let arrives = banc.arrives();
        let contenus: HashSet<String> = arrives.values().flatten().cloned().collect();
        prop_assert_eq!(contenus, attendus);
        let premiers = fs::read_dir(banc.arrivee()).unwrap();
        let premiers: HashSet<_> = premiers.map(|e| CleDeChemin::de(e.unwrap().path())).collect();
        let dits: HashSet<_> = bilan.crees.iter().map(CleDeChemin::de).collect();
        prop_assert_eq!(premiers, dits);
        let dehors = fs::read_dir(banc.dossier.path()).unwrap().count();
        prop_assert_eq!(dehors, 2);
    }
}
