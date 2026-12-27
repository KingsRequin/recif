//! La comparaison en profondeur (R619) : tout ce que contiennent deux dossiers, niveau par niveau. Elle reçoit les
//! listes de chaque dossier commun et le résultat des lectures de contenu, et dit quoi lister et quoi lire ensuite ;
//! elle ne touche jamais au disque.
//!
//! Elle sert à vérifier une sauvegarde avant d'effacer l'original : ce qui n'a pas été vu n'est jamais dit pareil, et
//! remonte dans chaque dossier au-dessus.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::ffi::{OsStr, OsString};
use std::ops::{Add, Sub};
use std::path::{Component, Path, PathBuf};

use super::{Difference, Precision, TOLERANCE_MS, windows_change_un_nom};
use crate::chemin::CleDeChemin;
use crate::entree::{DateLocale, Entree, attr};

/// Pourquoi un élément n'est pas comparé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Raison {
    /// Windows ne le laisse pas lire, lui ou le dossier d'en face.
    Illisible,
    /// Son contenu n'est pas sur ce PC.
    Nuage,
    /// Il mène ailleurs.
    Lien,
    /// Un élément protégé de Windows, qu'aucune liste ne montre.
    Protege,
    /// Son nom finit par un point ou un espace.
    NomChange,
    /// Windows refuse son nom : copié sur ce PC, il en porte un autre.
    NomCorrige,
    /// Un autre du même dossier ne s'en distingue que par la casse.
    Homonyme,
    /// L'hôte distant le nomme sans rien en dire d'autre, ou dit que ce n'est pas un vrai fichier.
    PasUnFichier,
    /// L'hôte distant n'en dit pas la date.
    SansDate,
    /// Il a changé pendant sa lecture.
    Change,
    TropDeFichiers,
}

/// Ce que contient un dossier, sous-dossiers compris.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Bilan {
    /// Les fichiers et dossiers seuls d'un côté, et les fichiers différents.
    pub ecarts: usize,
    pub pas_compares: usize,
    /// Ce qui reste à lister ou à lire.
    pub en_cours: usize,
    /// Les fichiers de même taille et de même date : leur contenu n'a pas été lu.
    pub supposes: usize,
    /// Les fichiers dont le contenu a été lu, et trouvé pareil.
    pub lus: usize,
    /// Parmi `lus`, ceux qui l'ont été sur le disque même, des deux côtés.
    pub du_disque: usize,
    /// Les fichiers qui n'en font qu'un, sous deux noms.
    pub memes: usize,
    /// Parmi `ecarts`, les dossiers seuls d'un côté : ce qu'ils contiennent ne se compte pas.
    pub entiers: usize,
    /// Parmi `ecarts` et `pas_compares`, les éléments cachés : la liste peut ne pas les montrer.
    pub caches: usize,
}

impl Add for Bilan {
    type Output = Self;

    fn add(self, autre: Self) -> Self {
        Self {
            ecarts: self.ecarts + autre.ecarts,
            pas_compares: self.pas_compares + autre.pas_compares,
            en_cours: self.en_cours + autre.en_cours,
            supposes: self.supposes + autre.supposes,
            lus: self.lus + autre.lus,
            du_disque: self.du_disque + autre.du_disque,
            memes: self.memes + autre.memes,
            entiers: self.entiers + autre.entiers,
            caches: self.caches + autre.caches,
        }
    }
}

/// `autre` est une part de lui.
impl Sub for Bilan {
    type Output = Self;

    fn sub(self, autre: Self) -> Self {
        Self {
            ecarts: self.ecarts - autre.ecarts,
            pas_compares: self.pas_compares - autre.pas_compares,
            en_cours: self.en_cours - autre.en_cours,
            supposes: self.supposes - autre.supposes,
            lus: self.lus - autre.lus,
            du_disque: self.du_disque - autre.du_disque,
            memes: self.memes - autre.memes,
            entiers: self.entiers - autre.entiers,
            caches: self.caches - autre.caches,
        }
    }
}

/// Un élément d'un dossier, tel que le disque le dit.
#[derive(Debug, Clone, Default)]
pub struct Vu {
    pub entree: Entree,
    /// Il mène ailleurs : lien, jonction, dossier de montage.
    pub lien: bool,
}

