//! Des suites de renommages, de déplacements, d'échanges de noms et de copies tirées au sort, sur un disque
//! imaginé : quand une demande part, chacun de ses chemins mène à l'élément choisi au moment du geste, ou à
//! rien ; jamais à un autre. Un nom que l'élément vient de quitter est parfois repris pendant que l'opération court
//! encore, et choisi aussitôt.

use std::cell::RefCell;
use std::time::Instant;

use essais_par_regles::prelude::proptest::test_runner::{TestCaseError, TestRunner};
use essais_par_regles::prelude::*;

use super::*;
use crate::actions::chantier::avis::NOM_REPRIS;
use crate::actions::chantier::depart::sont_liees;
use crate::actions::chantier::passage::{Effet, Memoire, Passage};
use crate::actions::chantier::{Operation, Origine};

/// Le disque : chaque élément a un numéro, qui ne change jamais, un dossier et un nom.
#[derive(Clone, Debug)]
struct Disque(Vec<Element>);

#[derive(Clone, Debug)]
struct Element {
    dossier: Option<usize>,
    nom: String,
    est_dossier: bool,
}

const RACINE: usize = 0;
const NOMS: [&str; 4] = ["a", "b", "A", "c"];

impl Disque {
    fn neuf() -> Self {
        let element = |dossier, nom: &str, est_dossier| Element {
            dossier,
            nom: nom.to_owned(),
            est_dossier,
        };
        Self(vec![
            element(None, r"C:\", true),
            element(Some(RACINE), "a", true),
            element(Some(RACINE), "b", true),
            element(Some(1), "a", true),
            element(Some(1), "b", false),
            element(Some(2), "b", false),
            element(Some(3), "a", false),
            element(Some(3), "c", false),
        ])
    }

    fn chemin(&self, i: usize) -> PathBuf {
        let element = &self.0[i];
        match element.dossier {
            Some(dossier) => self.chemin(dossier).join(&element.nom),
            None => PathBuf::from(&element.nom),
        }
    }

    fn a(&self, chemin: &Path) -> Option<usize> {
        (0..self.0.len()).find(|&i| cle(&self.chemin(i)) == cle(chemin))
    }

    /// `dossier` est `i`, ou dessous.
    fn contient(&self, i: usize, dossier: usize) -> bool {
        i == dossier || self.0[dossier].dossier.is_some_and(|d| self.contient(i, d))
    }

    /// Le nom que prend `voulu` en arrivant dans `dossier`, où un autre a pu le prendre.
    fn nom_libre(&self, dossier: usize, voulu: &str) -> String {
        let pris = |nom: &str| self.a(&self.chemin(dossier).join(nom)).is_some();
        let mut nom = voulu.to_owned();
        let mut n = 2;
        while pris(&nom) {
            nom = format!("{voulu} ({n})");
            n += 1;
        }
        nom
    }
}

/// Une demande qui attend, et les éléments choisis à son geste.
#[derive(Debug)]
struct Attente {
    demande: Demande,
    choisis: Vec<usize>,
    dossier: Option<usize>,
    memoire: Memoire,
}

#[derive(Clone, Debug)]
enum Geste {
    Deplacer(Vec<usize>, usize),
    Copier(Vec<usize>, usize),
    Renommer(usize, usize),
    Echanger(usize, usize),
    Creer(usize),
    /// Une demande que rien ne retient agit ; arrêtée après tant d'éléments. Son premier élément déplacé, un autre prend
    /// parfois son nom, et une demande de cette sorte le vise.
    Agir(usize, Option<usize>, Option<usize>),
}

fn option(rangs: std::ops::Range<usize>) -> impl Strategy<Value = Option<usize>> {
    proptest::option::weighted(0.5, rangs)
}

fn geste() -> impl Strategy<Value = Geste> {
    let choisis = || vec(0..64_usize, 1..4);
    prop_oneof![
        4 => (choisis(), 0..64_usize).prop_map(|(c, d)| Geste::Deplacer(c, d)),
        3 => (choisis(), 0..64_usize).prop_map(|(c, d)| Geste::Copier(c, d)),
        3 => (0..64_usize, 0..NOMS.len()).prop_map(|(i, nom)| Geste::Renommer(i, nom)),
        2 => (0..64_usize, 0..64_usize).prop_map(|(i, j)| Geste::Echanger(i, j)),
        1 => (0..64_usize).prop_map(Geste::Creer),
        6 => (0..8_usize, option(1..3_usize), option(0..4_usize))
            .prop_map(|(rang, arret, repris)| Geste::Agir(rang, arret, repris)),
    ]
}

/// Ce que les tirages ont produit : sans cela, la règle ne prouverait rien.
#[derive(Default, Debug)]
struct Compte {
    suivis: usize,
    echanges: usize,
    arretees: usize,
    justes: usize,
    repris: usize,
    abandons: usize,
    deja_la: usize,
}

struct Partie<'a> {
    disque: Disque,
    attentes: Vec<Attente>,
    compte: &'a RefCell<Compte>,
}

