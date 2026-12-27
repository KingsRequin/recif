//! Le journal d'annulation de Ctrl+Z : ce qui a été fait, et comment le défaire. Logique pure,
//! aucun accès au disque ni à Windows.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::chemin::CleDeChemin;
use crate::citation::citer;
use crate::distant::LieuDistant;
use crate::format::elements;

mod journal;

pub use journal::{Entree, Journal};

/// Un élément mis à la corbeille : d'où il vient, et son nom d'analyse dans la corbeille (tel
/// que le relève la couche Windows), qui permet de le retrouver et de le restaurer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ALaCorbeille {
    pub origine: PathBuf,
    pub dans_la_corbeille: PathBuf,
}

/// Ce qu'une opération a réellement fait (et non ce qu'elle devait faire).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Faite {
    Copie {
        copies: Vec<PathBuf>,
    },
    /// Une archive créée, ou ce qui est sorti d'elle : comme une copie, sous un autre nom.
    Archive {
        extraction: bool,
        arrivees: Vec<PathBuf>,
    },
    /// Chaque couple est `(avant, après)`.
    Deplacement {
        paires: Vec<(PathBuf, PathBuf)>,
    },
    Renommage {
        avant: PathBuf,
        apres: PathBuf,
    },
    /// Plusieurs éléments renommés ensemble (R1715) ; chaque couple est `(avant, après)`. Un nom peut avoir passé
    /// de l'un à l'autre : les deux listes se croisent alors.
    RenommageEnLot {
        paires: Vec<(PathBuf, PathBuf)>,
    },
    Creation {
        chemin: PathBuf,
    },
    Corbeille {
        elements: Vec<ALaCorbeille>,
    },
    /// Des éléments sortis de la corbeille, à leur origine ou ailleurs ; chaque couple est `(contenu $R…,
    /// arrivée)`. Le contenu a perdu sa fiche : il ne se remet pas à sa place, il se jette de nouveau.
    Restauration {
        paires: Vec<(PathBuf, PathBuf)>,
    },
    /// Des éléments renommés, ou déplacés sur place, chez un hôte distant ; chaque couple est `(avant, après)`.
    RenommageDistant {
        paires: Vec<(LieuDistant, LieuDistant)>,
    },
}

/// Ce qu'il faut faire pour défaire une opération. Le cœur ne vérifie pas le disque : avant
/// d'appliquer un inverse, l'appelant contrôle que les chemins existent encore et sont bien ceux
/// d'origine, sinon il refuse avec un avis.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Inverse {
    /// Mettre à la corbeille ces chemins.
    Corbeille(Vec<PathBuf>),
    /// Déplacer, chaque couple étant `(de, vers)` en chemins complets.
    Deplacer(Vec<(PathBuf, PathBuf)>),
    /// Rendre leur nom à des éléments renommés en lot, chaque couple étant `(de, vers)` en chemins complets.
    RenommerEnLot { paires: Vec<(PathBuf, PathBuf)> },
    /// Restaurer ces éléments de la corbeille.
    Restaurer(Vec<ALaCorbeille>),
    /// Rendre leur place à des éléments distants, chaque couple étant `(de, vers)`. Un nom repris depuis se refuse, il ne
    /// s'écrase pas (R2218).
    RenommageDistant {
        paires: Vec<(LieuDistant, LieuDistant)>,
    },
}

/// L'inverse d'une opération faite.
pub fn inverse(faite: &Faite) -> Inverse {
    match faite {
        Faite::Copie { copies: arrivees } | Faite::Archive { arrivees, .. } => {
            Inverse::Corbeille(arrivees.clone())
        }
        Faite::Creation { chemin } => Inverse::Corbeille(vec![chemin.clone()]),
        Faite::Deplacement { paires } => Inverse::Deplacer(a_l_envers(paires)),
        Faite::RenommageEnLot { paires } => Inverse::RenommerEnLot {
            paires: a_l_envers(paires),
        },
        Faite::Renommage { avant, apres } => {
            Inverse::Deplacer(vec![(apres.clone(), avant.clone())])
        }
        Faite::Corbeille { elements } => Inverse::Restaurer(elements.clone()),
        // À rebours : ce qui est revenu dans un dossier du même lot se jette avant lui, et garde sa propre fiche.
        Faite::Restauration { paires } => {
            let arrivees = paires.iter().rev().map(|(_, arrivee)| arrivee.clone());
            Inverse::Corbeille(arrivees.collect())
        }
        Faite::RenommageDistant { paires } => Inverse::RenommageDistant {
            paires: a_l_envers(paires),
        },
    }
}

