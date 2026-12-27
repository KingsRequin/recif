//! Des salves tirées au sort sur un disque en mémoire : ce que montre la vue à plat à la fin est ce que
//! donnerait une lecture complète, ou une relecture est demandée.

use std::cell::Cell;
use std::collections::BTreeSet;

use essais_par_regles::prelude::proptest::test_runner::{TestCaseError, TestRunner};
use essais_par_regles::prelude::*;
use recif_sys::liste::BilanAPlat;

use super::disque::{Disque, Geste, Noeud, dedans, geste};
use super::*;
use crate::panneau::surveillance::Salve;

/// Des gestes, puis la salve qui les dit ; `lue_tard` : relue quand la suivante est déjà faite.
#[derive(Clone, Debug)]
struct Tour {
    gestes: Vec<Geste>,
    lue_tard: bool,
}

fn tours() -> impl Strategy<Value = Vec<Tour>> {
    let tour = (vec(geste(), 1..6), any::<bool>());
    vec(
        tour.prop_map(|(gestes, lue_tard)| Tour { gestes, lue_tard }),
        1..5,
    )
}

/// Le disque après chaque tour (le premier : avant tous), et les salves.
fn derouler(depart: &[Geste], tours: &[Tour]) -> (Vec<Disque>, Vec<Salve>) {
    let mut disque = Disque::default();
    for geste in depart {
        disque.faire(geste);
    }
    let mut disques = vec![disque.clone()];
    let mut dits = Vec::new();
    for tour in tours {
        dits.push(tour.gestes.iter().flat_map(|g| disque.faire(g)).collect());
        disques.push(disque.clone());
    }
    let salves = (dits.into_iter().zip(tours).enumerate())
        .map(|(i, (dits, tour)): (usize, (Vec<Changement>, _))| {
            let lu = (i + 1 + usize::from(tour.lue_tard)).min(tours.len());
            let lus = disques[lu].relire(&dits);
            (dits, lus)
        })
        .collect();
    (disques, salves)
}

/// La fin d'une lecture à plat de `disque`.
fn lire(p: &mut Panneau, disque: &Disque) {
    let (mut entrees, dossiers) = disque.lecture();
    trier(&mut entrees, &p.tri());
    p.contenu.borrow_mut().remplacer(entrees);
    let mut a_plat = crate::panneau::a_plat::APlat::default();
    let bilan = BilanAPlat {
        dossiers,
        ..BilanAPlat::default()
    };
    a_plat.lu(Some(bilan), Duration::ZERO);
    p.a_plat = Some(a_plat);
}

/// La vue montre ce qu'une lecture complète de `disque` rendrait, dans le même ordre.
fn comme_une_lecture(p: &Panneau, disque: &Disque) -> Result<(), TestCaseError> {
    let (mut attendues, dossiers) = disque.lecture();
    trier(&mut attendues, &p.tri());
    let montre = |entrees: &[Entree]| -> Vec<(OsString, u64)> {
        entrees.iter().map(|e| (e.nom.clone(), e.taille)).collect()
    };
    prop_assert_eq!(montre(p.contenu().entrees()), montre(&attendues));
    prop_assert_eq!(&p.bilan_a_plat().unwrap().dossiers, &dossiers);
    Ok(())
}

/// Les salves arrivées pendant la lecture s'appliquent à sa fin, réunies ; les autres une à une.
#[test]
fn des_salves_donnent_la_liste_d_une_lecture_complete() {
    let (comparees, relues) = (Cell::new(0_u32), Cell::new(0_u32));
    let suites = (vec(geste(), 0..15), tours(), 0..5_usize, 0..5_usize);
    let essai = TestRunner::new(reglages(3000)).run(&suites, |(depart, tours, lue, apres)| {
        let (disques, mut salves) = derouler(&depart, &tours);
        // La lecture voit le disque du tour `lue`, et finit après la salve `fin`.
        let lue = lue.min(salves.len());
        let fin = (lue + apres).min(salves.len());
        let (mut p, _rx) = panneau();
        lire(&mut p, &disques[lue]);
        let suite = salves.split_off(fin);
        for (changements, lus) in salves {
            p.suivi.differer(changements, lus);
        }
        let Apres::Appliquer(reunies) = p.suivi.apres_lecture() else {
            return Err(TestCaseError::fail(
                "trop peu de changements pour tout relire",
            ));
        };
        for (changements, lus) in std::iter::once(reunies).chain(suite) {
            p.changer(changements, lus);
        }
        if p.relecture_attendue() {
            relues.set(relues.get() + 1);
            return Ok(());
        }
        comparees.set(comparees.get() + 1);
        comme_une_lecture(&p, disques.last().unwrap())
    });
    essai.unwrap_or_else(|e| panic!("{e}"));
    // Sans relecture assez souvent : sinon, l'essai ne dirait rien des salves.
    let (comparees, relues) = (comparees.get(), relues.get());
    assert!(
        comparees * 4 > relues && relues > 0,
        "{comparees} listes comparées, {relues} à relire"
    );
}