/// Un dossier d'un côté.
#[derive(Debug, Clone, Default)]
pub struct Lecture {
    /// Tous ses éléments, protégés compris.
    pub elements: Vec<Vu>,
    /// Pourquoi il en manque peut-être.
    pub manque: Option<Raison>,
}

/// Un dossier commun à lister des deux côtés, par son chemin de chaque côté.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ALister {
    pub dossier: u64,
    pub chemins: [PathBuf; 2],
}

/// Un fichier dont comparer les contenus, par son chemin de chaque côté.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ALire {
    pub numero: u64,
    pub chemins: [PathBuf; 2],
    /// Ce que Windows garde en mémoire ne suffit pas.
    pub du_disque: bool,
}

/// D'où vient un contenu lu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Source {
    /// Du disque même.
    Disque,
    /// De Windows, qui a pu le garder en mémoire depuis son écriture : rien ne dit qu'il est bien sur le disque.
    Windows,
}

/// Ce que dit la lecture de deux fichiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lus {
    /// `Disque` si les deux en viennent.
    Pareils(Source),
    Differents,
    /// Un seul fichier, sous deux noms : l'un n'est pas la copie de l'autre.
    Meme,
}

/// Où en est la lecture des contenus, en octets d'un seul côté.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Octets {
    pub lus: u64,
    /// Ceux-là, et ce qui reste à lire.
    pub total: u64,
}

/// Un dossier cherché par son chemin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouve {
    /// Des deux côtés, avec l'orthographe de chacun.
    Commun([PathBuf; 2]),
    /// Un dossier au-dessus n'est pas encore listé.
    PasEncore,
    /// Lui, ou un dossier au-dessus, n'est pas comparé.
    PasCompare,
    Absent,
}

/// Ce que dit chaque élément d'un dossier, d'un côté.
pub type Dits = Vec<(OsString, Difference)>;

/// Ce qui dit qu'un fichier n'a pas changé depuis que son contenu a été lu : la taille commune, et les deux dates.
type Signature = (u64, [i64; 2]);

#[derive(Debug, Clone, Copy)]
enum Sort {
    /// Su dès la liste.
    Dit(Difference),
    /// Deux fichiers de même taille dont le contenu est à lire, et ce que sa lecture a dit.
    Contenu {
        signature: Signature,
        verdict: Option<Difference>,
    },
    /// Un dossier des deux côtés, et son numéro.
    Dossier(u64),
}

/// Ce qu'une liste disait d'un élément, avec son nom : de quoi la refaire sans relire son disque.
#[derive(Debug, Clone, Copy, Default)]
struct Mesures {
    taille: u64,
    modifie_ms: i64,
    modifie: DateLocale,
    attributs: u32,
    lien: bool,
}

#[derive(Debug)]
struct Element {
    /// Son nom de chaque côté.
    noms: [Option<Box<OsStr>>; 2],
    mesures: [Mesures; 2],
    est_dossier: bool,
    sort: Sort,
}

impl Element {
    fn nom(&self) -> &OsStr {
        let mut noms = self.noms.iter().flatten();
        noms.next().map_or(OsStr::new(""), |nom| nom)
    }

    fn cle(&self) -> Cle {
        (CleDeChemin::de(self.nom()), self.est_dossier)
    }

    /// Ce que sa liste disait de lui de ce côté, s'il y est.
    fn vu(&self, cote: usize) -> Option<Vu> {
        let nom = self.noms[cote].as_deref()?.to_owned();
        let mesures = self.mesures[cote];
        Some(Vu {
            entree: Entree {
                nom,
                est_dossier: self.est_dossier,
                taille: mesures.taille,
                modifie_ms: mesures.modifie_ms,
                modifie: mesures.modifie,
                attributs: mesures.attributs,
                ..Entree::default()
            },
            lien: mesures.lien,
        })
    }

    /// Ce qu'il compte dans son dossier, sans ce que contient un dossier commun.
    fn bilan(&self) -> Bilan {
        let mut bilan = Bilan::default();
        let dite = match self.sort {
            Sort::Dit(dite) => dite,
            Sort::Contenu { verdict, .. } => verdict.unwrap_or(Difference::EnCours),
            Sort::Dossier(_) => return bilan,
        };
        match dite {
            Difference::Suppose => bilan.supposes = 1,
            Difference::Lu(source) => {
                bilan.lus = 1;
                bilan.du_disque = usize::from(source == Source::Disque);
            }
            Difference::Meme => bilan.memes = 1,
            Difference::EnCours => bilan.en_cours = 1,
            Difference::PasCompare(_) => bilan.pas_compares = 1,
            _ => bilan.ecarts = 1,
        }
        bilan.entiers = usize::from(self.est_dossier && dite == Difference::Seul);
        let cache = self.mesures.iter().any(|m| attr::est_cache(m.attributs));
        bilan.caches = usize::from(cache && bilan.ecarts + bilan.pas_compares > 0);
        bilan
    }
}

