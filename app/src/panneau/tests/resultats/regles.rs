//! Des suites de gestes et de réponses tirées au sort : la liste est toujours celle que donnerait tout
//! refaire d'un coup.

use essais_par_regles::prelude::proptest::test_runner::{TestCaseError, TestRunner};
use essais_par_regles::prelude::*;
use recif_core::entree::attr;

use super::*;
use crate::ouvriers::parcours::BilanDuParcours;
use crate::ouvriers::recherche::Sans;

#[derive(Clone, Debug)]
enum Geste {
    Chercher(usize, Portee),
    Trier(Colonne),
    Grouper(bool),
    Lot(Vec<usize>),
    Salve {
        partis: Vec<usize>,
        arrives: Vec<usize>,
    },
    Etage {
        technique: bool,
        noms: Vec<usize>,
        fin: bool,
    },
    /// Everything ne répond pas : « Ici » se parcourt.
    Sans,
    Parcours {
        technique: bool,
        noms: Vec<usize>,
        fin: bool,
    },
    Relire(Vec<usize>),
    /// « Fichiers cachés » se montrent, ou non.
    Caches(bool),
}

const TEXTES: [&str; 5] = ["", "a", "ab", "b", "z"];
const NOMS: [&str; 8] = [
    "a.txt", "ab.png", "b.txt", "bab.jpg", "c.txt", "Ab.txt", "z.png", "cab.zip",
];

fn geste() -> impl Strategy<Value = Geste> {
    let noms = || vec(0..NOMS.len(), 0..6);
    let portee = || prop_oneof![Just(Portee::Ici), Just(Portee::Partout)];
    let colonne = prop_oneof![
        Just(Colonne::Nom),
        Just(Colonne::Modifie),
        Just(Colonne::Type)
    ];
    prop_oneof![
        3 => (0..TEXTES.len(), portee()).prop_map(|(texte, portee)| Geste::Chercher(texte, portee)),
        1 => colonne.prop_map(Geste::Trier),
        1 => any::<bool>().prop_map(Geste::Grouper),
        2 => noms().prop_map(Geste::Lot),
        3 => (noms(), noms()).prop_map(|(partis, arrives)| Geste::Salve { partis, arrives }),
        4 => (any::<bool>(), noms(), any::<bool>())
            .prop_map(|(technique, noms, fin)| Geste::Etage { technique, noms, fin }),
        2 => Just(Geste::Sans),
        4 => (any::<bool>(), noms(), any::<bool>())
            .prop_map(|(technique, noms, fin)| Geste::Parcours { technique, noms, fin }),
        1 => noms().prop_map(Geste::Relire),
        2 => any::<bool>().prop_map(Geste::Caches),
    ]
}

/// Ces éléments, une fois chacun, `devant` leur nom.
fn entrees(rangs: &[usize], devant: &str) -> Vec<Entree> {
    let rangs: std::collections::BTreeSet<usize> = rangs.iter().copied().collect();
    let entree = |rang: usize| Entree {
        nom: format!("{devant}{}", NOMS[rang]).into(),
        modifie_ms: (rang * 5 % 7) as i64,
        attributs: if rang % 3 == 1 { attr::CACHE } else { 0 },
        ..Entree::default()
    };
    rangs.into_iter().map(entree).collect()
}

/// Ce que rend une recherche : seulement ce qui correspond.
fn trouvees(recherche: &RechercheRetenue, noms: &[usize], devant: &str) -> Vec<Entree> {
    let motif = recif_core::texte::Motif::new(&recherche.demande.recherche.texte);
    let voir = recherche.demande.voir_caches;
    let mut trouvees = entrees(noms, devant);
    trouvees.retain(|e| {
        motif.trouve_dans(&e.nom_affiche(), &e.nom.to_string_lossy())
            && attr::est_montre(e.attributs, voir)
    });
    trouvees
}

/// Le dossier, lui, ne change que par les gestes.
fn recevoir_les_trouvailles(p: &mut Panneau, rx: &Receiver<Lecture>) {
    while let Ok(lecture) = rx.try_recv() {
        if matches!(lecture, Lecture::Trouvailles(_)) {
            p.recevoir(lecture);
        }
    }
}

