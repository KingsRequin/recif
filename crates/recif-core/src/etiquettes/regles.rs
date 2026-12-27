//! Un dossier où Récif et d'autres programmes renomment au hasard : aucune couleur ne passe à un autre fichier, et
//! aucune ne se perd par la faute de Récif.

use essais_par_regles::prelude::*;

use super::*;

const NOMBRE: usize = 5;
const DOSSIER: &str = r"D:\d";
const MAINTENANT: i64 = 1_798_000_000_000;

/// Le fichier de numéro `i + 1` a le nom `noms[i]`.
struct Disque {
    noms: Vec<String>,
    /// Celle de chaque nom, comme sur NTFS quand un nom libéré est repris aussitôt.
    dates: HashMap<String, u64>,
    /// Chaque fichier garde plutôt la sienne, comme le peut un partage.
    dates_aux_fichiers: bool,
    numeros_surs: bool,
    /// Combien de noms neufs ont servi.
    neufs: usize,
}

impl Disque {
    fn nouveau(numeros_surs: bool, dates_aux_fichiers: bool) -> Self {
        let noms: Vec<String> = (0..NOMBRE).map(|i| format!("n{i}")).collect();
        let dates = (10..).zip(&noms).map(|(date, n)| (n.clone(), date));
        Self {
            dates: dates.collect(),
            noms,
            dates_aux_fichiers,
            numeros_surs,
            neufs: 0,
        }
    }

    fn vus(&self) -> Vec<Vu> {
        let fichiers = (1..).zip(&self.noms);
        let vus = fichiers.map(|(numero, nom)| Vu {
            nom: nom.into(),
            numero: self.numeros_surs.then_some(u128::from(numero)),
            creation: match self.dates_aux_fichiers {
                true => 9 + numero,
                false => self.dates[&nom.to_lowercase()],
            },
        });
        vus.collect()
    }

    /// Les mêmes noms, sur un autre disque.
    fn d_un_autre(&self) -> Vec<Vu> {
        let vus = self.vus().into_iter().map(|vu| Vu {
            numero: vu.numero.map(|numero| numero + 100),
            creation: vu.creation + 1000,
            ..vu
        });
        vus.collect()
    }

    fn renommer(&mut self, fichier: usize, nom: &str) {
        let date = self.dates[&self.noms[fichier].to_lowercase()];
        self.dates.entry(nom.to_lowercase()).or_insert(date);
        nom.clone_into(&mut self.noms[fichier]);
    }

    /// Le même nom dans l'autre casse, ou un nom qui n'a jamais servi.
    fn autre_nom(&mut self, fichier: usize, casse: bool) -> String {
        let nom = &self.noms[fichier];
        if casse {
            let majuscules = nom.to_uppercase();
            return match *nom == majuscules {
                true => nom.to_lowercase(),
                false => majuscules,
            };
        }
        self.neufs += 1;
        format!("m{}", self.neufs)
    }
}

#[derive(Debug, Clone)]
enum Geste {
    /// Chaque fichier prend le nom d'un autre, par deux étages ; le dossier se lit après certains.
    Permuter {
        ordre: Vec<usize>,
        lu_au_milieu: bool,
        lu_avant_de_suivre: bool,
        /// Un autre programme : Récif n'en sait rien. Ne se suit que par des numéros sûrs.
        ailleurs: bool,
    },
    /// Récif renomme un seul fichier, ou n'en change que la casse.
    Renommer {
        fichier: usize,
        casse: bool,
        lu_avant_de_suivre: bool,
    },
    /// La même lettre mène un moment à un autre disque.
    AutreDisque,
    Poser(usize, usize),
    Oter(usize),
    Lire,
}

fn geste() -> impl Strategy<Value = Geste> {
    let ordre = Just((0..NOMBRE).collect::<Vec<_>>()).prop_shuffle();
    prop_oneof![
        3 => (ordre, any::<bool>(), any::<bool>(), any::<bool>()).prop_map(|(ordre, lu_au_milieu, lu_avant_de_suivre, ailleurs)| {
            Geste::Permuter { ordre, lu_au_milieu, lu_avant_de_suivre, ailleurs }
        }),
        3 => (0..NOMBRE, 0..8_usize).prop_map(|(f, c)| Geste::Poser(f, c)),
        3 => (0..NOMBRE, any::<bool>(), any::<bool>()).prop_map(|(fichier, casse, lu_avant_de_suivre)| {
            Geste::Renommer { fichier, casse, lu_avant_de_suivre }
        }),
        1 => Just(Geste::AutreDisque),
        1 => (0..NOMBRE).prop_map(Geste::Oter),
        2 => Just(Geste::Lire),
    ]
}