/// Un nom sans casse, et s'il est celui d'un dossier : un dossier et un fichier du même nom sont chacun seuls (R667).
type Cle = (CleDeChemin, bool);

/// Un dossier des deux côtés.
#[derive(Debug, Default)]
struct Dossier {
    parent: Option<u64>,
    /// Son nom de chaque côté ; vide pour le dossier comparé lui-même.
    noms: [OsString; 2],
    /// Rangés par leur clé.
    elements: Vec<Element>,
    enfants: HashMap<CleDeChemin, u64>,
    liste: bool,
    manque: Option<Raison>,
    /// Lui seul, puis avec ses sous-dossiers.
    propre: Bilan,
    total: Bilan,
    /// Les noms qui ont changé depuis sa liste ; vrai si ce qu'ils contenaient a pu changer d'un coup. `propre` compte
    /// chacun en cours, à la place de ce qu'il disait.
    touches: HashMap<CleDeChemin, bool>,
    /// Les côtés où ils ont changé.
    changes: [bool; 2],
}

impl Dossier {
    /// Ses éléments de ce nom : un fichier, un dossier, ou les deux ; plus encore s'il distingue la casse.
    fn du_nom(&self, cle: &CleDeChemin) -> &[Element] {
        let debut = (self.elements).partition_point(|e| CleDeChemin::de(e.nom()) < *cle);
        let suite = &self.elements[debut..];
        let fin = suite.partition_point(|e| CleDeChemin::de(e.nom()) == *cle);
        &suite[..fin]
    }

    /// Pourquoi ce nom n'y est pas celui d'un dossier commun.
    fn sans_enfant(&self, cle: &CleDeChemin) -> Trouve {
        let pas_compare =
            |e: &Element| e.est_dossier && matches!(e.sort, Sort::Dit(Difference::PasCompare(_)));
        let connus = self.du_nom(cle);
        match connus.iter().any(pas_compare) || (connus.is_empty() && self.manque.is_some()) {
            true => Trouve::PasCompare,
            false => Trouve::Absent,
        }
    }
}

/// Réunit les listes d'un même dossier. Les sous-dossiers communs n'ont pas encore de numéro.
fn reunir(a: &Lecture, b: &Lecture, tout_lire: bool) -> Vec<Element> {
    let cles = |cote: usize, lecture: &Lecture| -> Vec<(Cle, usize, usize)> {
        let cle = |(rang, vu): (usize, &Vu)| {
            let cle = CleDeChemin::de(&vu.entree.nom);
            ((cle, vu.entree.est_dossier), cote, rang)
        };
        lecture.elements.iter().enumerate().map(cle).collect()
    };
    let mut tous = cles(0, a);
    tous.extend(cles(1, b));
    tous.sort_unstable();
    let lectures = [a, b];
    let mut reunis = Vec::with_capacity(a.elements.len().max(b.elements.len()));
    for groupe in tous.chunk_by(|x, y| x.0 == y.0) {
        let vu = |&(_, cote, rang): &(Cle, usize, usize)| (cote, &lectures[cote].elements[rang]);
        match groupe {
            [un] => {
                let (cote, vu) = vu(un);
                reunis.push(element_seul(cote, vu, lectures[1 - cote].manque));
            }
            [un, deux] if un.1 != deux.1 => {
                reunis.push(face_a_face(vu(un).1, vu(deux).1, tout_lire));
            }
            _ => reunis.extend(groupe.iter().map(|un| {
                let (cote, vu) = vu(un);
                element_dit(cote, vu, Difference::PasCompare(Raison::Homonyme))
            })),
        }
    }
    reunis
}

fn element_dit(cote: usize, vu: &Vu, dite: Difference) -> Element {
    let mut noms = [None, None];
    noms[cote] = Some(vu.entree.nom.clone().into_boxed_os_str());
    let mut mesures = [Mesures::default(); 2];
    mesures[cote] = mesures_de(vu);
    Element {
        noms,
        mesures,
        est_dossier: vu.entree.est_dossier,
        sort: Sort::Dit(dite),
    }
}

