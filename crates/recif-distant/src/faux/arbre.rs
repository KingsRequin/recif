//! Les éléments d'un faux hôte, et ce que ses liens veulent dire.

use std::cell::RefCell;
use std::collections::BTreeMap;

use recif_core::distant::noms::sans_casse;
use recif_core::distant::{CheminDistant, Etat, Genre, NomDistant, Panne};

use super::DATE;

/// Au-delà, des liens tournent en rond (la limite de Linux).
const LIENS_MAX: usize = 40;

#[derive(Clone)]
pub(super) enum Contenu {
    /// D'un dossier ou d'un élément spécial.
    Aucun,
    Octets(Vec<u8>),
    Zeros(u64),
    /// Ce qui est écrit dans un lien.
    Cible(Vec<u8>),
}

#[derive(Clone)]
pub(super) struct Noeud {
    /// Sa taille ne compte pas : voir [`Self::etat`].
    pub etat: Etat,
    pub contenu: Contenu,
    /// La taille que dit l'hôte, si ce n'est pas la vraie.
    pub taille_dite: Option<u64>,
}

impl Noeud {
    fn nouveau(genre: Genre, droits: u32, contenu: Contenu) -> Self {
        let etat = Etat {
            genre,
            taille: 0,
            modifie: Some(DATE),
            droits: Some(droits),
            proprietaire: Some(0),
            groupe: Some(0),
        };
        Self {
            etat,
            contenu,
            taille_dite: None,
        }
    }

    pub fn dossier() -> Self {
        Self::nouveau(Genre::Dossier, 0o755, Contenu::Aucun)
    }

    pub fn fichier(contenu: Contenu) -> Self {
        Self::nouveau(Genre::Fichier, 0o644, contenu)
    }

    pub fn lien(cible: Vec<u8>) -> Self {
        Self::nouveau(Genre::Lien, 0o777, Contenu::Cible(cible))
    }

    pub fn special() -> Self {
        Self::nouveau(Genre::Special, 0o644, Contenu::Aucun)
    }

    pub fn etat(&self) -> Etat {
        let taille = match &self.contenu {
            Contenu::Aucun => 4096,
            Contenu::Octets(octets) | Contenu::Cible(octets) => octets.len() as u64,
            Contenu::Zeros(taille) => *taille,
        };
        Etat {
            taille: self.taille_dite.unwrap_or(taille),
            ..self.etat
        }
    }
}

/// Chaque élément sous son vrai chemin ; la racine y est toujours.
pub(super) struct Arbre {
    noeuds: BTreeMap<CheminDistant, Noeud>,
    /// Sous ce dossier, `A` et `a` sont le même élément.
    pub sans_casse: Option<CheminDistant>,
    /// Comme un vrai téléphone : un nom regardé sous une autre casse, accent compris, mène encore à son élément une fois celui-ci
    /// renommé. Les listes ne le disent pas, et `a` vu pour `A` s'oublie bien.
    fantomes: RefCell<BTreeMap<CheminDistant, CheminDistant>>,
    /// Des dossiers qui se contiennent eux-mêmes, et sous quel nom.
    pub boucles: Vec<(CheminDistant, NomDistant)>,
}

impl Default for Arbre {
    fn default() -> Self {
        Self {
            noeuds: [(CheminDistant::racine(), Noeud::dossier())].into(),
            sans_casse: None,
            fantomes: RefCell::default(),
            boucles: Vec::new(),
        }
    }
}

impl Arbre {
    pub fn noeud(&self, chemin: &CheminDistant) -> Option<&Noeud> {
        self.noeuds.get(chemin)
    }

    pub fn noeud_mut(&mut self, chemin: &CheminDistant) -> Option<&mut Noeud> {
        self.noeuds.get_mut(chemin)
    }

    /// La racine d'abord.
    pub fn tous(&self) -> impl Iterator<Item = (&CheminDistant, &Noeud)> {
        self.noeuds.iter()
    }

    /// Pose `noeud`, et les dossiers qui manquent au-dessus.
    pub fn poser(&mut self, chemin: &CheminDistant, noeud: Noeud) {
        let mut dessus = chemin.parent();
        while let Some(dossier) = dessus.filter(|dossier| !self.noeuds.contains_key(dossier)) {
            dessus = dossier.parent();
            self.noeuds.insert(dossier, Noeud::dossier());
        }
        self.noeuds.insert(chemin.clone(), noeud);
    }

    /// Retire un élément, et ce qu'il contient.
    pub fn oter(&mut self, chemin: &CheminDistant) {
        self.noeuds.retain(|autre, _| !autre.est_dans(chemin));
    }

    /// Ce qu'un dossier contient directement, dans un ordre que rien ne promet.
    pub fn enfants(
        &self,
        dossier: &CheminDistant,
    ) -> impl Iterator<Item = (NomDistant, &CheminDistant, &Noeud)> {
        let enfants = self.noeuds.iter().rev();
        enfants.filter_map(move |(chemin, noeud)| {
            let nom = chemin.nom()?;
            (chemin.parent()? == *dossier).then_some((nom, chemin, noeud))
        })
    }

