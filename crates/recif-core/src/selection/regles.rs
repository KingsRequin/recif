//! Des suites de gestes tirées au sort, menées sur la sélection et sur un modèle : le modèle est une liste
//! qu'on relit en entier à chaque question, sans somme tenue à jour ni rang mémorisé.

use std::collections::BTreeSet;

use essais_par_regles::prelude::*;

use super::*;
use crate::rectangle::{ModeRectangle, Touche};

/// Ce que l'utilisateur, ou le dossier, fait. Un rang se prend parmi les éléments du moment.
#[derive(Clone, Debug)]
enum Geste {
    Clic {
        rang: usize,
        ctrl: bool,
        maj: bool,
    },
    Fleche {
        pas: isize,
        maj: bool,
    },
    Tout,
    ClicDansLeVide,
    /// De ce rang à cet autre, en sautant `hors` ; relâché, ou ramené avant sur d'autres rangs.
    Rectangle {
        de: usize,
        a: usize,
        hors: usize,
        mode: ModeRectangle,
        avant: Option<(usize, usize)>,
    },
    Arrivent {
        rangs: Vec<usize>,
    },
    /// Ce que fait le dossier.
    Ajoute {
        rang: usize,
        taille: u64,
        dossier: bool,
    },
    Part {
        rang: usize,
    },
    Grossit {
        rang: usize,
        de: u64,
    },
    Renomme {
        rang: usize,
    },
    Remplace {
        rang: usize,
        par: usize,
    },
    Retrie {
        graine: usize,
    },
}

fn geste() -> impl Strategy<Value = Geste> {
    let rang = || 0..12_usize;
    let mode = prop_oneof![
        Just(ModeRectangle::Remplacer),
        Just(ModeRectangle::Inverser),
        Just(ModeRectangle::Ajouter)
    ];
    prop_oneof![
        6 => (rang(), any::<bool>(), any::<bool>())
            .prop_map(|(rang, ctrl, maj)| Geste::Clic { rang, ctrl, maj }),
        3 => (-3..=3_isize, any::<bool>()).prop_map(|(pas, maj)| Geste::Fleche { pas, maj }),
        1 => Just(Geste::Tout),
        2 => Just(Geste::ClicDansLeVide),
        3 => (rang(), rang(), rang(), mode, proptest::option::of((rang(), rang())))
            .prop_map(|(de, a, hors, mode, avant)| Geste::Rectangle { de, a, hors, mode, avant }),
        1 => vec(rang(), 0..3).prop_map(|rangs| Geste::Arrivent { rangs }),
        1 => (rang(), 0..100_u64, any::<bool>())
            .prop_map(|(rang, taille, dossier)| Geste::Ajoute { rang, taille, dossier }),
        2 => rang().prop_map(|rang| Geste::Part { rang }),
        1 => (rang(), 1..100_u64).prop_map(|(rang, de)| Geste::Grossit { rang, de }),
        1 => rang().prop_map(|rang| Geste::Renomme { rang }),
        1 => (rang(), rang()).prop_map(|(rang, par)| Geste::Remplace { rang, par }),
        1 => (0..5_usize).prop_map(|graine| Geste::Retrie { graine }),
    ]
}

/// Un élément du modèle porte lui-même ce qu'on dit de lui.
#[derive(Clone, Debug)]
struct Element {
    nom: String,
    taille: u64,
    dossier: bool,
    choisi: bool,
}

/// Le dossier et la sélection, côte à côte avec ce qu'ils devraient être.
struct Partie {
    selection: Selection,
    elements: Vec<Element>,
    /// Les rangs du curseur et de l'ancre.
    curseur: Option<usize>,
    ancre: Option<usize>,
    noms: usize,
}

impl Partie {
    fn neuve(nombre: usize) -> Self {
        let mut partie = Self {
            selection: Selection::new(),
            elements: Vec::new(),
            curseur: None,
            ancre: None,
            noms: 0,
        };
        for i in 0..nombre {
            let element = partie.neuf(i as u64 * 7, i % 4 == 1);
            partie.elements.push(element);
        }
        partie
    }

    fn neuf(&mut self, taille: u64, dossier: bool) -> Element {
        self.noms += 1;
        Element {
            nom: format!("e{}", self.noms),
            taille,
            dossier,
            choisi: false,
        }
    }

    fn liste(&self) -> Vec<Entree> {
        let entree = |e: &Element| Entree {
            nom: e.nom.clone().into(),
            taille: e.taille,
            est_dossier: e.dossier,
            ..Entree::default()
        };
        self.elements.iter().map(entree).collect()
    }

    fn choisir_seulement(&mut self, choisi: impl Fn(usize, bool) -> bool) {
        for (i, e) in self.elements.iter_mut().enumerate() {
            e.choisi = choisi(i, e.choisi);
        }
    }