fn mesures_de(vu: &Vu) -> Mesures {
    Mesures {
        taille: vu.entree.taille,
        modifie_ms: vu.entree.modifie_ms,
        modifie: vu.entree.modifie,
        attributs: vu.entree.attributs,
        lien: vu.lien,
    }
}

/// Rien de ce nom en face, où il `manque` peut-être des éléments.
fn element_seul(cote: usize, vu: &Vu, manque: Option<Raison>) -> Element {
    let dite = match manque {
        // Aucune liste ne le montre : l'annoncer différent serait introuvable.
        _ if attr::est_protege(vu.entree.attributs) => Difference::PasCompare(Raison::Protege),
        Some(raison) => Difference::PasCompare(raison),
        None => Difference::Seul,
    };
    element_dit(cote, vu, dite)
}

fn face_a_face(a: &Vu, b: &Vu, tout_lire: bool) -> Element {
    let mut element = element_dit(0, a, Difference::EnCours);
    element.noms[1] = Some(b.entree.nom.clone().into_boxed_os_str());
    element.mesures[1] = mesures_de(b);
    element.sort = juger(a, b, tout_lire);
    element
}

/// Au moindre doute, « pas comparé ». `tout_lire` : même taille et même date ne suffisent pas.
fn juger(a: &Vu, b: &Vu, tout_lire: bool) -> Sort {
    let un_des_deux = |test: &dyn Fn(&Vu) -> bool| test(a) || test(b);
    let pas_compare = |raison| Sort::Dit(Difference::PasCompare(raison));
    if un_des_deux(&|vu| attr::est_protege(vu.entree.attributs)) {
        return pas_compare(Raison::Protege);
    }
    if windows_change_un_nom(&a.entree, &b.entree) {
        return pas_compare(Raison::NomChange);
    }
    if un_des_deux(&|vu| vu.lien) {
        return pas_compare(Raison::Lien);
    }
    let nuage = un_des_deux(&|vu| attr::dans_le_nuage(vu.entree.attributs));
    let (a, b) = (&a.entree, &b.entree);
    if a.est_dossier {
        return match nuage {
            true => pas_compare(Raison::Nuage),
            false => Sort::Dossier(0),
        };
    }
    let date = a.modifie_ms.abs_diff(b.modifie_ms) > TOLERANCE_MS;
    let precision = Precision::entre(&a.modifie, &b.modifie);
    match (a.taille != b.taille, date) {
        // Sa taille se sait même dans le nuage.
        (true, true) => Sort::Dit(Difference::TailleEtDate(precision)),
        (true, false) => Sort::Dit(Difference::Taille),
        _ if nuage => pas_compare(Raison::Nuage),
        (false, false) if !tout_lire => Sort::Dit(Difference::Suppose),
        (false, _) => Sort::Contenu {
            signature: (a.taille, [a.modifie_ms, b.modifie_ms]),
            verdict: None,
        },
    }
}

/// La lecture de contenu en cours.
#[derive(Debug)]
struct EnLecture {
    numero: u64,
    dossier: u64,
    cle: Cle,
    taille: u64,
}

/// Les fichiers à lire.
#[derive(Debug, Default)]
struct ALireEncore {
    /// Taille, dossier et rang : les plus petits d'abord.
    fichiers: BTreeSet<(u64, u64, usize)>,
    octets: u64,
}

impl ALireEncore {
    fn ajouter(&mut self, fichier: (u64, u64, usize)) {
        if self.fichiers.insert(fichier) {
            self.octets += fichier.0;
        }
    }

    fn retirer(&mut self, fichier: (u64, u64, usize)) {
        if self.fichiers.remove(&fichier) {
            self.octets -= fichier.0;
        }
    }

    fn prochain(&mut self) -> Option<(u64, u64, usize)> {
        let fichier = self.fichiers.pop_first()?;
        self.octets -= fichier.0;
        Some(fichier)
    }
}

const RACINE: u64 = 0;

