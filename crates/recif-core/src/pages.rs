//! Les pages (conception, 9) : chacune réunit des dossiers et des fichiers rangés n'importe où, sans les
//! déplacer. Projets et Jeux existent toujours ; l'utilisateur en crée d'autres. Rien ici ne regarde si un
//! élément existe : introuvable, il reste (R1214). Leur fichier, `pages.json`, est lu par [`lire`].

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::chemin::CleDeChemin;
use crate::magasins::ProgrammeChoisi;
use crate::magasins::releve::Releve;
use crate::noms_suivis::{Deplacements, sans_les_remplaces};
use crate::texte::egaux_sans_casse_ni_accents;

pub(crate) mod apparence;
mod fichier;
mod gestes;
mod jeux;

pub use apparence::{Couleur, Picto};
pub use fichier::{Constat, Lecture, lire};
use gestes::Identite;
pub use gestes::{
    Ajout, Apparence, Creation, Defait, GesteDeJeux, GesteDePage, Modification, NOM_DE_PAGE_MAX,
    Nom, NomRefuse, Ordre, Pas, Reglage, Retrait, Suppression,
};
pub use jeux::{ALancer, CleDeJeu, ImageDeJeu, JeuMontre, OrdreDesFiches, ReglagesDeJeu};

const PROJETS: &str = "projets";
const JEUX: &str = "jeux";
const CORBEILLE: &str = "corbeille";
const RECENTS: &str = "recents";

/// Ce qui désigne une page, dans un onglet ou une session : jamais son nom, qui peut changer, et jamais
/// repris par une autre une fois la page supprimée.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct IdPage(String);

impl IdPage {
    pub fn projets() -> Self {
        Self(PROJETS.to_owned())
    }

    pub fn jeux() -> Self {
        Self(JEUX.to_owned())
    }

    fn creee(numero: u64) -> Self {
        Self(format!("page-{numero}"))
    }

    /// Le numéro d'une page créée.
    fn numero(&self) -> Option<u64> {
        self.0.strip_prefix("page-")?.parse().ok()
    }

    /// La corbeille : un lieu d'onglet comme une page, mais ce n'en est pas une (R1403).
    pub fn corbeille() -> Self {
        Self(CORBEILLE.to_owned())
    }

    /// De quoi la reconnaître dans une liste.
    pub fn texte(&self) -> &str {
        &self.0
    }

    /// Les fichiers récents, un lieu comme la corbeille.
    pub fn recents() -> Self {
        Self(RECENTS.to_owned())
    }

    /// Le lieu qu'il désigne ; `None` pour une page.
    pub fn lieu(&self) -> Option<LieuSansPage> {
        let sien = |lieu: &LieuSansPage| lieu.cle() == self.0;
        LieuSansPage::TOUS.into_iter().find(sien)
    }

    /// Un lieu, qui n'est dans aucun fichier des pages : [`Pages::page`] ne le connaît pas.
    pub fn est_un_lieu(&self) -> bool {
        self.lieu().is_some()
    }

    /// Projets et Jeux, que rien ne supprime (R1213), et les lieux.
    pub fn est_reservee(&self) -> bool {
        [PROJETS, JEUX].contains(&self.0.as_str()) || self.est_un_lieu()
    }
}

/// Ce qui s'ouvre dans un onglet comme une page sans en être une. Ce qui agit selon eux les nomme tous : aucun ne
/// doit passer pour une page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LieuSansPage {
    Corbeille,
    Recents,
}

impl LieuSansPage {
    pub const TOUS: [Self; 2] = [Self::Corbeille, Self::Recents];

    fn cle(self) -> &'static str {
        match self {
            Self::Corbeille => CORBEILLE,
            Self::Recents => RECENTS,
        }
    }
}

/// Un dossier ou un fichier d'une page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Element {
    pub chemin: PathBuf,
    pub est_dossier: bool,
    /// Le nom que l'utilisateur lui donne ; sinon, celui du chemin.
    pub nom: Option<String>,
    /// Vides hors de la page Jeux.
    pub jeu: ReglagesDeJeu,
}

impl Element {
    pub fn nouveau(chemin: impl Into<PathBuf>, est_dossier: bool) -> Self {
        Self {
            chemin: chemin.into(),
            est_dossier,
            nom: None,
            jeu: ReglagesDeJeu::default(),
        }
    }

    fn cle(&self) -> CleDeChemin {
        CleDeChemin::des_composants(&self.chemin)
    }

    /// Voir [`Pages::suivre`]. Un programme renommé en autre chose qu'un `.exe` ne se lancerait plus : son chemin
    /// reste.
    fn suivre(&mut self, ou_mene: &OuMene) -> bool {
        let jeu = &mut self.jeu;
        let mut change = false;
        let choisis = [&mut jeu.sauvegardes, &mut jeu.image];
        for chemin in choisis.into_iter().flatten().chain([&mut self.chemin]) {
            if let Some(suivi) = ou_mene(chemin) {
                *chemin = suivi;
                change = true;
            }
        }
        if let Some(programme) = &mut jeu.programme
            && let Some(suivi) = ou_mene(programme.chemin())
            && let Some(suivi) = ProgrammeChoisi::lire(&suivi)
        {
            *programme = suivi;
            change = true;
        }
        change
    }

