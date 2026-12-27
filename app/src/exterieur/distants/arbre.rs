//! Ce qu'une copie va prendre chez l'hôte ([`super::listeur`] le liste), et ce qui en est laissé de côté.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::iter;
use std::mem;
use std::path::PathBuf;

use recif_core::distant::{CheminDistant, Defaut, Manquant, NomDistant};

/// Les échecs que garde `Bilan::erreurs`.
const ECHECS_DITS: usize = 3;
/// Ce que les manquants dits un par un prennent, au plus ; les suivants se comptent seulement.
const MANQUANTS_MAX: usize = 4 << 20;

pub(super) const DEJA_PRIS: &str = "Ignoré : son nom était déjà pris.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Quoi {
    Dossier {
        modifie: Option<i64>,
    },
    Fichier {
        taille: u64,
        modifie: Option<i64>,
    },
    /// Il a échoué : il n'arrive pas.
    Rate,
}

impl Quoi {
    pub fn est_un_dossier(self) -> bool {
        matches!(self, Self::Dossier { .. })
    }
}

/// Un élément à copier. Ses chemins se refont à la demande : gardés entiers, ils rempliraient la mémoire.
#[derive(Debug)]
pub(super) struct Element {
    /// Le rang de son dossier ; `None` : au premier niveau.
    pub parent: Option<usize>,
    pub nom: NomDistant,
    /// Son nom sur ce PC, si ce n'est pas le même.
    pub corrige: Option<Box<OsStr>>,
    pub quoi: Quoi,
}

/// Les éléments, chaque dossier avant son contenu, et ce qui a déjà été laissé de côté.
#[derive(Debug, Default)]
pub(super) struct Arbre {
    pub elements: Vec<Element>,
    /// La somme des tailles dites.
    pub octets: u64,
    pub liens: usize,
    pub speciaux: usize,
    /// Le rang des dossiers à qui il manque quelque chose.
    pub incomplets: BTreeSet<usize>,
    pub rates: usize,
    /// Les dossiers à part : avec eux manque tout ce qu'ils contiennent.
    pub dossiers_rates: usize,
    /// Les premiers échecs, prêts à dire.
    pub erreurs: Vec<String>,
    pub manquants: Vec<Manquant>,
    /// Combien n'y tiennent pas.
    pub manquants_tus: usize,
    /// La mémoire qu'ils prennent.
    dits: usize,
}

impl Arbre {
    /// Compte l'échec de `nom`, du dossier `parent`, et dit pourquoi.
    pub fn rater(&mut self, parent: Option<usize>, nom: &NomDistant, pourquoi: Cow<'static, str>) {
        self.rates += 1;
        self.echouer(parent, nom, Defaut::Rate, pourquoi);
    }

    fn echouer(
        &mut self,
        parent: Option<usize>,
        nom: &NomDistant,
        defaut: Defaut,
        pourquoi: Cow<'static, str>,
    ) {
        self.incomplets.extend(parent);
        self.manquer(parent, nom, defaut, pourquoi);
        self.citer_le_dernier();
    }

    /// Le dernier manquant est un échec : il est peut-être des premiers.
    fn citer_le_dernier(&mut self) {
        if let Some(manquant) = self.manquants.last().filter(|_| self.manquants_tus == 0)
            && self.erreurs.len() < ECHECS_DITS
        {
            self.erreurs.push(manquant.dit());
        }
    }

    /// Dit ce qu'a `nom`, du dossier `parent`.
    pub fn manquer(
        &mut self,
        parent: Option<usize>,
        nom: &NomDistant,
        defaut: Defaut,
        raison: Cow<'static, str>,
    ) {
        if self.dits >= MANQUANTS_MAX {
            self.manquants_tus += 1;
            return;
        }
        let mut noms: Vec<_> = parent.into_iter().flat_map(|p| self.lignee(p)).collect();
        noms.reverse();
        let noms = noms.into_iter().map(|rang| &self.elements[rang].nom);
        let noms: Vec<_> = noms.chain([nom]).map(NomDistant::affiche).collect();
        self.retenir(noms.join("/"), defaut, raison);
    }

    fn retenir(&mut self, chemin: String, defaut: Defaut, raison: Cow<'static, str>) {
        self.dits += size_of::<Manquant>() + chemin.len() + raison.len();
        self.manquants.push(Manquant {
            chemin,
            defaut,
            raison,
        });
    }