/// Tout ce que deux dossiers contiennent, réuni par chemin relatif sans casse.
#[derive(Debug)]
pub struct Ecarts {
    dossiers: HashMap<u64, Dossier>,
    prochain: u64,
    /// Les dossiers à lister, dans l'ordre.
    a_lister: VecDeque<u64>,
    /// Ceux qui ont changé depuis leur liste.
    a_refaire: HashSet<u64>,
    a_lire: ALireEncore,
    en_lecture: Option<EnLecture>,
    /// Les octets des fichiers déjà lus.
    octets_lus: u64,
    tout_lire: bool,
    elements: usize,
    elements_au_plus: usize,
}

impl Ecarts {
    /// Rien n'est encore lu. Au-delà de `elements_au_plus`, le reste n'est pas comparé. `tout_lire` : même deux fichiers
    /// de même taille et de même date se lisent.
    pub fn nouveaux(elements_au_plus: usize, tout_lire: bool) -> Self {
        let mut ecarts = Self {
            dossiers: HashMap::new(),
            prochain: RACINE,
            a_lister: VecDeque::new(),
            a_refaire: HashSet::new(),
            a_lire: ALireEncore::default(),
            en_lecture: None,
            octets_lus: 0,
            tout_lire,
            elements: 0,
            elements_au_plus,
        };
        ecarts.naitre(None, Default::default());
        ecarts
    }

    /// Un dossier commun de plus, à lister ; son parent ne le compte pas encore.
    fn naitre(&mut self, parent: Option<u64>, noms: [OsString; 2]) -> u64 {
        let numero = self.prochain;
        self.prochain += 1;
        let a_lister = Bilan {
            en_cours: 1,
            ..Bilan::default()
        };
        let dossier = Dossier {
            parent,
            noms,
            propre: a_lister,
            total: a_lister,
            ..Dossier::default()
        };
        self.dossiers.insert(numero, dossier);
        self.a_lister.push_back(numero);
        numero
    }

    pub fn bilan(&self) -> Bilan {
        self.dossiers[&RACINE].total
    }

    /// Vrai s'il ne reste rien à lister, ni à lire, ni à refaire.
    pub fn finis(&self) -> bool {
        self.bilan().en_cours == 0 && self.a_lister.is_empty() && self.a_refaire.is_empty()
    }

    fn chemins(&self, dossier: u64) -> [PathBuf; 2] {
        let mut route = Vec::new();
        let mut ici = Some(dossier);
        while let Some(dossier) = ici.and_then(|numero| self.dossiers.get(&numero)) {
            route.push(&dossier.noms);
            ici = dossier.parent;
        }
        // Le premier est le dossier comparé lui-même, sans nom.
        let noms = || route.iter().rev().skip(1);
        [
            noms().map(|[a, _]| a).collect(),
            noms().map(|[_, b]| b).collect(),
        ]
    }

    /// Le prochain dossier à lister des deux côtés, puis à [`Ecarts::remplir`].
    pub fn a_lister(&mut self) -> Option<ALister> {
        loop {
            let dossier = self.a_lister.pop_front()?;
            if self.dossiers.contains_key(&dossier) {
                let chemins = self.chemins(dossier);
                return Some(ALister { dossier, chemins });
            }
        }
    }