/// Chaque couple, l'arrivée d'abord.
fn a_l_envers<T: Clone>(paires: &[(T, T)]) -> Vec<(T, T)> {
    let inverses = paires.iter();
    inverses
        .map(|(avant, apres)| (apres.clone(), avant.clone()))
        .collect()
}

fn nom_du_chemin(chemin: &Path) -> String {
    chemin
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

/// L'article défini d'un nom : il s'accorde au nom, et se contracte après « de ».
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Article {
    /// Masculin singulier : « le », « du ».
    Le,
    /// Féminin singulier : « la », « de la ».
    La,
    /// Singulier devant une voyelle ou un h muet : « l' », « de l' ».
    Elide,
    /// Pluriel : « les », « des ».
    Les,
}

impl Article {
    /// L'article devant son nom, espace comprise s'il en faut une : « le », « l' ».
    fn devant(self) -> &'static str {
        match self {
            Article::Le => "le ",
            Article::La => "la ",
            Article::Elide => "l'",
            Article::Les => "les ",
        }
    }

    /// Le même après « de » : « du », « de la », « de l' », « des ».
    fn apres_de(self) -> &'static str {
        match self {
            Article::Le => "du ",
            Article::La => "de la ",
            Article::Elide => "de l'",
            Article::Les => "des ",
        }
    }
}

/// Ce que l'opération a fait : un nom et son article, pour l'écrire seul (« la copie de
/// 3 éléments ») ou après « de » (« Annulation du déplacement de 1 élément »).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Libelle {
    pub article: Article,
    /// Le nom et son complément, sans article : « copie de 3 éléments ».
    pub nom: String,
}

impl Libelle {
    /// Au complément d'« Annuler » ou d'« Annulé : » : « la copie de 3 éléments ».
    pub fn defini(&self) -> String {
        format!("{}{}", self.article.devant(), self.nom)
    }

    /// Après « de », l'article contracté : « du déplacement de 1 élément ».
    pub fn apres_de(&self) -> String {
        format!("{}{}", self.article.apres_de(), self.nom)
    }
}

/// Ce que l'opération a fait : « la copie de 3 éléments », « le renommage de « a.txt » ».
pub fn libelle(faite: &Faite) -> Libelle {
    let (article, nom) = match faite {
        Faite::Copie { copies } => (Article::La, format!("copie de {}", elements(copies.len()))),
        Faite::Archive {
            extraction,
            arrivees,
        } => {
            let quoi = match &arrivees[..] {
                [seule] => citer(&nom_du_chemin(seule)),
                _ => elements(arrivees.len()),
            };
            match extraction {
                true => (Article::Elide, format!("extraction de {quoi}")),
                false => (Article::La, format!("compression de {quoi}")),
            }
        }
        Faite::Deplacement { paires } => (
            Article::Le,
            format!("déplacement de {}", elements(paires.len())),
        ),
        Faite::Renommage { avant, .. } => (
            Article::Le,
            format!("renommage de {}", citer(&nom_du_chemin(avant))),
        ),
        Faite::RenommageEnLot { paires } => (
            Article::Le,
            format!("renommage de {}", elements(paires.len())),
        ),
        Faite::Creation { chemin } => (
            Article::La,
            format!("création de {}", citer(&nom_du_chemin(chemin))),
        ),
        Faite::Corbeille { elements: e } => {
            (Article::La, format!("suppression de {}", elements(e.len())))
        }
        Faite::Restauration { paires } => (
            Article::La,
            format!("restauration de {}", elements(paires.len())),
        ),
        Faite::RenommageDistant { paires } => {
            let sur_place = |(avant, apres): &(LieuDistant, LieuDistant)| {
                avant.chemin.parent() == apres.chemin.parent()
            };
            let geste = match paires.iter().all(sur_place) {
                true => "renommage",
                false => "déplacement",
            };
            let quoi = match &paires[..] {
                [(avant, _)] if geste == "renommage" => {
                    let nom = avant.chemin.nom();
                    citer(&nom.map_or_else(String::new, |nom| nom.affiche()))
                }
                _ => elements(paires.len()),
            };
            (Article::Le, format!("{geste} de {quoi}"))
        }
    };
    Libelle { article, nom }
}

