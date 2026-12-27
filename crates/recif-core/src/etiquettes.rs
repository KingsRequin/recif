//! Les étiquettes de couleur (R1718 à R1722). Logique pure.
//!
//! Une étiquette tient à un fichier par son numéro, là où le disque n'en redonne jamais un (`identite`), et ce numéro
//! suffit ; un autre fichier ne prend sa place que si le disque dit que ce numéro n'existe plus. Sinon, il tient par son
//! chemin et sa date de création. Celle-ci ne prouve pas grand-chose : quand un nom vient de se
//! libérer, Windows donne celle de l'élément parti à l'élément qui le prend dans les quinze secondes, renommé ou créé.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::chemin::CleDeChemin;
use crate::noms_suivis::Deplacements;
use crate::pages::apparence::liste_fermee;

mod fichier;
mod gestes;
mod liens;

pub use fichier::{Lecture, lire};
pub use gestes::Retrait;
use liens::relier;

/// Une copie est un autre fichier : l'étiquette marque l'original seul. À vrai, le chantier aurait aussi à dire de
/// quel original vient chaque copie, ce que `Faite::Copie` ne porte pas.
pub const COPIE_GARDE_L_ETIQUETTE: bool = false;

/// Combien de temps se garde l'étiquette d'un fichier disparu (R1722), en millisecondes.
const GARDE_MS: i64 = 365 * UN_JOUR_MS;
/// `vue_le` ne change pas plus souvent : revoir un dossier ne réécrit pas le fichier à chaque fois.
const UN_JOUR_MS: i64 = 24 * 60 * 60 * 1000;
/// Récif dit un déplacement peu après l'avoir fait : au-delà, une lecture d'avant n'a rien à voir avec lui.
const SOUVENIR_MS: u64 = 10 * 60 * 1000;

liste_fermee! {
    /// Les huit couleurs (R1721), celles de la charte Balise.
    Couleur {
        Rouge = "rouge", "Rouge";
        Orange = "orange", "Orange";
        Jaune = "jaune", "Jaune";
        Vert = "vert", "Vert";
        Turquoise = "turquoise", "Turquoise";
        Bleu = "bleu", "Bleu";
        Violet = "violet", "Violet";
        Rose = "rose", "Rose";
    }
}

impl Couleur {
    /// Son numéro à l'écran (`LigneUi.etiquette`), à partir de 1 ; 0 est l'absence d'étiquette.
    pub fn numero(self) -> i32 {
        self as i32 + 1
    }

    pub fn du_numero(numero: i32) -> Option<Self> {
        Self::TOUS.iter().copied().find(|c| c.numero() == numero)
    }
}

/// Un volume, et le numéro d'un élément sur ce volume. N'existe que là où ce numéro est sûr (NTFS, ReFS).
pub type Identite = (u64, u128);

/// Un élément tel que le disque vient de le montrer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cible {
    pub chemin: PathBuf,
    pub identite: Option<Identite>,
    /// Sa date de création, telle que Windows la donne (`FILETIME`).
    pub creation: u64,
}

/// Un élément d'un dossier lu d'une seule passe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vu {
    pub nom: OsString,
    /// `None` si les numéros de ce disque ne sont pas sûrs.
    pub numero: Option<u128>,
    pub creation: u64,
}

/// Ce que vaut le chemin d'une étiquette, là où le numéro ne la retrouve pas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Place {
    /// Son fichier s'y est vu : il y est encore si la date est la même.
    #[default]
    Vue,
    /// Récif vient d'y mettre son fichier, et ne l'y a pas revu : le chemin suffit, sans la date.
    Donnee,
    /// Un autre fichier s'y est vu, d'une autre date : le sien reviendra peut-être, car la lettre a pu mener un moment à
    /// un autre disque. Un déplacement emporte l'autre aussi bien que lui : seule la date compte.
    Autre,
    /// Récif a donné ce nom à un autre fichier, ou le disque a dit que le sien vit ailleurs : le chemin ne vaut plus.
    Prise,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Etiquette {
    pub couleur: Couleur,
    pub identite: Option<Identite>,
    pub chemin: PathBuf,
    pub creation: u64,
    /// La dernière fois que son fichier s'est vu, à un jour près, en millisecondes Unix.
    pub vue_le: i64,
    place: Place,
    /// Ses derniers chemins, et quand son numéro l'a retrouvée ailleurs : Récif dira peut-être ensuite que c'était lui.
    /// Ne s'écrit pas.
    venue_de: Vec<(PathBuf, i64)>,
}