    /// Les listes de ce dossier sont lues. Un fichier que rien n'a touché garde ce que sa lecture a dit, un
    /// sous-dossier ce qu'il contient.
    pub fn remplir(&mut self, numero: u64, a: &Lecture, b: &Lecture) {
        let Some(mut dossier) = self.dossiers.remove(&numero) else {
            return;
        };
        self.elements -= dossier.elements.len();
        let mut manque = a.manque.or(b.manque);
        let mut nouveaux = reunir(a, b, self.tout_lire);
        if self.elements + nouveaux.len() > self.elements_au_plus {
            nouveaux = Vec::new();
            manque = Some(Raison::TropDeFichiers);
        }
        let anciens = std::mem::take(&mut dossier.elements);
        self.oublier_les_lectures(numero, &anciens);
        let touches = std::mem::take(&mut dossier.touches);
        dossier.changes = [false; 2];
        let mut enfants = std::mem::take(&mut dossier.enfants);
        let mut propre = Bilan::default();
        let mut sous_dossiers = Bilan::default();
        for (rang, element) in nouveaux.iter_mut().enumerate() {
            let cle = match element.sort {
                Sort::Dit(_) => None,
                Sort::Contenu { .. } | Sort::Dossier(_) => Some(element.cle()),
            };
            match (&mut element.sort, cle) {
                (Sort::Contenu { signature, verdict }, Some(cle)) => {
                    if !touches.contains_key(&cle.0) {
                        *verdict = verdict_d_avant(&anciens, &cle, *signature);
                    }
                    let lu_en_ce_moment = (self.en_lecture.as_ref())
                        .is_some_and(|lecture| lecture.dossier == numero && lecture.cle == cle);
                    if verdict.is_none() && !lu_en_ce_moment {
                        self.a_lire.ajouter((signature.0, numero, rang));
                    }
                }
                (Sort::Dossier(enfant), Some((cle, _))) => {
                    let refait = touches.get(&cle).copied().unwrap_or_default();
                    *enfant = match enfants.get(&cle) {
                        Some(&garde) if !refait => {
                            enfants.remove(&cle);
                            garde
                        }
                        _ => self.naitre(Some(numero), Default::default()),
                    };
                    if let Some(sous) = self.dossiers.get_mut(enfant) {
                        sous.noms = [0, 1].map(|cote| {
                            let nom = element.noms[cote].as_deref();
                            nom.unwrap_or_default().to_owned()
                        });
                        sous_dossiers = sous_dossiers + sous.total;
                    }
                    dossier.enfants.insert(cle, *enfant);
                }
                _ => {}
            }
            propre = propre + element.bilan();
        }
        if manque.is_some() {
            // Même s'il a l'air vide.
            propre.pas_compares = propre.pas_compares.max(1);
        }
        self.elements += nouveaux.len();
        let avant = dossier.total;
        dossier.elements = nouveaux;
        dossier.liste = true;
        dossier.manque = manque;
        dossier.propre = propre;
        dossier.total = propre + sous_dossiers;
        let (parent, total) = (dossier.parent, dossier.total);
        self.a_refaire.remove(&numero);
        self.dossiers.insert(numero, dossier);
        self.remonter(parent, avant, total);
        self.retirer(enfants.into_values().collect());
    }

    /// Les fichiers de ce dossier, rangés ainsi, ne sont plus à lire.
    fn oublier_les_lectures(&mut self, dossier: u64, elements: &[Element]) {
        for (rang, element) in elements.iter().enumerate() {
            if let Sort::Contenu { signature, .. } = element.sort {
                self.a_lire.retirer((signature.0, dossier, rang));
            }
        }
    }

    /// Le total d'un sous-dossier passe d'`avant` à `apres` : chaque dossier au-dessus, depuis `parent`, le suit.
    fn remonter(&mut self, mut parent: Option<u64>, avant: Bilan, apres: Bilan) {
        while let Some(dossier) = parent.and_then(|numero| self.dossiers.get_mut(&numero)) {
            dossier.total = dossier.total + apres - avant;
            parent = dossier.parent;
        }
    }

    /// Oublie ces dossiers, que leur parent ne compte plus, et tout ce qu'ils contiennent.
    fn retirer(&mut self, mut partis: Vec<u64>) {
        while let Some(numero) = partis.pop() {
            let Some(dossier) = self.dossiers.remove(&numero) else {
                continue;
            };
            self.elements -= dossier.elements.len();
            self.oublier_les_lectures(numero, &dossier.elements);
            self.a_refaire.remove(&numero);
            partis.extend(dossier.enfants.into_values());
        }
    }

    /// Le prochain fichier à lire des deux côtés, puis à [`Ecarts::lu`] ; `None` tant qu'une lecture est en cours.
    pub fn a_lire(&mut self) -> Option<ALire> {
        if self.en_lecture.is_some() {
            return None;
        }
        loop {
            let (taille, dossier, rang) = self.a_lire.prochain()?;
            let trouve = self.dossiers.get(&dossier);
            let Some((element, touches)) =
                trouve.and_then(|d| Some((d.elements.get(rang)?, &d.touches)))
            else {
                continue;
            };
            let cle = element.cle();
            // Son dossier se relit d'abord, et le remettra à lire.
            if touches.contains_key(&cle.0) {
                continue;
            }
            let noms = [0, 1].map(|cote| element.noms[cote].as_deref().unwrap_or_default());
            let [a, b] = self.chemins(dossier);
            let chemins = [a.join(noms[0]), b.join(noms[1])];
            let numero = self.prochain;
            self.prochain += 1;
            self.en_lecture = Some(EnLecture {
                numero,
                dossier,
                cle,
                taille,
            });
            return Some(ALire {
                numero,
                chemins,
                du_disque: self.tout_lire,
            });
        }
    }