impl Faite {
    /// Ce qui reste à défaire quand l'inverse n'a pas tout fait : ce qui est encore là d'où il le
    /// prend, `restes` (pour la corbeille, le nom de l'élément dans la corbeille). `None` si rien. Aucun chemin de ce PC
    /// ne dit ce qui reste chez un hôte : voir [`Essai::restes_distants`].
    pub fn reste(self, restes: &[PathBuf]) -> Option<Self> {
        self.reste_partout(restes, &[])
    }

    fn reste_partout(
        mut self,
        restes: &[PathBuf],
        restes_distants: &[LieuDistant],
    ) -> Option<Self> {
        let restes = cles(restes);
        let a_defaire = |chemin: &Path| restes.contains(&CleDeChemin::de(chemin));
        match &mut self {
            Faite::Copie { copies: arrivees } | Faite::Archive { arrivees, .. } => {
                arrivees.retain(|c| a_defaire(c));
            }
            Faite::Deplacement { paires }
            | Faite::RenommageEnLot { paires }
            | Faite::Restauration { paires } => {
                paires.retain(|(_, apres)| a_defaire(apres));
            }
            Faite::Corbeille { elements } => elements.retain(|e| a_defaire(&e.dans_la_corbeille)),
            Faite::RenommageDistant { paires } => {
                let restes: HashSet<_> = restes_distants.iter().collect();
                paires.retain(|(_, apres)| restes.contains(apres));
            }
            Faite::Renommage { apres: ici, .. } | Faite::Creation { chemin: ici } => {
                return a_defaire(ici).then_some(self);
            }
        }
        (!self.est_vide()).then_some(self)
    }

    /// Les couples d'un déplacement, ou d'un renommage en lot, dont l'élément est entièrement parti d'où il était ;
    /// `restes` : ce qui y est encore, en entier ou en partie.
    pub fn partis(&self, restes: &[PathBuf]) -> Vec<&(PathBuf, PathBuf)> {
        let (Faite::Deplacement { paires }
        | Faite::RenommageEnLot { paires }
        | Faite::Restauration { paires }) = self
        else {
            return Vec::new();
        };
        let restes = cles(restes);
        (paires.iter())
            .filter(|(avant, _)| !restes.contains(&CleDeChemin::de(avant)))
            .collect()
    }

    /// Vrai si rien n'a été fait : une telle opération ne s'inscrit pas.
    fn est_vide(&self) -> bool {
        self.nombre() == 0
    }

    /// Combien d'éléments il y a à défaire.
    fn nombre(&self) -> usize {
        match self {
            Faite::Copie { copies: arrivees } | Faite::Archive { arrivees, .. } => arrivees.len(),
            Faite::Deplacement { paires }
            | Faite::RenommageEnLot { paires }
            | Faite::Restauration { paires } => paires.len(),
            Faite::Corbeille { elements } => elements.len(),
            Faite::RenommageDistant { paires } => paires.len(),
            Faite::Renommage { .. } | Faite::Creation { .. } => 1,
        }
    }
}

/// Une opération du journal, à défaire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AAnnuler {
    pub faite: Faite,
    /// Le dernier échec à la défaire n'a rien ramené, et rien n'est revenu depuis.
    deja_ratee: bool,
}