fn cible(disque: &Disque, fichier: usize) -> Cible {
    let vu = &disque.vus()[fichier];
    Cible {
        chemin: Path::new(DOSSIER).join(&vu.nom),
        identite: vu.numero.map(|numero| (7, numero)),
        creation: vu.creation,
    }
}

fn lire(etiquettes: &mut Etiquettes, disque: &Disque) -> Vec<Option<Couleur>> {
    let volume = disque.numeros_surs.then_some(7);
    let lu = etiquettes.rapprocher(
        volume,
        Path::new(DOSSIER),
        &disque.vus(),
        &Sorts::new(),
        MAINTENANT,
    );
    let noms = disque.noms.iter();
    noms.map(|nom| lu.couleurs.get(&OsString::from(nom)).copied())
        .collect()
}

proptest::proptest! {
    #![proptest_config(reglages(400))]

    #[test]
    fn chaque_couleur_reste_a_son_fichier(numeros_surs: bool, dates_aux_fichiers: bool, gestes in vec(geste(), 1..12)) {
        let mut disque = Disque::nouveau(numeros_surs, dates_aux_fichiers);
        let mut etiquettes = Etiquettes::default();
        let mut attendues = vec![None; NOMBRE];
        for geste in gestes {
            match geste {
                Geste::Permuter { ordre, lu_au_milieu, lu_avant_de_suivre, ailleurs } => {
                    let avant = disque.noms.clone();
                    for fichier in 0..NOMBRE {
                        disque.renommer(fichier, &format!("~{fichier}"));
                    }
                    if lu_au_milieu {
                        lire(&mut etiquettes, &disque);
                    }
                    for fichier in 0..NOMBRE {
                        disque.renommer(fichier, &avant[ordre[fichier]]);
                    }
                    if lu_avant_de_suivre {
                        lire(&mut etiquettes, &disque);
                    }
                    if ailleurs && numeros_surs {
                        continue;
                    }
                    let chemin = |nom: &String| Path::new(DOSSIER).join(nom);
                    let paires: Vec<_> = (avant.iter().zip(&disque.noms))
                        .filter(|(a, b)| a != b)
                        .map(|(a, b)| (chemin(a), chemin(b)))
                        .collect();
                    etiquettes.suivre(&Deplacements::de(paires), MAINTENANT);
                }
                Geste::Renommer { fichier, casse, lu_avant_de_suivre } => {
                    let avant = Path::new(DOSSIER).join(&disque.noms[fichier]);
                    let nom = disque.autre_nom(fichier, casse);
                    disque.renommer(fichier, &nom);
                    if lu_avant_de_suivre {
                        lire(&mut etiquettes, &disque);
                    }
                    let paires = vec![(avant, Path::new(DOSSIER).join(&nom))];
                    etiquettes.suivre(&Deplacements::de(paires), MAINTENANT);
                }
                Geste::AutreDisque => {
                    // Une étiquette que Récif vient de déplacer irait au premier venu : il l'a revue avant.
                    lire(&mut etiquettes, &disque);
                    let volume = numeros_surs.then_some(8);
                    let vus = disque.d_un_autre();
                    let dossier = Path::new(DOSSIER);
                    let lu = etiquettes.rapprocher(volume, dossier, &vus, &Sorts::new(), MAINTENANT);
                    prop_assert_eq!(lu.couleurs, HashMap::new());
                    // Le sien revient, et se relit.
                    lire(&mut etiquettes, &disque);
                }
                Geste::Poser(fichier, couleur) => {
                    let couleur = Couleur::TOUS[couleur];
                    // On ne choisit que dans une liste lue.
                    lire(&mut etiquettes, &disque);
                    etiquettes.poser(&[cible(&disque, fichier)], Some(couleur), MAINTENANT);
                    attendues[fichier] = Some(couleur);
                }
                Geste::Oter(fichier) => {
                    lire(&mut etiquettes, &disque);
                    etiquettes.poser(&[cible(&disque, fichier)], None, MAINTENANT);
                    attendues[fichier] = None;
                }
                Geste::Lire => {
                    prop_assert_eq!(&lire(&mut etiquettes, &disque), &attendues);
                }
            }
        }
        prop_assert_eq!(&lire(&mut etiquettes, &disque), &attendues);
        let nombre = attendues.iter().flatten().count();
        prop_assert_eq!(etiquettes.toutes().len(), nombre, "aucune en double");
        prop_assert!(!etiquettes.toutes().iter().any(|e| e.place == Place::Prise), "tous les fichiers vivent");
        let relues = super::fichier::analyser(&serde_json::to_vec(&etiquettes).unwrap()).0;
        for etiquette in &mut etiquettes.toutes {
            etiquette.venue_de.clear();
        }
        prop_assert_eq!(relues, etiquettes);
    }
}