    /// La lecture `numero` est finie. Si le fichier a changé depuis, elle ne dit plus rien.
    pub fn lu(&mut self, numero: u64, resultat: Result<Lus, Raison>) {
        let Some(lecture) = self.en_lecture.take_if(|l| l.numero == numero) else {
            return;
        };
        self.octets_lus += lecture.taille;
        let Some(dossier) = self.dossiers.get_mut(&lecture.dossier) else {
            return;
        };
        let rang = (dossier.elements).binary_search_by(|element| element.cle().cmp(&lecture.cle));
        let Some(element) = rang.ok().map(|rang| &mut dossier.elements[rang]) else {
            return;
        };
        let avant = element.bilan();
        let Sort::Contenu { verdict, .. } = &mut element.sort else {
            return;
        };
        *verdict = Some(match resultat {
            Ok(Lus::Pareils(source)) => Difference::Lu(source),
            Ok(Lus::Meme) => Difference::Meme,
            Ok(Lus::Differents) => Difference::Contenu,
            Err(raison) => Difference::PasCompare(raison),
        });
        let apres = element.bilan();
        dossier.propre = dossier.propre + apres - avant;
        self.remonter(Some(lecture.dossier), avant, apres);
    }

    /// `nom`, un chemin depuis le dossier comparé de ce côté, a changé : ce qui se savait de lui ne vaut plus, il est en
    /// cours. `lui_meme` : il est né, parti ou renommé, et un dossier de ce nom peut en être un autre ; sinon, un dossier
    /// ne dit que ce qui change dedans, et cela se dit à part. Rien ne se relit avant [`Ecarts::refaire`].
    pub fn toucher(&mut self, cote: usize, nom: &Path, lui_meme: bool) {
        let (Some(dernier), Some(parent)) = (nom.file_name(), nom.parent()) else {
            return;
        };
        // Ce qui change dans un dossier seul, ou pas comparé, n'y change rien.
        let Ok(numero) = self.numero_de(parent) else {
            return;
        };
        let cle = CleDeChemin::de(dernier);
        let Some(dossier) = self.dossiers.get_mut(&numero) else {
            return;
        };
        if !dossier.liste || (!lui_meme && dossier.enfants.contains_key(&cle)) {
            return;
        }
        let lue = |l: &mut EnLecture| l.dossier == numero && l.cle.0 == cle;
        self.en_lecture.take_if(lue);
        dossier.changes[cote] = true;
        self.a_refaire.insert(numero);
        if let Some(refait) = dossier.touches.get_mut(&cle) {
            *refait |= lui_meme;
            return;
        }
        let disait = dossier.du_nom(&cle).iter().map(Element::bilan);
        let avant = disait.fold(Bilan::default(), Bilan::add);
        let apres = Bilan {
            en_cours: 1,
            ..Bilan::default()
        };
        dossier.touches.insert(cle, lui_meme);
        dossier.propre = dossier.propre + apres - avant;
        self.remonter(Some(numero), avant, apres);
    }