impl Partie<'_> {
    /// Le geste vise ce que l'utilisateur voit : le disque à cet instant.
    fn mener(&mut self, geste: &Geste) -> Result<(), TestCaseError> {
        let nombre = self.disque.0.len();
        // Tout sauf la racine.
        let un = |i: &usize| 1 + i % (nombre - 1);
        let dossiers: Vec<usize> = (0..nombre)
            .filter(|&i| self.disque.0[i].est_dossier)
            .collect();
        let un_dossier = |i: &usize| dossiers[i % dossiers.len()];
        let chemins = |choisis: &[usize]| choisis.iter().map(|&i| self.disque.chemin(i)).collect();
        let attente = match geste {
            Geste::Deplacer(choisis, dossier) | Geste::Copier(choisis, dossier) => {
                let mut choisis: Vec<usize> = choisis.iter().map(un).collect();
                choisis.sort_unstable();
                choisis.dedup();
                let dossier = un_dossier(dossier);
                let (sources, vers) = (chemins(&choisis), self.disque.chemin(dossier));
                let demande = if matches!(geste, Geste::Copier(..)) {
                    Demande::Copier {
                        sources,
                        dossier: vers,
                    }
                } else {
                    Demande::Deplacer {
                        sources,
                        dossier: vers,
                    }
                };
                Attente {
                    demande,
                    choisis,
                    dossier: Some(dossier),
                    memoire: Memoire::default(),
                }
            }
            Geste::Renommer(i, nom) => Attente {
                demande: Demande::Renommer {
                    chemin: self.disque.chemin(un(i)),
                    nom: NOMS[*nom].into(),
                },
                choisis: vec![un(i)],
                dossier: None,
                memoire: Memoire::default(),
            },
            Geste::Echanger(i, j) => {
                let (i, j) = (un(i), un(j));
                if i == j || self.disque.0[i].dossier != self.disque.0[j].dossier {
                    return Ok(());
                }
                let (a, b) = (self.disque.chemin(i), self.disque.chemin(j));
                Attente {
                    demande: Demande::RenommerEnLot {
                        paires: vec![(a.clone(), b.clone()), (b, a)],
                    },
                    choisis: vec![i, j],
                    dossier: None,
                    memoire: Memoire::default(),
                }
            }
            Geste::Creer(dossier) => Attente {
                demande: Demande::Creer {
                    dossier: self.disque.chemin(un_dossier(dossier)),
                    nom: "neuf".into(),
                    genre: recif_sys::operations::Genre::FichierTexte,
                },
                choisis: Vec::new(),
                dossier: Some(un_dossier(dossier)),
                memoire: Memoire::default(),
            },
            Geste::Agir(rang, arret, repris) => return self.agir(*rang, *arret, *repris),
        };
        self.demander(attente);
        Ok(())
    }

    fn demander(&mut self, attente: Attente) {
        self.attentes.push(Attente {
            memoire: Memoire::de(&attente.demande),
            ..attente
        });
    }

    /// Une des demandes que rien ne retient agit, et les autres la suivent.
    fn agir(
        &mut self,
        rang: usize,
        arret: Option<usize>,
        repris: Option<usize>,
    ) -> Result<(), TestCaseError> {
        let libres: Vec<usize> = (0..self.attentes.len())
            .filter(|&i| {
                let demande = &self.attentes[i].demande;
                !(self.attentes[..i].iter()).any(|avant| sont_liees(&avant.demande, demande))
            })
            .collect();
        if libres.is_empty() {
            return Ok(());
        }
        let mut attente = self.attentes.remove(libres[rang % libres.len()]);
        self.verifier(&attente)?;
        // Ce qui quitte une copie à son départ est déjà dans son dossier.
        let avant = sources_d_une_copie(&attente.demande);
        let ecartes = attente.memoire.ecarter_les_arrives(&mut attente.demande);
        self.compte.borrow_mut().deja_la += ecartes;
        let restent = sources_d_une_copie(&attente.demande);
        for (source, &choisi) in avant.iter().zip(&attente.choisis) {
            if !restent.contains(source) {
                prop_assert_eq!(self.disque.0[choisi].dossier, attente.dossier);
            }
        }
        let (nature, bilan) = self.faire(&attente.demande, arret, repris);
        let origine = Origine::sans_liste(7);
        let finie = Operation::nouvelle(1, origine, attente.demande, nature, Instant::now());
        let passage = Passage::de(&finie, &bilan);
        let mut compte = self.compte.borrow_mut();
        compte.arretees += usize::from(bilan.annulee && bilan.faite.is_some());
        compte.repris += bilan.repris.len();
        for mut autre in std::mem::take(&mut self.attentes) {
            match passage.changer(&mut autre.demande, &mut autre.memoire) {
                Effet::Aucun => {}
                Effet::Suivie => compte.suivis += 1,
                // Rien d'autre ici n'empêche de suivre.
                Effet::Abandon(raison) => {
                    prop_assert_eq!(raison, NOM_REPRIS);
                    prop_assert!(!bilan.repris.is_empty(), "{:?}", autre);
                    compte.abandons += 1;
                    continue;
                }
            }
            self.attentes.push(autre);
        }
        Ok(())
    }

    /// `ancien` vient de partir de `chemin` : un nouveau venu y prend sa place, et une demande de cette `sorte` le vise.
    fn reprendre(&mut self, chemin: &Path, ancien: usize, dossier: usize, sorte: usize) {
        let nouveau = Element {
            dossier: Some(dossier),
            nom: chemin.file_name().unwrap().to_string_lossy().into_owned(),
            est_dossier: self.disque.0[ancien].est_dossier,
        };
        self.disque.0.push(nouveau);
        let choisi = self.disque.0.len() - 1;
        let vers = self.disque.chemin(2);
        let sources = vec![chemin.to_owned()];
        let demande = match sorte {
            0 => Demande::Copier {
                sources,
                dossier: vers,
            },
            1 => Demande::Deplacer {
                sources,
                dossier: vers,
            },
            2 => Demande::Renommer {
                chemin: chemin.to_owned(),
                nom: "d".into(),
            },
            // Un autre programme l'a fait : personne ne l'a choisi.
            _ => return,
        };
        self.demander(Attente {
            demande,
            choisis: vec![choisi],
            dossier: (sorte < 2).then_some(2),
            memoire: Memoire::default(),
        });
    }

    /// Chaque chemin de la demande mène à l'élément choisi. Rien n'est effacé ni remplacé ici : il est
    /// toujours quelque part, et se suit toujours.
    fn verifier(&self, attente: &Attente) -> Result<(), TestCaseError> {
        let (sources, dossier): (Vec<&PathBuf>, _) = match &attente.demande {
            Demande::Copier { sources, dossier } | Demande::Deplacer { sources, dossier } => {
                (sources.iter().collect(), Some(dossier))
            }
            Demande::Renommer { chemin, .. } => (vec![chemin], None),
            Demande::Creer { dossier, .. } => (Vec::new(), Some(dossier)),
            Demande::RenommerEnLot { paires } => {
                for (avant, apres) in paires {
                    prop_assert_eq!(avant.parent(), apres.parent());
                }
                (paires.iter().map(|(avant, _)| avant).collect(), None)
            }
            autre => unreachable!("{autre:?}"),
        };
        let choisis = attente.choisis.iter().chain(&attente.dossier);
        for (chemin, &choisi) in sources.into_iter().chain(dossier).zip(choisis) {
            prop_assert_eq!(
                self.disque.a(chemin),
                Some(choisi),
                "{:?} ; il est à {:?}",
                chemin,
                self.disque.chemin(choisi)
            );
            self.compte.borrow_mut().justes += 1;
        }
        Ok(())
    }

    /// Ce que Windows ferait de `demande` : un nom pris change celui du nouveau venu, ou refuse un renommage.
    fn faire(
        &mut self,
        demande: &Demande,
        arret: Option<usize>,
        mut repris: Option<usize>,
    ) -> (Nature, Bilan) {
        let disque = &mut self.disque;
        let mut paires = Vec::new();
        let mut restes = Vec::new();
        match demande {
            Demande::Copier { sources, dossier } => {
                let vers = disque.a(dossier).unwrap();
                for source in sources {
                    let copie = disque.0[disque.a(source).unwrap()].clone();
                    let nom = disque.nom_libre(vers, &copie.nom);
                    disque.0.push(Element {
                        dossier: Some(vers),
                        nom,
                        ..copie
                    });
                }
            }
            Demande::Deplacer { sources, dossier } => {
                let vers = disque.a(dossier).unwrap();
                // Dans lui-même : Windows refuse.
                let refuse = sources
                    .iter()
                    .any(|s| disque.contient(disque.a(s).unwrap(), vers));
                let combien = if refuse {
                    0
                } else {
                    arret.unwrap_or(usize::MAX)
                };
                for (rang, source) in sources.iter().enumerate() {
                    let disque = &mut self.disque;
                    if rang >= combien {
                        restes.push(source.clone());
                        continue;
                    }
                    // Parti avec un dossier du même lot, ou déjà là.
                    let Some(i) = disque
                        .a(source)
                        .filter(|&i| disque.0[i].dossier != Some(vers))
                    else {
                        continue;
                    };
                    let nom = disque.nom_libre(vers, &disque.0[i].nom);
                    disque.0[i].nom = nom;
                    let quitte = disque.0[i].dossier.replace(vers).unwrap();
                    paires.push((source.clone(), disque.chemin(i)));
                    if let Some(sorte) = repris.take() {
                        self.reprendre(source, i, quitte, sorte);
                    }
                }
            }
            Demande::Renommer { chemin, nom } => {
                let i = disque.a(chemin).unwrap();
                let apres = chemin.with_file_name(nom);
                if disque.a(&apres).is_none_or(|la| la == i) {
                    disque.0[i].nom = nom.to_string_lossy().into_owned();
                    paires.push((chemin.clone(), apres));
                } else {
                    restes.push(chemin.clone());
                }
                return (Nature::Renommage, self.bilan(paires, restes, false));
            }
            Demande::RenommerEnLot { paires: voulues } => {
                let lot: Vec<usize> = (voulues.iter())
                    .map(|(avant, _)| disque.a(avant).unwrap())
                    .collect();
                let libre = |apres: &Path| disque.a(apres).is_none_or(|la| lot.contains(&la));
                // Les deux ne sont plus voisins : un nom peut rester pris par l'autre.
                let voisins = disque.0[lot[0]].dossier == disque.0[lot[1]].dossier;
                if voisins && voulues.iter().all(|(_, apres)| libre(apres)) {
                    for (&i, (_, apres)) in lot.iter().zip(voulues) {
                        disque.0[i].nom = apres.file_name().unwrap().to_string_lossy().into();
                    }
                    paires.clone_from(voulues);
                    self.compte.borrow_mut().echanges += 1;
                } else {
                    restes.extend(voulues.iter().map(|(avant, _)| avant.clone()));
                }
                return (Nature::Renommage, self.bilan(paires, restes, false));
            }
            Demande::Creer { dossier, nom, .. } => {
                let vers = disque.a(dossier).unwrap();
                let nom = disque.nom_libre(vers, &nom.to_string_lossy());
                disque.0.push(Element {
                    dossier: Some(vers),
                    nom,
                    est_dossier: false,
                });
            }
            autre => unreachable!("{autre:?}"),
        }
        let annulee = !restes.is_empty();
        (DEPLACEMENT, self.bilan(paires, restes, annulee))
    }

    fn bilan(&self, paires: Vec<(PathBuf, PathBuf)>, restes: Vec<PathBuf>, annulee: bool) -> Bilan {
        let arrivees: HashSet<_> = paires.iter().map(|(_, apres)| cle(apres)).collect();
        let partis = paires.iter().map(|(avant, _)| avant);
        // Le nouveau venu a pu partir à son tour, avec un dossier du même lot.
        let emmene = |p: &Path| {
            let dessus = p.ancestors().skip(1);
            let (avant, apres) = dessus
                .flat_map(|d| paires.iter().find(|(avant, _)| cle(avant) == cle(d)))
                .next()?;
            rebaser(p, avant, apres)
        };
        let pris = |p: &Path| self.disque.a(p).is_some() && !arrivees.contains(&cle(p));
        let repris = partis.filter(|p| pris(p) || emmene(p).is_some_and(|p| pris(&p)));
        Bilan {
            repris: repris.cloned().collect(),
            crees: paires.iter().map(|(_, apres)| apres.clone()).collect(),
            faite: (!paires.is_empty()).then_some(Faite::Deplacement { paires }),
            restes,
            annulee,
            ..Bilan::default()
        }
    }
}

fn sources_d_une_copie(demande: &Demande) -> Vec<PathBuf> {
    match demande {
        Demande::Copier { sources, .. } => sources.clone(),
        _ => Vec::new(),
    }
}

#[test]
fn aucune_demande_ne_vise_un_autre_element_que_le_sien() {
    let compte = RefCell::new(Compte::default());
    TestRunner::new(reglages(2_000))
        .run(&vec(geste(), 1..40), |gestes| {
            let mut partie = Partie {
                disque: Disque::neuf(),
                attentes: Vec::new(),
                compte: &compte,
            };
            for geste in &gestes {
                partie.mener(geste)?;
            }
            while !partie.attentes.is_empty() {
                partie.agir(0, None, None)?;
            }
            Ok(())
        })
        .unwrap_or_else(|e| panic!("{e}"));
    let compte = compte.into_inner();
    println!("{compte:?}");
    let Compte {
        suivis,
        echanges,
        arretees,
        justes,
        repris,
        abandons,
        deja_la,
    } = compte;
    assert!(repris > 100 && abandons > 100 && deja_la > 10);
    assert!(suivis > 1_000 && echanges > 100 && arretees > 100 && justes > 10_000);
}