/// Comment l'inverse d'une opération a fini.
#[derive(Clone, Copy, Debug)]
pub struct Essai<'a> {
    /// L'utilisateur l'a arrêté.
    pub arrete: bool,
    /// Au moins un élément est revenu, même au fond d'un dossier qui ne l'est pas tout entier.
    pub avance: bool,
    /// Ce qui est encore là d'où il le prend (voir [`Faite::reste`]).
    pub restes: &'a [PathBuf],
    /// De même chez un hôte distant.
    pub restes_distants: &'a [LieuDistant],
}

/// Ce que devient une opération qu'on vient d'essayer de défaire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Retour {
    /// Il n'en reste rien à défaire.
    Fini,
    /// Elle revient au journal, pour ce qui en reste.
    AReprendre(AAnnuler),
    /// Deux échecs de suite n'ont rien ramené : elle quitte le journal, où elle bloquerait celles
    /// d'avant.
    Abandon,
}

impl AAnnuler {
    /// L'inverse d'un renommage en lot a laissé des éléments en route, chacun `(d'où il le prenait, où il est)` : c'est
    /// de là qu'il reste à les reprendre.
    pub fn reprendre_en_route(&mut self, en_route: &[(PathBuf, PathBuf)]) {
        let Faite::RenommageEnLot { paires } = &mut self.faite else {
            return;
        };
        let ici = |(pris, ici): &(PathBuf, PathBuf)| (CleDeChemin::de(pris), ici.clone());
        let ici: HashMap<_, _> = en_route.iter().map(ici).collect();
        for (_, apres) in paires {
            if let Some(ici) = ici.get(&CleDeChemin::de(&*apres)) {
                apres.clone_from(ici);
            }
        }
    }

    /// Après un essai : un arrêt la garde toujours, un progrès aussi, et il efface l'échec d'avant ; un
    /// échec sans progrès ne la garde qu'une fois. Un arrêt sans progrès ne compte ni pour l'un ni pour
    /// l'autre.
    pub fn apres(self, essai: Essai) -> Retour {
        let nombre = self.faite.nombre();
        let reste = (self.faite).reste_partout(essai.restes, essai.restes_distants);
        let Some(faite) = reste else {
            return Retour::Fini;
        };
        let avance = essai.avance || faite.nombre() < nombre;
        if self.deja_ratee && !avance && !essai.arrete {
            return Retour::Abandon;
        }
        let deja_ratee = !avance && (self.deja_ratee || !essai.arrete);
        Retour::AReprendre(Self { faite, deja_ratee })
    }
}