    /// Le premier nom de ce chemin qu'un dossier déjà listé de ce côté n'a pas : un élément neuf, ou un autre nom d'un
    /// élément connu (son nom court). Ce qui est dans un dossier seul, ou pas comparé, n'est pas suivi.
    pub fn inconnu<'a>(&self, cote: usize, nom: &'a Path) -> Option<&'a OsStr> {
        let mut ici = RACINE;
        for composant in nom.components() {
            let Component::Normal(nom) = composant else {
                return None;
            };
            let dossier = self.dossiers.get(&ici).filter(|dossier| dossier.liste)?;
            let cle = CleDeChemin::de(nom);
            match dossier.enfants.get(&cle) {
                Some(&enfant) => ici = enfant,
                None => {
                    let connus = dossier.du_nom(&cle);
                    let connu = connus.iter().any(|e| e.noms[cote].is_some());
                    return (!connu).then_some(nom);
                }
            }
        }
        None
    }

    /// Ce que la dernière liste de ce dossier disait de ce côté, si rien n'y a changé depuis et qu'elle était entière.
    pub fn garde(&self, dossier: u64, cote: usize) -> Option<Lecture> {
        let dossier = self.dossiers.get(&dossier)?;
        if !dossier.liste || dossier.changes[cote] || dossier.manque.is_some() {
            return None;
        }
        let elements = dossier.elements.iter().filter_map(|e| e.vu(cote));
        Some(Lecture {
            elements: elements.collect(),
            manque: None,
        })
    }

    pub fn octets(&self) -> Octets {
        let en_lecture = self.en_lecture.as_ref().map_or(0, |l| l.taille);
        Octets {
            lus: self.octets_lus,
            total: self.octets_lus + en_lecture + self.a_lire.octets,
        }
    }

    /// Des dossiers ont changé depuis leur liste.
    pub fn a_refaire(&self) -> bool {
        !self.a_refaire.is_empty()
    }

    /// Les dossiers qui ont changé, et eux seuls, sont à lister de nouveau, avant les autres.
    pub fn refaire(&mut self) {
        for numero in std::mem::take(&mut self.a_refaire) {
            self.a_lister.push_front(numero);
        }
    }

    /// Le dossier commun de ce chemin, écrit comme d'un côté ou de l'autre ; sinon, pourquoi il ne se trouve pas.
    fn numero_de(&self, chemin: &Path) -> Result<u64, Trouve> {
        let mut ici = RACINE;
        for composant in chemin.components() {
            let Component::Normal(nom) = composant else {
                return Err(Trouve::Absent);
            };
            let dossier = &self.dossiers[&ici];
            let cle = CleDeChemin::de(nom);
            ici = match dossier.enfants.get(&cle) {
                Some(&enfant) => enfant,
                None if !dossier.liste => return Err(Trouve::PasEncore),
                None => return Err(dossier.sans_enfant(&cle)),
            };
        }
        Ok(ici)
    }

    /// Ce dossier, ou celui qui manque encore pour le trouver, se liste avant les autres.
    pub fn presser(&mut self, chemin: &Path) {
        let connu = (chemin.ancestors()).find_map(|dossier| self.numero_de(dossier).ok());
        let attendu = connu.filter(|n| !self.dossiers[n].liste);
        let attendu = attendu.and_then(|n| self.a_lister.iter().position(|&autre| autre == n));
        if let Some(numero) = attendu.and_then(|rang| self.a_lister.remove(rang)) {
            self.a_lister.push_front(numero);
        }
    }

    pub fn trouver(&self, chemin: &Path) -> Trouve {
        match self.numero_de(chemin) {
            Ok(numero) => Trouve::Commun(self.chemins(numero)),
            Err(pourquoi) => pourquoi,
        }
    }

    /// Pourquoi ce dossier n'a pas été vu en entier.
    pub fn manque(&self, chemin: &Path) -> Option<Raison> {
        let numero = self.numero_de(chemin).ok()?;
        self.dossiers.get(&numero)?.manque
    }

    /// Ce que dit chaque élément de ce dossier, des deux côtés ; `None` s'il n'est pas commun, ou pas encore listé.
    pub fn du_niveau(&self, chemin: &Path) -> Option<[Dits; 2]> {
        let dossier = self.dossiers.get(&self.numero_de(chemin).ok()?)?;
        if !dossier.liste {
            return None;
        }
        let mut dits = [Vec::new(), Vec::new()];
        for element in &dossier.elements {
            let dite = match element.sort {
                _ if dossier.touches.contains_key(&element.cle().0) => Difference::EnCours,
                Sort::Dit(dite) => dite,
                Sort::Contenu { verdict, .. } => verdict.unwrap_or(Difference::EnCours),
                Sort::Dossier(numero) => (self.dossiers.get(&numero))
                    .map_or(Difference::EnCours, |sous| Difference::Dedans(sous.total)),
            };
            for (dits, nom) in dits.iter_mut().zip(&element.noms) {
                if let Some(nom) = nom {
                    dits.push((nom.as_ref().to_owned(), dite));
                }
            }
        }
        Some(dits)
    }
}

/// Ce que disait la lecture de ce fichier, s'il a gardé sa taille et ses dates.
fn verdict_d_avant(anciens: &[Element], cle: &Cle, voulue: Signature) -> Option<Difference> {
    let rang = anciens
        .binary_search_by(|element| element.cle().cmp(cle))
        .ok()?;
    match anciens[rang].sort {
        Sort::Contenu { signature, verdict } if signature == voulue => verdict,
        _ => None,
    }
}

#[cfg(test)]
mod tests;