impl Etiquette {
    fn nouvelle(couleur: Couleur, cible: &Cible, maintenant: i64) -> Self {
        Self {
            couleur,
            identite: cible.identite,
            chemin: cible.chemin.clone(),
            creation: cible.creation,
            vue_le: maintenant,
            place: Place::Vue,
            venue_de: Vec::new(),
        }
    }

    fn cle(&self) -> CleDeChemin {
        CleDeChemin::des_composants(&self.chemin)
    }

    /// Vrai si, sur ce `volume`, son numéro dit seul ce qu'est devenu son fichier.
    fn tient_a_son_numero(&self, volume: Option<u64>) -> bool {
        self.identite.is_some_and(|(sien, _)| Some(sien) == volume)
    }

    /// Son numéro, si l'élément qui a son nom peut avoir pris sa place.
    fn numero_du_nom(&self) -> Option<Identite> {
        self.identite.filter(|_| self.place != Place::Prise)
    }

    /// Vrai si une lecture vient de la retrouver là où ces déplacements la mènent.
    fn deja_arrivee(&mut self, suivis: &Deplacements, maintenant: i64) -> bool {
        let cle = self.cle();
        let mut arrivee = false;
        (self.venue_de).retain(|(_, quand)| maintenant.abs_diff(*quand) < SOUVENIR_MS);
        for (chemin, _) in &mut self.venue_de {
            if let Some(suivi) = suivis.suivre_d_un_bloc(chemin) {
                arrivee |= CleDeChemin::des_composants(&suivi) == cle;
                *chemin = suivi;
            }
        }
        if arrivee {
            self.venue_de.clear();
        }
        arrivee
    }

    /// Son fichier est `cible` ; vrai si elle ne le savait pas déjà.
    fn attacher(&mut self, cible: &Cible, maintenant: i64) -> bool {
        let vue_le = match maintenant.abs_diff(self.vue_le) < UN_JOUR_MS.unsigned_abs() {
            true => self.vue_le,
            false => maintenant,
        };
        let mut venue_de = std::mem::take(&mut self.venue_de);
        if cle_de(cible) != self.cle() {
            // Un lot passe par un nom provisoire au plus.
            if venue_de.len() == 2 {
                venue_de.remove(0);
            }
            venue_de.push((self.chemin.clone(), maintenant));
        }
        self.venue_de.clone_from(&venue_de);
        let a_jour = Self {
            venue_de,
            ..Self::nouvelle(self.couleur, cible, vue_le)
        };
        let change = *self != a_jour;
        *self = a_jour;
        change
    }
}

/// Ce qu'un dossier lu donne à montrer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rapprochement {
    /// Par nom, tel que le dossier l'écrit.
    pub couleurs: HashMap<OsString, Couleur>,
    /// Les étiquettes en savent plus qu'avant : elles sont à écrire.
    pub change: bool,
}

/// Ce qu'est devenu le fichier d'une étiquette quand un autre a pris son nom, sur un disque aux numéros sûrs. Le disque
/// peut ne pas savoir le dire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    /// Il n'existe plus sur ce volume : l'autre l'a remplacé.
    Mort,
    /// Il est ailleurs, peut-être à la corbeille.
    Vivant,
}

/// Ce que le disque a su dire de chaque numéro douteux.
pub type Sorts = HashMap<Identite, Sort>;

/// Un élément dont une étiquette, ou plusieurs, connaît le chemin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Connu {
    /// Son nom dans un dossier, ou son chemin entier.
    pub nom: OsString,
    /// Les numéros des étiquettes que l'élément de ce nom peut avoir remplacés.
    numeros: Vec<Identite>,
}

/// De quoi savoir, sans les étiquettes, si un dossier peut en avoir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AChercher {
    /// Les numéros de toutes les étiquettes.
    numeros: HashSet<Identite>,
    /// Les noms étiquetés de ce dossier, à la dernière nouvelle.
    pub connus: Vec<Connu>,
}