    fn clic(&mut self, rang: usize, ctrl: bool, maj: bool) {
        if maj {
            let ancre = self.ancre.unwrap_or(rang);
            let plage = ancre.min(rang)..=ancre.max(rang);
            self.choisir_seulement(|i, avant| plage.contains(&i) || (ctrl && avant));
            self.ancre = Some(ancre);
        } else {
            self.choisir_seulement(|i, avant| {
                if ctrl {
                    avant != (i == rang)
                } else {
                    i == rang
                }
            });
            self.ancre = Some(rang);
        }
        self.curseur = Some(rang);
    }

    /// L'élément de ce rang s'en va : le curseur et l'ancre restent sur le leur ; s'ils étaient sur
    /// lui, ils passent à celui qui prend sa place.
    fn part(&mut self, parti: usize) {
        self.elements.remove(parti);
        let restent = self.elements.len();
        for repere in [&mut self.curseur, &mut self.ancre] {
            *repere = repere.and_then(|rang| {
                let rang = if rang > parti { rang - 1 } else { rang };
                Some(rang.min(restent.checked_sub(1)?))
            });
        }
    }

    /// Range la liste autrement : chacun suit son élément.
    fn retrier(&mut self, graine: usize) {
        let ordre = |i: usize| (i * 7 + graine) % 11;
        let mut rangs: Vec<usize> = (0..self.elements.len()).collect();
        rangs.sort_by_key(|&i| (ordre(i), i));
        self.elements = rangs.iter().map(|&i| self.elements[i].clone()).collect();
        for repere in [&mut self.curseur, &mut self.ancre] {
            *repere = repere.and_then(|rang| rangs.iter().position(|&i| i == rang));
        }
    }

    fn jouer(&mut self, geste: &Geste) {
        let liste = self.liste();
        let nombre = liste.len();
        // Le seul geste qu'un dossier vide permet encore.
        if nombre == 0 && !matches!(geste, Geste::Ajoute { .. } | Geste::ClicDansLeVide) {
            return;
        }
        match *geste {
            Geste::Clic { rang, ctrl, maj } => {
                let rang = rang % nombre;
                self.selection
                    .cliquer(&liste, rang, Modificateurs { ctrl, maj });
                self.clic(rang, ctrl, maj);
            }
            Geste::Fleche { pas, maj } => {
                let rang = (self.curseur.unwrap_or(0)).saturating_add_signed(pas);
                self.selection.aller_a(&liste, rang, maj);
                self.clic(rang.min(nombre - 1), false, maj);
            }
            Geste::Tout => {
                self.selection.tout(&liste);
                self.choisir_seulement(|_, _| true);
                (self.ancre, self.curseur) = (Some(0), Some(nombre - 1));
            }
            Geste::ClicDansLeVide => {
                self.selection.vider();
                self.choisir_seulement(|_, _| false);
            }
            Geste::Rectangle {
                de,
                a,
                hors,
                mode,
                avant,
            } => {
                let depart = self.selection.clone();
                if let Some((de, a)) = avant {
                    let (touche, _) = touche(de % nombre, a % nombre, nombre);
                    (self.selection).appliquer_rectangle(&depart, &liste, &touche, mode);
                }
                let (de, a) = (de % nombre, a % nombre);
                let (touche, touches) = touche(de, a, hors);
                (self.selection).appliquer_rectangle(&depart, &liste, &touche, mode);
                self.choisir_seulement(|i, avant| match mode {
                    ModeRectangle::Remplacer => touches.contains(&i),
                    ModeRectangle::Inverser => avant != touches.contains(&i),
                    ModeRectangle::Ajouter => avant || touches.contains(&i),
                });
                if touche.bouts.is_some() {
                    (self.ancre, self.curseur) = (Some(de), Some(a));
                }
            }
            Geste::Arrivent { ref rangs } => {
                self.selection.choisir_ces(&liste, rangs);
                let valables: Vec<usize> = rangs.iter().copied().filter(|&i| i < nombre).collect();
                if let Some(&premier) = valables.first() {
                    self.choisir_seulement(|i, _| valables.contains(&i));
                    (self.ancre, self.curseur) = (Some(premier), Some(premier));
                }
            }
            Geste::Ajoute {
                rang,
                taille,
                dossier,
            } => {
                let rang = rang % (nombre + 1);
                let element = self.neuf(taille, dossier);
                self.elements.insert(rang, element);
                for repere in [&mut self.curseur, &mut self.ancre].into_iter().flatten() {
                    *repere += usize::from(*repere >= rang);
                }
            }
            Geste::Part { rang } => self.part(rang % nombre),
            Geste::Grossit { rang, de } => self.elements[rang % nombre].taille += de,
            Geste::Renomme { rang } => {
                let nouveau = self.neuf(0, false).nom;
                let ancien = std::mem::replace(&mut self.elements[rang % nombre].nom, nouveau);
                let nouveau = &self.elements[rang % nombre].nom;
                (self.selection).renommer(OsStr::new(&ancien), OsStr::new(nouveau));
            }
            Geste::Remplace { rang, par } => {
                let (rang, par) = (rang % nombre, par % nombre);
                if rang == par {
                    return;
                }
                // `par` prend le nom de `rang`, qui s'en va : choisi s'ils l'étaient, l'un ou l'autre.
                let (nom, choisi) = (self.elements[rang].nom.clone(), self.elements[rang].choisi);
                let ancien = std::mem::replace(&mut self.elements[par].nom, nom.clone());
                self.elements[par].choisi |= choisi;
                for repere in [&mut self.curseur, &mut self.ancre] {
                    if *repere == Some(rang) {
                        *repere = Some(par);
                    }
                }
                self.part(rang);
                (self.selection).renommer(OsStr::new(&ancien), OsStr::new(&nom));
            }
            Geste::Retrie { graine } => self.retrier(graine),
        }
        if matches!(
            geste,
            Geste::Ajoute { .. }
                | Geste::Part { .. }
                | Geste::Grossit { .. }
                | Geste::Renomme { .. }
                | Geste::Remplace { .. }
                | Geste::Retrie { .. }
        ) {
            self.selection.retirer_absents(&self.liste());
        }
    }