fn faire(
    p: &mut Panneau,
    fictif: &Fictif,
    rx: &Receiver<Lecture>,
    parcourus: &mut (u64, Vec<Entree>),
    geste: Geste,
) {
    match geste {
        Geste::Chercher(texte, portee) => p.chercher(Recherche {
            texte: TEXTES[texte].into(),
            portee,
            ..Recherche::default()
        }),
        Geste::Trier(colonne) => p.trier_par(colonne),
        Geste::Grouper(par_type) => {
            use recif_core::groupes::Groupement;
            let mut affichage = p.affichage();
            affichage.tri.groupe = if par_type {
                Groupement::Type
            } else {
                Groupement::Aucun
            };
            p.poser_affichage(affichage);
        }
        Geste::Lot(rangs) => {
            // Une lecture ne rend un nom qu'une fois.
            let deja = p.dans_le_dossier(|d| d.iter().map(|e| e.nom.clone()).collect::<Vec<_>>());
            let mut lot = entrees(&rangs, "");
            lot.retain(|e| !deja.contains(&e.nom));
            trier(&mut lot, &p.du_dossier.tri);
            p.ajouter(lot);
            p.liste_changee();
        }
        Geste::Salve { partis, arrives } => {
            let arrivees = entrees(&arrives, "");
            let partis = entrees(&partis, "")
                .into_iter()
                .map(|e| Changement::Supprime(e.nom));
            let arrives = arrivees.iter().map(|e| Changement::Ajoute(e.nom.clone()));
            let changements = partis.chain(arrives).collect();
            p.changer(
                changements,
                arrivees.into_iter().map(|e| (e.nom.clone(), e)).collect(),
            );
        }
        Geste::Etage {
            technique,
            noms,
            fin,
        } => {
            let Some(recherche) = fictif.recherches.borrow_mut().pop() else {
                return;
            };
            let partout = recherche.demande.recherche.portee == Portee::Partout;
            let endroit = match (technique, partout) {
                (true, _) => Technique,
                (false, true) => Courant,
                (false, false) => SousDossiers,
            };
            let devant = match (technique, partout) {
                (true, true) => r"C:\Windows\",
                (true, false) => r"target\",
                (false, true) => r"D:\",
                (false, false) => r"sous\",
            };
            let trouvees = trouvees(&recherche, &noms, devant);
            recherche.rendre(endroit, trouvees.len() as u32, trouvees, fin);
            fictif.recherches.borrow_mut().push(recherche);
            recevoir_les_trouvailles(p, rx);
        }
        Geste::Sans => {
            if let Some(recherche) = fictif.recherches.borrow().last()
                && parcourus.0 != recherche.demande.generation
            {
                recherche.sans(Sans::EnChargement);
                *parcourus = (recherche.demande.generation, Vec::new());
            }
            recevoir_les_trouvailles(p, rx);
        }
        Geste::Parcours {
            technique,
            noms,
            fin,
        } => {
            let recherches = fictif.recherches.borrow();
            let suite = |r: &&RechercheRetenue| {
                r.demande.generation == parcourus.0 && r.demande.recherche.portee == Portee::Ici
            };
            let Some(recherche) = recherches.last().filter(suite) else {
                return;
            };
            let (devant, endroit) = match technique {
                true => (r"target\", Technique),
                false => (r"sous\", SousDossiers),
            };
            let mut lot = trouvees(recherche, &noms, devant);
            // Un parcours ne rend un nom qu'une fois.
            lot.retain(|e| parcourus.1.iter().all(|vu| vu.nom != e.nom));
            for entree in &mut lot {
                entree.endroit = endroit;
            }
            let attendue = p.cherche_encore();
            parcourus.1.extend(lot.iter().cloned());
            recherche.lot(lot);
            if fin {
                recherche.parcouru(BilanDuParcours::default());
            }
            recevoir_les_trouvailles(p, rx);
            if fin && attendue && p.resultats().is_some_and(|r| r.parcouru().is_some()) {
                // Rien de ce qu'on montrait avant lui ne reste, s'il ne l'a pas retrouvé.
                let etages = p.resultats().unwrap().etages().iter();
                let noms = |entrees: Vec<Entree>| {
                    let noms = entrees.into_iter().map(|e| e.nom);
                    noms.collect::<std::collections::BTreeSet<_>>()
                };
                let montres = etages.flat_map(|e| e.entrees.clone()).collect();
                assert_eq!(noms(montres), noms(parcourus.1.clone()));
            }
        }
        Geste::Caches(voir) => {
            crate::caches::montrer(voir);
            p.suivre_les_caches();
        }
        Geste::Relire(rangs) => {
            let mut dossier = entrees(&rangs, "");
            trier(&mut dossier, &p.du_dossier.tri);
            p.composer(Apport::Dossier(dossier));
            p.liste_changee();
        }
    }
}

/// Ce que la liste doit être, d'après le dossier et les étages.
fn attendue(p: &Panneau) -> Vec<Entree> {
    let mut entrees = p.dans_le_dossier(<[Entree]>::to_vec);
    if let Some(resultats) = p.resultats() {
        let Recherche { texte, portee, .. } = resultats.recherche();
        let motif = recif_core::texte::Motif::new(texte);
        entrees.retain(|e| {
            *portee == Portee::Ici
                && (motif.est_vide() || motif.trouve_dans(&e.nom_affiche(), &e.nom_affiche()))
        });
        entrees.extend(resultats.etages().iter().flat_map(|e| e.entrees.clone()));
    }
    entrees.sort_by(|a, b| recif_core::tri::comparer(a, b, &p.tri_montre()));
    entrees
}

#[test]
fn la_liste_est_toujours_celle_qu_on_referait() {
    let fictif = Rc::new(Fictif::default());
    fictif.retenir_les_recherches.set(true);
    exterieur::poser(Exterieur::Fictif(fictif.clone()));
    let essai = TestRunner::new(reglages(2000)).run(&vec(geste(), 1..14), |gestes| {
        fictif.recherches.take();
        crate::caches::montrer(false);
        let (mut p, rx) = panneau();
        let mut lignes: Vec<Entree> = Vec::new();
        let mut parcourus = Default::default();
        for geste in gestes {
            faire(&mut p, &fictif, &rx, &mut parcourus, geste);
            let attendue = attendue(&p);
            prop_assert_eq!(p.contenu().entrees().to_vec(), attendue);
            // Les écarts mènent les lignes déjà montrées au même endroit.
            rejouer(&mut lignes, &p)?;
            // Un étage ne garde rien que la recherche ne trouverait plus.
            for etage in p.resultats().map(Resultats::etages).unwrap_or_default() {
                let motif = recif_core::texte::Motif::new(&p.recherche().unwrap().texte);
                let trouve = |e: &Entree| {
                    motif.trouve_dans(&e.nom_affiche(), &e.nom.to_string_lossy())
                        && attr::est_montre(e.attributs, crate::caches::montres())
                };
                prop_assert!(etage.entrees.iter().all(trouve));
            }
        }
        Ok(())
    });
    essai.unwrap_or_else(|e| panic!("{e}"));
}

fn rejouer(lignes: &mut Vec<Entree>, p: &Panneau) -> Result<(), TestCaseError> {
    let ecarts = p.partage().borrow_mut().prendre_ecarts();
    let contenu = p.contenu();
    for ecart in ecarts {
        match ecart {
            Ecart::Tout => *lignes = contenu.entrees().to_vec(),
            Ecart::Retire(rang) => drop(lignes.remove(rang)),
            Ecart::Ajoute(rang) => lignes.insert(rang, Entree::default()),
            Ecart::Change(_) => {}
        }
    }
    // Les lignes arrivées ou changées se relisent à leur rang.
    prop_assert_eq!(lignes.len(), contenu.entrees().len());
    *lignes = contenu.entrees().to_vec();
    Ok(())
}