impl AChercher {
    /// Vrai si le dossier vaut d'être lu, sur ce `volume` (`None` : ses numéros ne sont pas sûrs).
    pub fn concerne(&self, volume: Option<u64>) -> bool {
        !self.connus.is_empty() || self.numeros.iter().any(|n| Some(n.0) == volume)
    }

    /// Ce qui peut avoir une étiquette, dans un dossier lu en entier : le reste, peut-être très grand, ne sert plus.
    pub fn candidats(&self, volume: Option<u64>, mut vus: Vec<Vu>) -> Vec<Vu> {
        let noms: HashSet<_> = (self.connus.iter())
            .map(|connu| CleDeChemin::de(&connu.nom))
            .collect();
        vus.retain(|vu| {
            let identite = volume.zip(vu.numero);
            identite.is_some_and(|identite| self.numeros.contains(&identite))
                || !noms.is_empty() && noms.contains(&CleDeChemin::de(&vu.nom))
        });
        vus
    }

    /// Les numéros dont le disque doit dire le [`Sort`] : ceux que n'ont pas ces [`Self::candidats`], alors qu'un autre
    /// fichier y a leur nom.
    pub fn douteux(&self, volume: Option<u64>, vus: &[Vu]) -> HashSet<Identite> {
        let numeros = self.connus.iter().flat_map(|connu| &connu.numeros);
        let mut absents: HashSet<Identite> = numeros
            .filter(|(sur, _)| Some(*sur) == volume)
            .copied()
            .collect();
        for identite in vus.iter().filter_map(|vu| volume.zip(vu.numero)) {
            absents.remove(&identite);
        }
        if absents.is_empty() {
            return absents;
        }
        let noms: HashSet<_> = vus.iter().map(|vu| CleDeChemin::de(&vu.nom)).collect();
        let pris = self.connus.iter();
        let pris = pris.filter(|connu| noms.contains(&CleDeChemin::de(&connu.nom)));
        let numeros = pris.flat_map(|connu| &connu.numeros);
        numeros.filter(|n| absents.contains(n)).copied().collect()
    }
}

/// Les chemins des étiquettes, et les numéros que l'élément de chacun peut avoir remplacés.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CheminsConnus(HashMap<CleDeChemin, Vec<Identite>>);

impl CheminsConnus {
    /// Ceux de ces éléments dont une étiquette connaît le chemin.
    pub fn parmi(&self, chemins: Vec<PathBuf>) -> Vec<Connu> {
        let connus = chemins.into_iter().filter_map(|chemin| {
            let numeros = self.0.get(&CleDeChemin::des_composants(&chemin))?.clone();
            let nom = chemin.into_os_string();
            Some(Connu { nom, numeros })
        });
        connus.collect()
    }
}

/// Voir [`AChercher::douteux`], pour des éléments lus un à un.
pub fn douteux_parmi(lus: &[(Connu, Cible)]) -> HashSet<Identite> {
    let presents: HashSet<_> = lus.iter().filter_map(|(_, c)| c.identite).collect();
    let mut douteux = HashSet::new();
    for (connu, cible) in lus {
        let volume = cible.identite.map(|(volume, _)| volume);
        let numeros = connu.numeros.iter();
        let numeros = numeros.filter(|n| Some(n.0) == volume && !presents.contains(n));
        douteux.extend(numeros);
    }
    douteux
}

/// Toutes les étiquettes. Plusieurs peuvent avoir le même chemin : celles dont le fichier a disparu se gardent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Etiquettes {
    toutes: Vec<Etiquette>,
}

impl Etiquettes {
    pub fn toutes(&self) -> &[Etiquette] {
        &self.toutes
    }

    pub fn est_vide(&self) -> bool {
        self.toutes.is_empty()
    }

    /// Ce qu'il faut pour chercher les étiquettes de `dossier` sur un ouvrier ; `None` s'il n'y en a aucune nulle part.
    pub fn a_chercher(&self, dossier: &Path) -> Option<AChercher> {
        (!self.est_vide()).then(|| {
            let mut connus: HashMap<CleDeChemin, Connu> = HashMap::new();
            for (rang, nom) in self.noms_dans(dossier) {
                let connu = connus.entry(CleDeChemin::de(&nom)).or_insert(Connu {
                    nom,
                    numeros: Vec::new(),
                });
                connu.numeros.extend(self.toutes[rang].numero_du_nom());
            }
            AChercher {
                numeros: self.toutes.iter().filter_map(|e| e.identite).collect(),
                connus: connus.into_values().collect(),
            }
        })
    }