    /// Les fichiers qu'il désigne : lui-même s'il n'est pas un dossier, le programme et l'image de son jeu.
    fn fichiers(&self) -> impl Iterator<Item = &Path> {
        let programme = self.jeu.programme.as_ref().map(ProgrammeChoisi::chemin);
        let lui_meme = (!self.est_dossier).then_some(&*self.chemin);
        [lui_meme, programme, self.jeu.image.as_deref()]
            .into_iter()
            .flatten()
    }

    /// Prend à `autre`, le même élément, ce que l'utilisateur n'a pas réglé de lui.
    fn combler(&mut self, autre: Self) {
        self.nom = self.nom.take().or(autre.nom);
        let (jeu, autre) = (&mut self.jeu, autre.jeu);
        jeu.programme = jeu.programme.take().or(autre.programme);
        jeu.sauvegardes = jeu.sauvegardes.take().or(autre.sauvegardes);
        jeu.image = jeu.image.take().or(autre.image);
    }
}

/// Ce qu'une page a de plusieurs éléments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    Aucun,
    Certains,
    Tous,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub id: IdPage,
    pub nom: String,
    pub picto: Picto,
    pub couleur: Couleur,
    /// Dans l'ordre choisi, sans doublon. La page Jeux en montre d'autres ([`Pages::jeux`]).
    pub elements: Vec<Element>,
    pub ordre: OrdreDesFiches,
}

impl Page {
    fn projets() -> Self {
        Self::vide(
            IdPage::projets(),
            "Projets",
            Picto::Projets,
            Couleur::Mixage,
        )
    }

    fn jeux() -> Self {
        Self {
            ordre: OrdreDesFiches::ParNom,
            ..Self::vide(IdPage::jeux(), "Jeux", Picto::Jeux, Couleur::Jeux)
        }
    }

    fn vide(id: IdPage, nom: &str, picto: Picto, couleur: Couleur) -> Self {
        Self {
            id,
            nom: nom.to_owned(),
            picto,
            couleur,
            elements: Vec::new(),
            ordre: OrdreDesFiches::Choisi,
        }
    }

    fn cles(&self) -> HashSet<CleDeChemin> {
        self.elements.iter().map(Element::cle).collect()
    }

    /// Combien de ces éléments se montrent sur la page.
    fn presence(&self, voulus: &HashSet<CleDeChemin>, releve: &Releve) -> Presence {
        let ici = if self.id == IdPage::jeux() {
            let jeux = self.rapprocher(releve).into_iter().map(|r| r.jeu);
            let montres = jeux.filter(|jeu| !jeu.reglages.masque);
            let cles = montres.map(|jeu| CleDeChemin::des_composants(&jeu.chemin));
            cles.filter(|cle| voulus.contains(cle)).count()
        } else {
            let elements = self.elements.iter();
            elements.filter(|e| voulus.contains(&e.cle())).count()
        };
        match ici {
            0 => Presence::Aucun,
            n if n == voulus.len() => Presence::Tous,
            _ => Presence::Certains,
        }
    }

    /// Voir [`Pages::suivre`].
    fn suivre(&mut self, ou_mene: &OuMene) -> bool {
        let mut change = false;
        for element in &mut self.elements {
            change |= element.suivre(ou_mene);
        }
        if change {
            self.fondre();
        }
        change
    }

    /// Des éléments d'un même chemin, seul le premier reste ; ce que l'utilisateur n'a pas réglé de lui, il le prend
    /// aux autres. Les réglages d'un jeu trouvé sont à lui, où qu'il soit.
    fn fondre(&mut self) {
        let mut rangs: HashMap<Identite, usize> = HashMap::new();
        for element in std::mem::take(&mut self.elements) {
            match rangs.entry(Identite::de(&element)) {
                Entry::Vacant(place) => {
                    place.insert(self.elements.len());
                    self.elements.push(element);
                }
                Entry::Occupied(place) => self.elements[*place.get()].combler(element),
            }
        }
    }
}

/// Toutes les pages, dans l'ordre où elles se montrent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pages {
    pages: Vec<Page>,
    /// Le numéro de la prochaine page créée : il ne redescend jamais, même la dernière supprimée.
    prochain: u64,
}

impl Default for Pages {
    fn default() -> Self {
        Self {
            pages: vec![Page::projets(), Page::jeux()],
            prochain: 1,
        }
    }
}

/// `nom` sans espaces autour ; `None` s'il n'en reste rien.
fn nom_de_page(nom: &str) -> Option<&str> {
    Some(nom.trim()).filter(|nom| !nom.is_empty())
}

impl Pages {
    pub fn toutes(&self) -> &[Page] {
        &self.pages
    }

    pub fn page(&self, id: &IdPage) -> Option<&Page> {
        self.pages.iter().find(|page| page.id == *id)
    }