    /// Tout ce que la sélection dit d'elle-même.
    fn verifier(&self, avant: (u64, &[(String, bool)])) {
        let liste = self.liste();
        let s = &self.selection;
        let choisis: Vec<&Element> = self.elements.iter().filter(|e| e.choisi).collect();
        let noms: Vec<OsString> = choisis.iter().map(|e| e.nom.clone().into()).collect();
        let lus: Vec<OsString> = s.choisies(&liste).map(|e| e.nom.clone()).collect();
        assert_eq!(lus, noms, "les choisis");
        assert_eq!(s.noms().len(), noms.len(), "aucun nom hors de la liste");
        assert_eq!(s.curseur(&liste), self.curseur, "le curseur");
        assert_eq!(position(&liste, &s.ancre), self.ancre, "l'ancre");

        // Un dossier de 0 octet a une taille inconnue.
        let connues: Vec<u64> = (choisis.iter())
            .filter(|e| !e.dossier || e.taille > 0)
            .map(|e| e.taille)
            .collect();
        let taille = (!connues.is_empty()).then(|| connues.iter().sum::<u64>());
        assert_eq!(s.bilan(), (choisis.len(), taille), "le bilan");
        let dossiers = choisis.iter().filter(|e| e.dossier).count();
        assert_eq!(s.dossiers_choisis(), dossiers, "les dossiers");

        // Entrée n'agit que sur un élément choisi (R912), celui du curseur d'abord ; seul choisi, il
        // s'ouvre où que soit le curseur.
        let choisi = |rang: usize| self.elements[rang].choisi;
        match s.a_ouvrir(&liste) {
            Some(rang) => assert!(
                choisi(rang) && (self.curseur == Some(rang) || choisis.len() == 1),
                "Entrée ouvre {}, choisis : {noms:?}",
                self.elements[rang].nom
            ),
            None => assert!(
                choisis.len() != 1 && !self.curseur.is_some_and(choisi),
                "Entrée n'ouvre rien, choisis : {noms:?}"
            ),
        }

        // La révision change avec le choix, et seulement avec lui : l'aperçu s'y fie (R307). Un choix
        // refait à l'identique peut la changer, pas l'inverse.
        let (revision, choix) = avant;
        assert!(
            self.choix() == choix || s.revision() != revision,
            "un autre choix sous la même révision"
        );
    }

    /// Les noms choisis, et si chacun est un dossier.
    fn choix(&self) -> Vec<(String, bool)> {
        let choisis = self.elements.iter().filter(|e| e.choisi);
        let choix: BTreeSet<(String, bool)> = choisis.map(|e| (e.nom.clone(), e.dossier)).collect();
        choix.into_iter().collect()
    }
}

/// Un rectangle tiré de `de` à `a`, sans toucher `hors` s'il est entre les deux : ses plages, et ce
/// qu'elles contiennent.
fn touche(de: usize, a: usize, hors: usize) -> (Touche, BTreeSet<usize>) {
    let mut touches: BTreeSet<usize> = (de.min(a)..=de.max(a)).collect();
    if hors != de && hors != a {
        touches.remove(&hors);
    }
    let touche = Touche {
        rangs: touches.iter().map(|&rang| rang..rang + 1).collect(),
        bouts: Some((de, a)),
    };
    (touche, touches)
}

proptest! {
    #![proptest_config(reglages(2000))]

    #[test]
    fn la_selection_suit_le_modele(nombre in 0..8_usize, gestes in vec(geste(), 1..30)) {
        let mut partie = Partie::neuve(nombre);
        for geste in &gestes {
            let (revision, choix) = (partie.selection.revision(), partie.choix());
            partie.jouer(geste);
            partie.verifier((revision, &choix));
        }
    }
}