/// Les clés de `chemins`, bâties une fois : une opération peut porter sur des milliers d'éléments.
fn cles(chemins: &[PathBuf]) -> HashSet<CleDeChemin> {
    chemins.iter().map(CleDeChemin::de).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chemin::REPLIS;
    use crate::distant::{Alias, CheminDistant, Hote};
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    fn element(origine: &str, nom: &str) -> ALaCorbeille {
        ALaCorbeille {
            origine: p(origine),
            dans_la_corbeille: p(nom),
        }
    }

    #[test]
    fn inverses() {
        let copie = Faite::Copie {
            copies: vec![p(r"b\x"), p(r"b\y")],
        };
        assert_eq!(
            inverse(&copie),
            Inverse::Corbeille(vec![p(r"b\x"), p(r"b\y")])
        );

        let deplacement = Faite::Deplacement {
            paires: vec![(p(r"a\x"), p(r"b\x"))],
        };
        assert_eq!(
            inverse(&deplacement),
            Inverse::Deplacer(vec![(p(r"b\x"), p(r"a\x"))])
        );

        let renommage = Faite::Renommage {
            avant: p(r"a\x"),
            apres: p(r"a\z"),
        };
        assert_eq!(
            inverse(&renommage),
            Inverse::Deplacer(vec![(p(r"a\z"), p(r"a\x"))])
        );

        // Un échange : chacun reprend le nom que l'autre a pris, d'un seul Ctrl+Z.
        let lot = Faite::RenommageEnLot {
            paires: vec![(p(r"a\x"), p(r"a\y")), (p(r"a\y"), p(r"a\x"))],
        };
        let a_rendre = vec![(p(r"a\y"), p(r"a\x")), (p(r"a\x"), p(r"a\y"))];
        assert_eq!(inverse(&lot), Inverse::RenommerEnLot { paires: a_rendre });
        assert_eq!(libelle(&lot).apres_de(), "du renommage de 2 éléments");
        let reste = Faite::RenommageEnLot {
            paires: vec![(p(r"a\y"), p(r"a\x"))],
        };
        assert_eq!(lot.clone().reste(&[p(r"a\x")]), Some(reste));
        assert_eq!(lot.clone().reste(&[]), None);
        // « x » n'est revenu qu'à un nom provisoire : c'est de là qu'il se reprend.
        let mut a_annuler = AAnnuler {
            faite: lot,
            deja_ratee: false,
        };
        a_annuler.reprendre_en_route(&[(p(r"a\Y"), p(r"a\~r1-0"))]);
        let paires = vec![(p(r"a\x"), p(r"a\~r1-0")), (p(r"a\y"), p(r"a\x"))];
        assert_eq!(a_annuler.faite, Faite::RenommageEnLot { paires });

        let creation = Faite::Creation { chemin: p(r"a\N") };
        assert_eq!(inverse(&creation), Inverse::Corbeille(vec![p(r"a\N")]));

        let e = element(r"a\x", "$R1.txt");
        let corbeille = Faite::Corbeille {
            elements: vec![e.clone()],
        };
        assert_eq!(inverse(&corbeille), Inverse::Restaurer(vec![e]));

        // Un élément restauré se jette de nouveau : son `$R…` n'a plus de fiche.
        let restauration = Faite::Restauration {
            paires: vec![(p("$R1.txt"), p(r"a\x"))],
        };
        assert_eq!(inverse(&restauration), Inverse::Corbeille(vec![p(r"a\x")]));
        assert_eq!(
            libelle(&restauration).defini(),
            "la restauration de 1 élément"
        );
        assert_eq!(restauration.clone().reste(&[]), None);
        assert_eq!(restauration.clone().reste(&[p(r"a\x")]), Some(restauration));

        // Le dossier est revenu avant ce qu'il contient : il repart après.
        let restauration = Faite::Restauration {
            paires: vec![(p("$R1"), p("a")), (p("$R2.txt"), p(r"a\x"))],
        };
        assert_eq!(
            inverse(&restauration),
            Inverse::Corbeille(vec![p(r"a\x"), p("a")])
        );
    }

    #[test]
    fn un_renommage_distant_se_defait_et_se_reprend() {
        let la = |chemin: &str| LieuDistant {
            hote: Hote::Serveur(Alias::new("alpha").unwrap()),
            chemin: CheminDistant::new(chemin).unwrap(),
        };
        let paires = vec![(la("/s/a"), la("/s/b")), (la("/s/c"), la("/s/A"))];
        let faite = Faite::RenommageDistant {
            paires: paires.clone(),
        };
        let envers = vec![(la("/s/b"), la("/s/a")), (la("/s/A"), la("/s/c"))];
        assert!(inverse(&faite) == Inverse::RenommageDistant { paires: envers });
        assert_eq!(libelle(&faite).apres_de(), "du renommage de 2 éléments");
        let seul = |vers| Faite::RenommageDistant {
            paires: vec![(la("/s/a"), la(vers))],
        };
        let nom = libelle(&seul("/s/b")).nom;
        assert_eq!(nom, format!("renommage de {}", citer("a")));
        assert_eq!(libelle(&seul("/t/a")).nom, "déplacement de 1 élément");

        let a_annuler = AAnnuler {
            faite,
            deja_ratee: false,
        };
        // La casse compte : « A » reste, pas « a ».
        let restes = [la("/s/A"), la("/s/a")];
        let essai = |restes_distants| Essai {
            arrete: false,
            avance: false,
            restes: &[],
            restes_distants,
        };
        let Retour::AReprendre(reste) = a_annuler.clone().apres(essai(&restes)) else {
            panic!("il en reste un");
        };
        let un_seul = Faite::RenommageDistant {
            paires: paires[1..].to_vec(),
        };
        assert!(reste.faite == un_seul);
        assert_eq!(a_annuler.apres(essai(&[])), Retour::Fini);
    }

    #[test]
    fn reste_d_un_inverse_arrete() {
        let copie = Faite::Copie {
            copies: vec![p(r"b\x"), p(r"b\y")],
        };
        let reste = Faite::Copie {
            copies: vec![p(r"b\y")],
        };
        assert_eq!(copie.clone().reste(&[]), None);
        assert_eq!(copie.clone().reste(&[p(r"B\Y")]), Some(reste));
        let tout = copie.clone().reste(&[p(r"b\y"), p(r"b\x")]);
        assert_eq!(tout, Some(copie));

        // Un déplacement se défait depuis son arrivée.
        let paires = vec![(p(r"a\x"), p(r"b\x")), (p(r"a\y"), p(r"b\y"))];
        let reste = Faite::Deplacement {
            paires: vec![paires[1].clone()],
        };
        let deplacement = Faite::Deplacement { paires };
        assert_eq!(deplacement.reste(&[p(r"a\x"), p(r"b\y")]), Some(reste));

        let elements = vec![element(r"a\x", "$R1"), element(r"a\y", "$R2")];
        let reste = Faite::Corbeille {
            elements: vec![elements[1].clone()],
        };
        let corbeille = Faite::Corbeille { elements };
        assert_eq!(corbeille.reste(&[p(r"a\x"), p("$R2")]), Some(reste));

        let creation = Faite::Creation { chemin: p(r"a\N") };
        assert_eq!(creation.clone().reste(&[]), None);
        assert_eq!(creation.clone().reste(&[p(r"a\n")]), Some(creation));
        let renommage = Faite::Renommage {
            avant: p(r"a\x"),
            apres: p(r"a\z"),
        };
        assert_eq!(renommage.clone().reste(&[p(r"a\x")]), None);
        assert_eq!(renommage.clone().reste(&[p(r"a\z")]), Some(renommage));
    }

    #[test]
    fn partis_d_un_deplacement_incomplet() {
        let paires = ["x", "y", "z"].map(|n| (p(r"C:\a").join(n), p(r"C:\b").join(n)));
        let deplacement = Faite::Deplacement {
            paires: paires.to_vec(),
        };
        let [x, y, z] = &paires;
        assert_eq!(deplacement.partis(&[]), [x, y, z]);
        assert_eq!(deplacement.partis(&[p(r"C:\A\Y")]), [x, z]);
        let creation = Faite::Creation { chemin: p(r"a\N") };
        assert!(creation.partis(&[]).is_empty());
    }

    #[test]
    fn partis_et_reste_ne_comparent_pas_chacun_a_tous() {
        const N: usize = 500;
        let couple = |i: usize| (p(&format!(r"C:\a\{i}")), p(&format!(r"C:\b\{i}")));
        let deplacement = Faite::Deplacement {
            paires: (0..2 * N).map(couple).collect(),
        };
        let restes = |cote: fn((PathBuf, PathBuf)) -> PathBuf| -> Vec<_> {
            (N..2 * N).map(|i| cote(couple(i))).collect()
        };
        let compter = |action: &dyn Fn() -> usize| {
            let avant = REPLIS.get();
            assert_eq!(action(), N);
            REPLIS.get() - avant
        };
        // Une clé par reste et une par couple.
        let sources = restes(|(avant, _)| avant);
        assert_eq!(compter(&|| deplacement.partis(&sources).len()), 3 * N);
        let arrives = restes(|(_, apres)| apres);
        let reste = || match deplacement.clone().reste(&arrives) {
            Some(Faite::Deplacement { paires }) => paires.len(),
            _ => 0,
        };
        assert_eq!(compter(&reste), 3 * N);
    }

    #[test]
    fn libelles_au_singulier_et_au_pluriel() {
        let copie = |n: usize| Faite::Copie {
            copies: (0..n).map(|i| p(&format!(r"b\{i}"))).collect(),
        };
        assert_eq!(libelle(&copie(3)).defini(), "la copie de 3 éléments");
        assert_eq!(libelle(&copie(1)).defini(), "la copie de 1 élément");

        let deplacement = Faite::Deplacement {
            paires: vec![(p(r"a\x"), p(r"b\x"))],
        };
        assert_eq!(
            libelle(&deplacement).defini(),
            "le déplacement de 1 élément"
        );

        let renommage = Faite::Renommage {
            avant: p(r"C:\d\a.txt"),
            apres: p(r"C:\d\b.txt"),
        };
        // Le nom cité, délimité pour l'avis qui le reprend (« Annulé : … », R167).
        assert_eq!(
            libelle(&renommage).defini(),
            "le renommage de « \u{2068}a.txt\u{2069} »"
        );

        let creation = Faite::Creation {
            chemin: p(r"C:\d\Nouveau dossier"),
        };
        assert_eq!(
            libelle(&creation).defini(),
            "la création de « \u{2068}Nouveau dossier\u{2069} »"
        );

        let corbeille = Faite::Corbeille {
            elements: vec![element(r"a\x", "$R1"), element(r"a\y", "$R2")],
        };
        assert_eq!(libelle(&corbeille).defini(), "la suppression de 2 éléments");

        // Un nom qui n'est pas de l'Unicode valide s'affiche abîmé, sans erreur.
        let casse = OsString::from_wide(&[b'a' as u16, 0xD800, b'b' as u16, b'.' as u16]);
        let mut chemin = PathBuf::from(r"C:\d");
        chemin.push(casse);
        chemin.as_mut_os_string().push("txt");
        let renommage_casse = Faite::Renommage {
            avant: chemin,
            apres: p(r"C:\d\ok.txt"),
        };
        assert_eq!(
            libelle(&renommage_casse).defini(),
            "le renommage de « \u{2068}a\u{FFFD}b.txt\u{2069} »"
        );
    }

    #[test]
    fn chaque_operation_s_ecrit_apres_de_avec_son_article_contracte() {
        // « Annulation du déplacement… », jamais « de le » : chaque libellé connaît son article.
        let cas = [
            (
                Faite::Copie {
                    copies: vec![p(r"b\x")],
                },
                "de la copie de 1 élément",
            ),
            (
                Faite::Deplacement {
                    paires: vec![(p(r"a\x"), p(r"b\x"))],
                },
                "du déplacement de 1 élément",
            ),
            (
                Faite::Renommage {
                    avant: p(r"C:\d\a.txt"),
                    apres: p(r"C:\d\b.txt"),
                },
                "du renommage de « \u{2068}a.txt\u{2069} »",
            ),
            (
                Faite::Creation {
                    chemin: p(r"C:\d\Nouveau dossier"),
                },
                "de la création de « \u{2068}Nouveau dossier\u{2069} »",
            ),
            (
                Faite::Corbeille {
                    elements: vec![element(r"a\x", "$R1"), element(r"a\y", "$R2")],
                },
                "de la suppression de 2 éléments",
            ),
        ];
        for (faite, attendu) in cas {
            assert_eq!(libelle(&faite).apres_de(), attendu, "{faite:?}");
        }
    }

    #[test]
    fn chaque_article_devant_son_nom_et_apres_de() {
        for (article, defini, apres_de) in [
            (Article::Le, "le nom", "du nom"),
            (Article::La, "la nom", "de la nom"),
            (Article::Elide, "l'nom", "de l'nom"),
            (Article::Les, "les nom", "des nom"),
        ] {
            let libelle = Libelle {
                article,
                nom: "nom".to_owned(),
            };
            assert_eq!(libelle.defini(), defini);
            assert_eq!(libelle.apres_de(), apres_de);
        }
    }
}
