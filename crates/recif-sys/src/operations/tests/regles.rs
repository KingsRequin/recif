//! Des suites d'opérations tirées au sort, sur de vrais fichiers : aucun contenu ne se perd, rien de ce
//! qu'une opération ne vise ne change, et les défaire une à une rend chaque arbre d'avant.
//!
//! Rien ne passe par la corbeille : supprimer efface pour de bon, et défaire une copie ou une création
//! efface ce qu'elle a fait au lieu de l'y mettre. Ce que l'appli fait d'opérations menées ensemble,
//! corbeille comprise, est essayé dans `app/src/actions/tests/au_hasard.rs`.

use std::cell::Cell;
use std::collections::BTreeMap;

use essais_par_regles::prelude::proptest::test_runner::{TestCaseError, TestRunner};
use essais_par_regles::prelude::*;

use super::*;

/// Chaque élément par son chemin depuis la racine ; `None` : un dossier.
type Arbre = BTreeMap<String, Option<String>>;

/// Les noms se croisent, à la casse près, entre fichiers et dossiers aussi.
const NOMS: [&str; 4] = ["a", "A", "b.txt", "b - Copie.txt"];

/// Les éléments se désignent par un rang, pris au tour parmi ceux qui sont là.
#[derive(Clone, Debug)]
enum Geste {
    Copier(Vec<usize>, usize),
    Deplacer(Vec<usize>, usize),
    Renommer(usize, usize),
    Creer(usize, usize, bool),
    Supprimer(usize),
}

fn geste() -> impl Strategy<Value = Geste> {
    let rang = 0..12_usize;
    let nom = 0..NOMS.len();
    prop_oneof![
        3 => (vec(rang.clone(), 1..4), rang.clone()).prop_map(|(q, vers)| Geste::Copier(q, vers)),
        4 => (vec(rang.clone(), 1..4), rang.clone()).prop_map(|(q, vers)| Geste::Deplacer(q, vers)),
        3 => (rang.clone(), nom.clone()).prop_map(|(q, nom)| Geste::Renommer(q, nom)),
        1 => (rang.clone(), nom, any::<bool>()).prop_map(|(d, nom, f)| Geste::Creer(d, nom, f)),
        1 => rang.prop_map(Geste::Supprimer),
    ]
}

fn lire(racine: &Path) -> Arbre {
    fn ajouter(arbre: &mut Arbre, racine: &Path, dossier: &Path) {
        for e in fs::read_dir(dossier).unwrap() {
            let chemin = e.unwrap().path();
            let nom = chemin.strip_prefix(racine).unwrap().to_str().unwrap();
            if chemin.is_dir() {
                arbre.insert(nom.to_owned(), None);
                ajouter(arbre, racine, &chemin);
            } else {
                arbre.insert(nom.to_owned(), Some(fs::read_to_string(&chemin).unwrap()));
            }
        }
    }
    let mut arbre = Arbre::new();
    ajouter(&mut arbre, racine, racine);
    arbre
}

/// Vrai si `chemin` est l'un des `elements`, ou dedans.
fn parmi(chemin: &str, elements: &[String]) -> bool {
    elements.iter().any(|e| Path::new(chemin).starts_with(e))
}

/// Tous les contenus, dans l'ordre, chacun autant de fois qu'il y est.
fn contenus<'a>(elements: impl Iterator<Item = (&'a String, &'a Option<String>)>) -> Vec<String> {
    let mut contenus: Vec<String> = elements.filter_map(|(_, c)| c.clone()).collect();
    contenus.sort();
    contenus
}

/// Ce geste sur cet arbre : sa demande, ce qu'elle vise, et si elle le retire de sa place.
fn demande(t: &Essai, arbre: &Arbre, geste: &Geste) -> Option<(Demande, Vec<String>, bool)> {
    let element = |rang: usize| arbre.keys().nth(rang % arbre.len().max(1)).cloned();
    let dossier = |rang: usize| {
        let dossiers = arbre.iter().filter(|(_, contenu)| contenu.is_none());
        let mut dossiers: Vec<&str> = dossiers.map(|(nom, _)| nom.as_str()).collect();
        dossiers.push("");
        t.racine.join(dossiers[rang % dossiers.len()])
    };
    // Une sélection n'a jamais un dossier avec ce qu'il contient.
    let elements = |rangs: &[usize]| {
        let mut choisis: Vec<String> = Vec::new();
        for nom in rangs.iter().filter_map(|&rang| element(rang)) {
            if !parmi(&nom, &choisis) {
                choisis.retain(|deja| !parmi(deja, std::slice::from_ref(&nom)));
                choisis.push(nom);
            }
        }
        choisis
    };
    let chemins = |noms: &[String]| noms.iter().map(|nom| t.chemin(nom)).collect();
    Some(match geste {
        Geste::Copier(quoi, vers) => {
            let quoi = elements(quoi);
            (copier(chemins(&quoi), &dossier(*vers)), quoi, false)
        }
        Geste::Deplacer(quoi, vers) => {
            let quoi = elements(quoi);
            let demande = Demande::Deplacer {
                sources: chemins(&quoi),
                dossier: dossier(*vers),
            };
            (demande, quoi, true)
        }
        Geste::Renommer(quoi, nom) => {
            let quoi = element(*quoi)?;
            let demande = Demande::Renommer {
                chemin: t.chemin(&quoi),
                nom: NOMS[*nom].into(),
            };
            (demande, vec![quoi], true)
        }
        Geste::Creer(dans, nom, est_dossier) => {
            let demande = Demande::Creer {
                dossier: dossier(*dans),
                nom: NOMS[*nom].into(),
                genre: if *est_dossier {
                    Genre::Dossier
                } else {
                    Genre::FichierTexte
                },
            };
            (demande, Vec::new(), false)
        }
        Geste::Supprimer(quoi) => {
            let quoi = vec![element(*quoi)?];
            let cibles = chemins(&quoi);
            (Demande::Supprimer { cibles }, quoi, true)
        }
    })
}