    /// Donne un autre chemin à un élément, et à ce qu'il contient.
    pub fn deplacer(&mut self, de: &CheminDistant, vers: &CheminDistant) {
        let profondeur = de.segments().count();
        let partent: Vec<_> = (self.noeuds.keys().filter(|c| c.est_dans(de)).cloned()).collect();
        for ancien in partent {
            let dessous = ancien.segments().skip(profondeur);
            let nouveau = dessous.fold(vers.clone(), |chemin, nom| chemin.joindre(&nom));
            if let Some(noeud) = self.noeuds.remove(&ancien) {
                for mene in self.fantomes.get_mut().values_mut() {
                    if *mene == ancien {
                        *mene = nouveau.clone();
                    }
                }
                self.noeuds.insert(nouveau, noeud);
            }
        }
    }

    /// Le vrai chemin d'un élément qui est là, tous ses liens suivis.
    pub fn suivre(&self, chemin: &CheminDistant) -> Result<CheminDistant, Panne> {
        let suivi = self.marcher(chemin, &mut 0);
        let ici = self.situer(chemin).ok().and_then(|ici| self.noeud(&ici));
        match (&suivi, ici.map(|noeud| &noeud.contenu)) {
            // Le lien est là : ce n'est pas lui qui manque.
            (Err(_), Some(Contenu::Cible(_))) => Err(Panne::LienSansFin),
            _ => suivi,
        }
    }

    /// Le vrai chemin d'un élément, qu'il soit là ou non : seuls les liens de son dossier se suivent.
    pub fn situer(&self, chemin: &CheminDistant) -> Result<CheminDistant, Panne> {
        let (Some(dossier), Some(nom)) = (chemin.parent(), chemin.nom()) else {
            return Ok(CheminDistant::racine());
        };
        let dossier = self.marcher(&dossier, &mut 0)?;
        self.un_dossier(&dossier)?;
        if self.boucles.contains(&(dossier.clone(), nom.clone())) {
            return Ok(dossier);
        }
        Ok(self.element(&dossier, &nom))
    }

    /// Le chemin de l'élément `nom` de ce dossier : sous le nom qu'il porte déjà, si seule la casse diffère et qu'elle ne
    /// se distingue pas.
    fn element(&self, dossier: &CheminDistant, nom: &NomDistant) -> CheminDistant {
        let exact = dossier.joindre(nom);
        let plies = (self.sans_casse.as_ref()).is_some_and(|ici| dossier.est_dans(ici));
        if !plies || self.noeuds.contains_key(&exact) {
            return exact;
        }
        let plie = |nom: &NomDistant| sans_casse(nom.octets());
        let voulu = plie(nom);
        let mut memes = self.enfants(dossier).filter(|(nom, ..)| plie(nom) == voulu);
        if let Some((sien, chemin, _)) = memes.next() {
            if !sien.octets().eq_ignore_ascii_case(nom.octets()) {
                (self.fantomes.borrow_mut()).insert(exact, chemin.clone());
            }
            return chemin.clone();
        }
        let fantomes = self.fantomes.borrow();
        let mene = fantomes.get(&exact);
        let mene = mene.filter(|chemin| self.noeuds.contains_key(chemin));
        mene.cloned().unwrap_or(exact)
    }

    /// [`Panne::PasUnDossier`] si l'élément n'en est pas un.
    pub fn un_dossier(&self, chemin: &CheminDistant) -> Result<(), Panne> {
        let genre = self.noeud(chemin).ok_or(Panne::Introuvable)?.etat.genre;
        match genre {
            Genre::Dossier => Ok(()),
            _ => Err(Panne::PasUnDossier),
        }
    }

    fn marcher(&self, chemin: &CheminDistant, liens: &mut usize) -> Result<CheminDistant, Panne> {
        chemin
            .segments()
            .try_fold(CheminDistant::racine(), |ici, nom| {
                self.avancer(ici, &nom, liens)
            })
    }

    /// L'élément `nom` du dossier `ici`, un vrai chemin.
    fn avancer(
        &self,
        ici: CheminDistant,
        nom: &NomDistant,
        liens: &mut usize,
    ) -> Result<CheminDistant, Panne> {
        self.un_dossier(&ici)?;
        if self.boucles.iter().any(|(d, n)| (d, n) == (&ici, nom)) {
            return Ok(ici);
        }
        let la = self.element(&ici, nom);
        let noeud = self.noeud(&la).ok_or(Panne::Introuvable)?;
        let Contenu::Cible(cible) = &noeud.contenu else {
            return Ok(la);
        };
        *liens += 1;
        if *liens > LIENS_MAX {
            return Err(Panne::LienSansFin);
        }
        let depuis = match cible.first() {
            Some(b'/') => CheminDistant::racine(),
            _ => ici,
        };
        let mut segments = cible.split(|&octet| octet == b'/');
        segments.try_fold(depuis, |ici, segment| match segment {
            b"" | b"." => Ok(ici),
            b".." => Ok(ici.parent().unwrap_or(ici)),
            nom => {
                let nom = NomDistant::new(nom).ok_or(Panne::Introuvable)?;
                self.avancer(ici, &nom, liens)
            }
        })
    }
}