    /// De quoi reconnaître, sur un ouvrier, les éléments étiquetés d'une page ; `None` s'il n'y a aucune étiquette.
    pub fn chemins_connus(&self) -> Option<CheminsConnus> {
        (!self.est_vide()).then(|| {
            let mut connus = CheminsConnus::default();
            for etiquette in &self.toutes {
                let numeros = connus.0.entry(etiquette.cle()).or_default();
                numeros.extend(etiquette.numero_du_nom());
            }
            connus
        })
    }

    /// La couleur que chacun de ces chemins avait à la dernière nouvelle, sans rien vérifier.
    pub fn couleurs_connues(&self, chemins: &[PathBuf]) -> Vec<Option<Couleur>> {
        if chemins.is_empty() {
            return Vec::new();
        }
        let mut couleurs: HashMap<CleDeChemin, &Etiquette> = HashMap::new();
        for etiquette in self
            .toutes
            .iter()
            .filter(|e| matches!(e.place, Place::Vue | Place::Donnee))
        {
            let connue = couleurs.entry(etiquette.cle()).or_insert(etiquette);
            if etiquette.vue_le >= connue.vue_le {
                *connue = etiquette;
            }
        }
        let connue = |chemin: &PathBuf| couleurs.get(&CleDeChemin::des_composants(chemin));
        let couleurs = chemins.iter().map(|chemin| Some(connue(chemin)?.couleur));
        couleurs.collect()
    }

    /// Le rang et le nom des étiquettes de `dossier`.
    fn noms_dans(&self, dossier: &Path) -> impl Iterator<Item = (usize, OsString)> {
        let dossier = CleDeChemin::des_composants(dossier);
        let toutes = self.toutes.iter().enumerate();
        toutes.filter_map(move |(rang, e)| {
            let parent = CleDeChemin::des_composants(e.chemin.parent()?);
            let nom = e.chemin.file_name().filter(|_| parent == dossier)?;
            Some((rang, nom.to_owned()))
        })
    }

    /// Le dossier `dossier`, sur `volume`, vient de se lire en entier, et `vus` en est ce que
    /// [`AChercher::candidats`] a gardé. Retrouve ses
    /// étiquettes, et rafraîchit ce qu'elles savent de leurs fichiers ; `sorts` dit ce qu'il en est des numéros
    /// douteux ([`AChercher::douteux`]). Oublie celles dont le fichier manque ici et ne
    /// s'est plus vu depuis un an.
    pub fn rapprocher(
        &mut self,
        volume: Option<u64>,
        dossier: &Path,
        vus: &[Vu],
        sorts: &Sorts,
        maintenant: i64,
    ) -> Rapprochement {
        let mut rendu = Rapprochement::default();
        if self.est_vide() {
            return rendu;
        }
        let d_ici: Vec<(usize, OsString)> = self.noms_dans(dossier).collect();
        let cibles: Vec<Cible> = (vus.iter())
            .map(|vu| Cible {
                chemin: dossier.join(&vu.nom),
                identite: volume.zip(vu.numero),
                creation: vu.creation,
            })
            .collect();
        let liens = relier(&self.toutes, &cibles, sorts);
        let mut attachees = HashSet::new();
        for (vu, lien) in vus.iter().zip(&liens) {
            if let Some(rang) = *lien {
                (rendu.couleurs).insert(vu.nom.clone(), self.toutes[rang].couleur);
                attachees.insert(rang);
            }
        }
        rendu.change = self.attacher(&cibles, &liens, maintenant);
        rendu.change |= self.retenir_les_vivantes(&cibles, sorts);

        let pris: HashSet<_> = cibles.iter().map(cle_de).collect();
        let mut oubliees = HashSet::new();
        for (rang, _) in d_ici {
            let etiquette = &mut self.toutes[rang];
            if attachees.contains(&rang) {
                continue;
            }
            if maintenant.saturating_sub(etiquette.vue_le) > GARDE_MS {
                oubliees.insert(rang);
            } else if matches!(etiquette.place, Place::Vue | Place::Donnee)
                && !etiquette.tient_a_son_numero(volume)
                && pris.contains(&etiquette.cle())
            {
                etiquette.place = Place::Autre;
                rendu.change = true;
            }
        }
        rendu.change |= !oubliees.is_empty();
        self.oter(&oubliees);
        rendu
    }