/// Le premier contenu dont `a` a plus d'exemplaires que `b`.
fn en_trop<'a>(a: &'a [String], b: &[String]) -> Option<&'a String> {
    let combien = |de: &[String], contenu: &String| de.iter().filter(|c| *c == contenu).count();
    (a.iter()).find(|contenu| combien(a, contenu) > combien(b, contenu))
}

/// Défait `faite` sans toucher à la corbeille.
fn defaire(t: &Essai, faite: &Faite) -> Bilan {
    t.faire(match inverse(faite) {
        Inverse::Corbeille(cibles) => Demande::Supprimer { cibles },
        autre => Demande::Inverse(autre),
    })
}

#[test]
fn aucune_suite_ne_perd_un_octet_et_la_defaire_rend_chaque_arbre() {
    let (faites, defaites) = (Cell::new(0_u32), Cell::new(0_u32));
    let suites = vec(geste(), 1..7);
    let essai = TestRunner::new(reglages(16)).run(&suites, |gestes| {
        let t = essai();
        t.fichier("a", "un");
        t.fichier("b.txt", "deux");
        t.fichier(r"d\a", "trois");
        t.fichier(r"d\e\b.txt", "quatre");
        t.dossier(r"d\vide");
        let mut arbre = lire(&t.racine);
        let mut a_defaire: Vec<(Arbre, Faite)> = Vec::new();
        for geste in &gestes {
            let Some((demande, vises, partent)) = demande(&t, &arbre, geste) else {
                continue;
            };
            let recit = format!("{demande:?}");
            let bilan = t.faire(demande);
            let apres = lire(&t.racine);

            // Ce que l'opération ne vise pas n'a pas bougé.
            for (nom, contenu) in &arbre {
                if !(partent && parmi(nom, &vises)) {
                    prop_assert_eq!(apres.get(nom), Some(contenu), "{} : {}", nom, &recit);
                }
            }
            // Aucun contenu de moins que voulu, ni de plus.
            let supprime = matches!(geste, Geste::Supprimer(_));
            let restent = arbre.iter().filter(|(n, _)| !supprime || !parmi(n, &vises));
            let mut attendus = contenus(restent);
            let la = contenus(apres.iter());
            // Ce que l'opération ajoute quand elle va à son bout.
            let en_plus = match geste {
                Geste::Copier(..) => contenus(arbre.iter().filter(|(n, _)| parmi(n, &vises))),
                Geste::Creer(_, _, false) => vec![String::new()],
                _ => Vec::new(),
            };
            if bilan.erreurs.is_empty() {
                attendus.extend(en_plus);
                attendus.sort();
                prop_assert_eq!(&la, &attendus, "{}", &recit);
                faites.set(faites.get() + 1);
            } else {
                // En route, elle peut n'avoir pas tout ajouté, ni tout supprimé : rien d'autre.
                prop_assert_eq!(en_trop(&attendus, &la), None, "perdu : {}", &recit);
                let mut possibles = [contenus(arbre.iter()), en_plus].concat();
                possibles.sort();
                prop_assert_eq!(en_trop(&la, &possibles), None, "en trop : {}", &recit);
            }

            if supprime {
                // Effacé pour de bon : on ne revient pas plus loin.
                a_defaire.clear();
            } else if let Some(faite) = bilan.faite {
                a_defaire.push((arbre, faite));
            } else {
                prop_assert_eq!(
                    &apres,
                    &arbre,
                    "rien à défaire, mais l'arbre a changé : {}",
                    &recit
                );
            }
            arbre = apres;
        }
        for (avant, faite) in a_defaire.iter().rev() {
            let bilan = defaire(&t, faite);
            if !bilan.erreurs.is_empty() || lire(&t.racine) != *avant {
                let arbre = lire(&t.racine);
                return Err(TestCaseError::fail(format!(
                    "{faite:?} défaite : {arbre:?} au lieu de {avant:?} ({:?})",
                    bilan.erreurs
                )));
            }
            defaites.set(defaites.get() + 1);
        }
        Ok(())
    });
    essai.unwrap_or_else(|e| panic!("{e}"));
    let (faites, defaites) = (faites.get(), defaites.get());
    assert!(
        faites > 20 && defaites > 20,
        "{faites} faites, {defaites} défaites"
    );
}