    /// Dit ce qu'a l'élément où mènent ces `noms`, qui n'est pas dans l'arbre ; un échec se compte.
    pub fn dire(&mut self, noms: &[NomDistant], defaut: Defaut, raison: Cow<'static, str>) {
        let rate = defaut == Defaut::Rate;
        self.rates += usize::from(rate);
        if self.dits >= MANQUANTS_MAX {
            self.manquants_tus += 1;
            return;
        }
        let noms: Vec<_> = noms.iter().map(NomDistant::affiche).collect();
        self.retenir(noms.join("/"), defaut, raison);
        if rate {
            self.citer_le_dernier();
        }
    }

    /// De même, d'un élément de l'arbre.
    pub fn signaler(&mut self, rang: usize, defaut: Defaut, raison: impl Into<Cow<'static, str>>) {
        let element = &self.elements[rang];
        let (parent, nom) = (element.parent, element.nom.clone());
        self.manquer(parent, &nom, defaut, raison.into());
    }

    /// L'élément de ce `rang` a échoué : il n'arrivera pas, et manquera à son dossier.
    pub fn abandonner(&mut self, rang: usize, pourquoi: impl Into<Cow<'static, str>>) {
        let element = &mut self.elements[rang];
        let etait = mem::replace(&mut element.quoi, Quoi::Rate);
        let (nom, parent) = (element.nom.clone(), element.parent);
        if etait.est_un_dossier() {
            self.dossiers_rates += 1;
            self.echouer(parent, &nom, Defaut::DossierRate, pourquoi.into());
        } else {
            self.rater(parent, &nom, pourquoi.into());
        }
    }

    /// Vrai si son dossier a échoué, et lui avec : rien ne le dit une seconde fois.
    pub fn suit_son_dossier(&mut self, rang: usize) -> bool {
        let parent = self.elements[rang].parent;
        let perdu = parent.is_some_and(|parent| self.elements[parent].quoi == Quoi::Rate);
        if perdu {
            self.elements[rang].quoi = Quoi::Rate;
        }
        perdu
    }

    /// Pour chaque élément de premier niveau, le rang de tout ce qui y est, lui en tête, chaque dossier avant son contenu.
    pub fn par_racine(&self) -> Vec<Vec<usize>> {
        let mut racines = Vec::with_capacity(self.elements.len());
        let mut groupes: Vec<Vec<usize>> = Vec::new();
        for (rang, element) in self.elements.iter().enumerate() {
            // Son dossier est avant lui ; le premier niveau, en tête.
            let racine = element.parent.map_or(rang, |parent| racines[parent]);
            racines.push(racine);
            if element.parent.is_none() {
                groupes.push(Vec::new());
            }
            groupes[racine].push(rang);
        }
        groupes
    }

    /// `rang`, puis chaque dossier au-dessus.
    pub fn lignee(&self, rang: usize) -> impl Iterator<Item = usize> {
        iter::successors(Some(rang), |&rang| self.elements[rang].parent)
    }

    /// L'élément de premier niveau où est celui-ci.
    pub fn racine(&self, rang: usize) -> usize {
        self.lignee(rang).last().unwrap_or(rang)
    }

    /// Son chemin chez l'hôte, depuis `de`.
    pub fn la_bas(&self, de: &CheminDistant, rang: usize) -> CheminDistant {
        let mut lignee: Vec<_> = self.lignee(rang).collect();
        lignee.reverse();
        let noms = lignee.iter().map(|&rang| &self.elements[rang].nom);
        noms.fold(de.clone(), |chemin, nom| chemin.joindre(nom))
    }

    /// Son chemin sur ce PC, depuis le dossier où tout s'écrit.
    pub fn ici(&self, rang: usize) -> PathBuf {
        let mut lignee: Vec<_> = self.lignee(rang).collect();
        lignee.reverse();
        lignee.iter().map(|&rang| self.nom_ici(rang)).collect()
    }

    pub fn nom_ici(&self, rang: usize) -> OsString {
        let element = &self.elements[rang];
        match &element.corrige {
            Some(corrige) => corrige.clone().into_os_string(),
            // Le même : il est donc en UTF-8.
            None => String::from_utf8_lossy(element.nom.octets())
                .into_owned()
                .into(),
        }
    }

    /// Le nom qu'il a finalement pris.
    pub fn nommer(&mut self, rang: usize, nom: OsString) {
        self.elements[rang].corrige = Some(nom.into_boxed_os_str());
    }

    pub fn est_corrige(&self, rang: usize) -> bool {
        self.elements[rang].corrige.is_some()
    }
}