/// Les fichiers choisis d'un disque, suivis à travers les gestes.
struct Choix {
    /// Ceux qui étaient choisis, et ceux qui en remplacent un : ils arrivent sous un nom que Windows a
    /// dit supprimé, comme quand un programme enregistre (il renomme son fichier par-dessus l'ancien, ou
    /// l'efface d'abord ; Windows dit les deux de la même façon). Un nom laissé par un renommage n'en est
    /// pas un : celui qui le prend est un autre fichier.
    permis: BTreeSet<u64>,
    /// Les choisis que rien n'a déplacés ni effacés.
    intacts: BTreeSet<u64>,
    /// Les noms de choisis que Windows a dits supprimés.
    supprimes: BTreeSet<String>,
}

impl Choix {
    fn suivre(&mut self, avant: &Disque, dits: &[Changement], apres: &Disque) {
        for (nom, noeud) in &avant.noeuds {
            if let Noeud::Fichier { lequel, .. } = noeud
                && apres.fichier(nom) != Some(*lequel)
            {
                self.intacts.remove(lequel);
                // Parti avec son dossier, dont seul le nom est dit, il ne laisse son choix à personne.
                let supprime = (dits.iter())
                    .any(|c| matches!(c, Changement::Supprime(n) if n == nom.as_str()));
                if self.permis.contains(lequel) && supprime {
                    self.supprimes.insert(nom.clone());
                }
            }
        }
        // La place d'un fichier supprimé suit son dossier renommé, ou ce qui a repris son nom : rien ne
        // dit si c'était un fichier ou un dossier.
        for c in dits {
            if let Changement::Renomme { ancien, nouveau } = c {
                let (ancien, nouveau) = (ancien.to_str().unwrap(), nouveau.to_str().unwrap());
                let suivent = self
                    .supprimes
                    .iter()
                    .filter(|nom| *nom == ancien || dedans(nom, ancien));
                let suivis: Vec<String> = suivent
                    .map(|nom| format!("{nouveau}{}", &nom[ancien.len()..]))
                    .collect();
                self.supprimes.extend(suivis);
            }
        }
        for nom in &self.supprimes {
            self.permis.extend(apres.fichier(nom));
        }
    }
}

/// Deux dossiers aux mêmes fichiers, puis quelques gestes au hasard : ce qu'il faut pour que des noms se
/// reprennent.
fn depart_du_choix() -> impl Strategy<Value = Vec<Geste>> {
    let cree = |dans, nom, dossier| Geste::Cree { dans, nom, dossier };
    let dossiers = [cree(0, 0, true), cree(1, 1, true)];
    let fichiers = [0, 1]
        .into_iter()
        .flat_map(move |d| [cree(d, 0, false), cree(d, 1, false)]);
    let debut: Vec<Geste> = dossiers.into_iter().chain(fichiers).collect();
    vec(geste(), 0..4).prop_map(move |suite| [debut.clone(), suite].concat())
}

#[test]
fn le_choix_ne_passe_jamais_d_un_fichier_a_un_autre() {
    let gardes = Cell::new(0_usize);
    // `retenu` : le choix d'avant un appui, que la salve trouve retenu et qu'Échap rend ensuite.
    let suites = (
        depart_du_choix(),
        vec(geste(), 1..8),
        any::<u16>(),
        any::<bool>(),
    );
    let essai = TestRunner::new(reglages(3000)).run(&suites, |(depart, gestes, masque, retenu)| {
        let mut disque = Disque::default();
        for geste in &depart {
            disque.faire(geste);
        }
        let (mut p, _rx) = panneau();
        lire(&mut p, &disque);
        let choisis_au_depart: Vec<String> = (noms(&p).into_iter().enumerate())
            .filter(|(i, _)| masque >> (i % 16) & 1 == 1)
            .map(|(_, nom)| nom)
            .collect();
        let refs: Vec<&str> = choisis_au_depart.iter().map(String::as_str).collect();
        choisir(&mut p, &refs);
        if retenu {
            p.retenir_le_choix();
            p.vider_le_choix();
        }
        let lesquels: BTreeSet<u64> = refs.iter().filter_map(|n| disque.fichier(n)).collect();
        let mut choix = Choix {
            permis: lesquels.clone(),
            intacts: lesquels,
            supprimes: BTreeSet::new(),
        };
        let mut dits = Vec::new();
        for geste in &gestes {
            let avant = disque.clone();
            let neufs = disque.faire(geste);
            choix.suivre(&avant, &neufs, &disque);
            dits.extend(neufs);
        }
        let lus = disque.relire(&dits);
        p.changer(dits, lus);
        if retenu {
            p.contenu.borrow_mut().rendre_le_choix_retenu();
        }
        let choisis = choisis(&p);
        for nom in &choisis {
            // Un nom qui n'est plus sur le disque attend la relecture.
            if let Some(lequel) = disque.fichier(nom) {
                prop_assert!(choix.permis.contains(&lequel), "{} n'était pas choisi", nom);
            }
        }
        for nom in disque.noeuds.keys() {
            if (disque.fichier(nom)).is_some_and(|lequel| choix.intacts.contains(&lequel)) {
                prop_assert!(choisis.contains(nom), "{} n'est plus choisi", nom);
                gardes.set(gardes.get() + 1);
            }
        }
        Ok(())
    });
    essai.unwrap_or_else(|e| panic!("{e}"));
    assert!(gardes.get() > 0, "aucun choix gardé");
}