    /// La couleur de chacun de ces éléments, lus un à un sans le reste de leur dossier, et vrai si les étiquettes sont
    /// à écrire ; `sorts` vient de [`douteux_parmi`].
    pub fn rapprocher_des_elements(
        &mut self,
        cibles: &[Cible],
        sorts: &Sorts,
        maintenant: i64,
    ) -> (Vec<Option<Couleur>>, bool) {
        let liens = relier(&self.toutes, cibles, sorts);
        let couleurs = liens.iter().map(|&rang| Some(self.toutes[rang?].couleur));
        let couleurs = couleurs.collect();
        let mut change = self.attacher(cibles, &liens, maintenant);
        change |= self.retenir_les_vivantes(cibles, sorts);
        (couleurs, change)
    }

    /// Un fichier à plusieurs noms (des liens physiques) garde celui que son étiquette connaît.
    fn attacher(&mut self, cibles: &[Cible], liens: &[Option<usize>], maintenant: i64) -> bool {
        let mut choisies: HashMap<usize, &Cible> = HashMap::new();
        for (cible, lien) in cibles.iter().zip(liens) {
            let Some(rang) = *lien else { continue };
            let connu = || cle_de(cible) == self.toutes[rang].cle();
            if !choisies.contains_key(&rang) || connu() {
                choisies.insert(rang, cible);
            }
        }
        let mut change = false;
        for (rang, cible) in choisies {
            change |= self.toutes[rang].attacher(cible, maintenant);
        }
        change
    }

    /// Celles dont le fichier vit ailleurs, alors qu'un autre a leur chemin : quand il s'effacera, l'autre ne prendra pas
    /// leur couleur. Vrai s'il y en a.
    fn retenir_les_vivantes(&mut self, cibles: &[Cible], sorts: &Sorts) -> bool {
        let vivant = |i: Identite| sorts.get(&i) == Some(&Sort::Vivant);
        if !sorts.values().any(|sort| *sort == Sort::Vivant) {
            return false;
        }
        let pris: HashSet<_> = cibles.iter().map(cle_de).collect();
        let mut change = false;
        for etiquette in &mut self.toutes {
            if etiquette.numero_du_nom().is_some_and(vivant) && pris.contains(&etiquette.cle()) {
                etiquette.place = Place::Prise;
                change = true;
            }
        }
        change
    }

    fn oter(&mut self, rangs: &HashSet<usize>) {
        if !rangs.is_empty() {
            let mut rang = 0..;
            (self.toutes).retain(|_| rang.next().is_none_or(|rang| !rangs.contains(&rang)));
        }
    }

    /// Récif a renommé ou déplacé des éléments, eux ou un dossier qui les contient, en une seule opération : tous ses
    /// déplacements se suivent ensemble, car des noms ont pu s'échanger. Vrai si une étiquette a changé.
    pub fn suivre(&mut self, suivis: &Deplacements, maintenant: i64) -> bool {
        if self.est_vide() {
            return false;
        }
        // Changer la casse d'un nom ne le prend à personne.
        let cles = suivis.paires().iter();
        let cles = cles.map(|(a, n)| [a, n].map(|c| CleDeChemin::des_composants(c)));
        let arrivees: HashSet<_> = (cles.filter(|[ancien, nouveau]| ancien != nouveau))
            .map(|[_, nouveau]| nouveau)
            .collect();
        let mut change = false;
        for etiquette in &mut self.toutes {
            if etiquette.deja_arrivee(suivis, maintenant) {
                continue;
            }
            if let Some(chemin) = suivis.suivre_d_un_bloc(&etiquette.chemin) {
                etiquette.chemin = chemin;
                etiquette.venue_de.clear();
                if etiquette.place == Place::Vue {
                    etiquette.place = Place::Donnee;
                }
                change = true;
            } else if etiquette.place != Place::Prise && arrivees.contains(&etiquette.cle()) {
                etiquette.place = Place::Prise;
                change = true;
            }
        }
        change
    }
}

fn cle_de(cible: &Cible) -> CleDeChemin {
    CleDeChemin::des_composants(&cible.chemin)
}

#[cfg(all(test, windows))]
mod regles;
#[cfg(test)]
mod tests;