    /// La page de ce nom : écrit de même, sinon à la casse et aux accents près. La première, si plusieurs l'ont.
    pub fn nommee(&self, nom: &str) -> Option<&Page> {
        let nom = nom_de_page(nom)?;
        let cherche = |va: &dyn Fn(&str) -> bool| self.pages.iter().find(|page| va(&page.nom));
        cherche(&|celui| celui == nom)
            .or_else(|| cherche(&|celui| egaux_sans_casse_ni_accents(celui, nom)))
    }

    fn page_mut(&mut self, id: &IdPage) -> Option<&mut Page> {
        self.pages.iter_mut().find(|page| page.id == *id)
    }

    /// Vrai si aucune page n'a d'élément.
    pub fn sans_element(&self) -> bool {
        self.pages.iter().all(|page| page.elements.is_empty())
    }

    /// Ce que chaque page, dans l'ordre, montre de ces éléments ; Jeux, d'après `releve`.
    pub fn presences(&self, chemins: &[PathBuf], releve: &Releve) -> Vec<Presence> {
        let voulus = cles(chemins);
        let pages = self.pages.iter();
        pages.map(|page| page.presence(&voulus, releve)).collect()
    }

    fn id_neuf(&mut self) -> IdPage {
        loop {
            let id = IdPage::creee(self.prochain);
            self.prochain = self.prochain.wrapping_add(1);
            if self.page(&id).is_none() {
                return id;
            }
        }
    }

    /// Une page vide de plus, la dernière ; `None` si `nom` est vide.
    pub fn creer(&mut self, nom: &str, picto: Picto, couleur: Couleur) -> Option<IdPage> {
        let nom = nom_de_page(nom)?;
        let id = self.id_neuf();
        self.pages.push(Page::vide(id.clone(), nom, picto, couleur));
        Some(id)
    }

    /// Un autre nom, un autre pictogramme, une autre couleur ; faux, sans rien changer, si la page
    /// n'existe pas ou si `nom` est vide.
    pub fn modifier(&mut self, id: &IdPage, nom: &str, picto: Picto, couleur: Couleur) -> bool {
        let (Some(page), Some(nom)) = (self.page_mut(id), nom_de_page(nom)) else {
            return false;
        };
        nom.clone_into(&mut page.nom);
        page.picto = picto;
        page.couleur = couleur;
        true
    }

    /// Retire et rend la page `id` ; `None` pour Projets et Jeux, qui restent (R1213).
    pub fn supprimer(&mut self, id: &IdPage) -> Option<Page> {
        if id.est_reservee() {
            return None;
        }
        let rang = self.pages.iter().position(|page| page.id == *id)?;
        Some(self.pages.remove(rang))
    }

    /// Récif a renommé ou déplacé des éléments, d'un bloc, eux ou un dossier qui les contient : chacun prend son
    /// nouveau chemin, à son rang, comme les fichiers choisis pour un jeu. Deux éléments arrivés au même chemin
    /// n'en font qu'un, le premier (R1227). Vrai si l'un d'eux a changé.
    pub fn suivre(&mut self, suivis: &Deplacements) -> bool {
        self.suivre_vers(&|chemin| suivis.suivre_d_un_bloc(chemin))
    }

    fn suivre_vers(&mut self, ou_mene: &OuMene) -> bool {
        let mut change = false;
        for page in &mut self.pages {
            change |= page.suivre(ou_mene);
        }
        change
    }

    /// [`Self::suivre`], pour une salve de la surveillance d'un dossier, faite par n'importe quel programme, un
    /// renommage après l'autre.
    /// Beaucoup enregistrent, ou se mettent à jour, en écartant l'ancien sous un autre nom, et la page
    /// garderait cet ancien-là : un fichier de page n'y suit pas son propre renommage, ni un dossier celui
    /// d'un nom repris à la fin de la salve, par un autre déplacement ou par un des `crees` (R1226).
    pub fn suivre_de_vue(
        &mut self,
        deplacements: &[(PathBuf, PathBuf)],
        crees: &[PathBuf],
    ) -> bool {
        if self.sans_element() {
            return false;
        }
        let elements = self.pages.iter().flat_map(|page| &page.elements);
        let fichiers: HashSet<CleDeChemin> = (elements.flat_map(Element::fichiers))
            .map(CleDeChemin::des_composants)
            .collect();
        let mut suivis = sans_les_remplaces(deplacements, crees);
        suivis.retain(|(ancien, _)| !fichiers.contains(&CleDeChemin::des_composants(ancien)));
        let suivis = Deplacements::de(suivis);
        self.suivre_vers(&|chemin| suivis.suivre_chemin(chemin))
    }
}

/// Où mène un chemin après des déplacements ; `None` s'il s'écrit comme avant.
type OuMene<'a> = dyn Fn(&Path) -> Option<PathBuf> + 'a;

fn cles(chemins: &[PathBuf]) -> HashSet<CleDeChemin> {
    (chemins.iter())
        .map(|chemin| CleDeChemin::des_composants(chemin))
        .collect()
}

#[cfg(test)]
mod regles;
#[cfg(test)]
mod tests;
