//! `pages.json` (R1202) : ce que l'utilisateur a rangé à la main ne se perd jamais en silence. Tout ce qui se
//! lit se garde, et ce qui ne se lit pas se compte.

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Map, Value};

use super::{
    CleDeJeu, Couleur, Element, IdPage, Identite, OrdreDesFiches, Page, Pages, Picto,
    ReglagesDeJeu, nom_de_page,
};
use crate::magasins::{Magasin, ProgrammeChoisi};
use crate::session::CheminRetenu;
use crate::stockage::lire_octets;

/// La 2 conserve les réglages et l'ordre des jeux. La 3 permet de supprimer les pages
/// d'origine. Un ancien Récif les recréerait, il ne doit donc pas réécrire le fichier.
const VERSION: u64 = 3;

/// Les pages lues, et ce qu'il faut savoir de leur fichier.
#[derive(Debug)]
pub struct Lecture {
    pub pages: Pages,
    pub constat: Constat,
}

/// L'état de `pages.json`.
#[derive(Debug)]
pub enum Constat {
    /// Absent, ou lu en entier.
    Bon,
    /// Tant de valeurs illisibles ont été écartées : le fichier est à mettre de côté avant d'être réécrit.
    Pertes(usize),
    /// Rien ne s'y lit : à mettre de côté avant d'être réécrit.
    Abime,
    /// Écrit par un Récif plus récent, à cette version : à ne jamais réécrire. Ce qui se lit se montre.
    PlusRecent(u64),
    /// Il existe peut-être, mais Windows ne l'a pas laissé lire : à ne pas réécrire.
    Illisible(io::Error),
}

/// Lit `chemin`, sans y toucher.
pub fn lire(chemin: &Path) -> Lecture {
    let (pages, constat) = match lire_octets(chemin) {
        Ok(Some(octets)) => analyser(&octets),
        Ok(None) => (Pages::default(), Constat::Bon),
        Err(e) => (Pages::default(), Constat::Illisible(e)),
    };
    Lecture { pages, constat }
}

#[derive(Deserialize)]
struct FichierLu {
    version: u64,
    #[serde(default)]
    prochain: Value,
    #[serde(default)]
    pages: Value,
}

pub(super) fn analyser(octets: &[u8]) -> (Pages, Constat) {
    let Ok(fichier) = serde_json::from_slice::<FichierLu>(octets) else {
        return (Pages::default(), Constat::Abime);
    };
    let mut pertes = 0;
    let (pages, constat) = match fichier.pages {
        Value::Array(lues) => {
            let lues = lues.into_iter();
            let lues = lues.filter_map(|page| lire_une_page(page, fichier.version, &mut pertes));
            let prochain = fichier.prochain.as_u64().unwrap_or(1);
            let pages = rassembler(lues.collect(), prochain, fichier.version);
            let constat = match pertes {
                0 => Constat::Bon,
                pertes => Constat::Pertes(pertes),
            };
            (pages, constat)
        }
        _ => (Pages::default(), Constat::Abime),
    };
    if fichier.version > VERSION {
        return (pages, Constat::PlusRecent(fichier.version));
    }
    (pages, constat)
}

/// Une page sans identifiant, ou qui a celui d'une autre ou d'un lieu, en reçoit un neuf.
fn rassembler(lues: Vec<(Option<IdPage>, Page)>, prochain: u64, version: u64) -> Pages {
    let numeros = lues.iter().filter_map(|(id, _)| id.as_ref()?.numero());
    let apres_eux = numeros.map(|numero| numero.saturating_add(1));
    let mut pages = Pages {
        prochain: apres_eux.fold(prochain, u64::max),
        pages: Vec::new(),
    };
    for (id, page) in lues {
        let id = id.filter(|id| !id.est_un_lieu() && pages.page(id).is_none());
        let id = id.unwrap_or_else(|| pages.id_neuf());
        pages.pages.push(Page { id, ..page });
    }
    if version < 3 {
        for (rang, page) in [Page::projets(), Page::jeux()].into_iter().enumerate() {
            if pages.page(&page.id).is_none() {
                pages.pages.insert(rang.min(pages.pages.len()), page);
            }
        }
    }
    pages
}

/// La page et l'identifiant qu'elle demande. Un champ illisible garde sa valeur de départ, et le reste de la
/// page tient ; `None` si rien n'y ressemble à une page.
fn lire_une_page(page: Value, version: u64, pertes: &mut usize) -> Option<(Option<IdPage>, Page)> {
    let Value::Object(mut champs) = page else {
        *pertes += 1;
        return None;
    };
    let id = texte(&champs, "id").map(|id| IdPage(id.to_owned()));
    let mut page = [Page::projets(), Page::jeux()]
        .into_iter()
        .find(|page| id.as_ref() == Some(&page.id))
        .unwrap_or_else(|| {
            let (picto, couleur) = (Picto::default(), Couleur::default());
            Page::vide(IdPage(String::new()), "Page sans nom", picto, couleur)
        });
    *pertes += usize::from(id.is_none());
    let nom = texte(&champs, "nom").and_then(nom_de_page);
    poser(&mut page.nom, nom.map(str::to_owned), pertes);
    let picto = texte(&champs, "picto").and_then(Picto::de);
    poser(&mut page.picto, picto, pertes);
    let couleur = texte(&champs, "couleur").and_then(Couleur::de);
    poser(&mut page.couleur, couleur, pertes);
    let des_jeux = page.id == IdPage::jeux();
    let ordre = champs.remove("ordre").filter(|_| des_jeux);
    let Some(Value::Array(elements)) = champs.remove("elements") else {
        *pertes += 1;
        return Some((id, page));
    };
    let mut vus = HashSet::new();
    for element in elements {
        match lire_un_element(element, des_jeux, pertes) {
            Some(element) if vus.insert(Identite::de(&element)) => page.elements.push(element),
            Some(_) => {}
            None => *pertes += 1,
        }
    }
    match ordre {
        Some(ordre) => {
            let ordre = ordre.as_str().and_then(OrdreDesFiches::de);
            poser(&mut page.ordre, ordre, pertes);
        }
        // Elle n'en avait qu'un : celui où l'utilisateur les a rangés.
        None if des_jeux && version == 1 && page.elements.len() > 1 => {
            page.ordre = OrdreDesFiches::Choisi;
        }
        None => {}
    }
    Some((id, page))
}

impl OrdreDesFiches {
    fn nom(self) -> &'static str {
        match self {
            Self::Choisi => "choisi",
            Self::ParNom => "nom",
        }
    }

    fn de(nom: &str) -> Option<Self> {
        [Self::Choisi, Self::ParNom]
            .into_iter()
            .find(|ordre| ordre.nom() == nom)
    }
}

fn texte<'a>(champs: &'a Map<String, Value>, nom: &str) -> Option<&'a str> {
    champs.get(nom)?.as_str().filter(|texte| !texte.is_empty())
}

fn poser<T>(champ: &mut T, lu: Option<T>, pertes: &mut usize) {
    match lu {
        Some(lu) => *champ = lu,
        None => *pertes += 1,
    }
}

/// `None` s'il ne se lit pas, ou si son chemin est relatif. Un réglage de jeu illisible se perd seul.
fn lire_un_element(mut element: Value, des_jeux: bool, pertes: &mut usize) -> Option<Element> {
    let jeu = element.as_object_mut().and_then(|e| e.remove("jeu"));
    let ecrit: ElementEcrit = serde_json::from_value(element).ok()?;
    let chemin = PathBuf::from(&ecrit.chemin);
    if !chemin.is_absolute() {
        return None;
    }
    let jeu = jeu.filter(|_| des_jeux);
    Some(Element {
        chemin,
        est_dossier: ecrit.est_dossier,
        nom: ecrit.nom,
        jeu: jeu.map_or_else(ReglagesDeJeu::default, |jeu| lire_un_jeu(&jeu, pertes)),
    })
}

fn lire_un_jeu(jeu: &Value, pertes: &mut usize) -> ReglagesDeJeu {
    let mut lire = |nom: &str| jeu.get(nom).filter(|valeur| !valeur.is_null());
    let magasin = lire("magasin");
    let masque = lire("masque");
    let chemins = ["programme", "sauvegardes", "image"].map(&mut lire);
    let mut reglages = ReglagesDeJeu::default();
    if !jeu.is_object() {
        *pertes += 1;
    }
    if let Some(magasin) = magasin {
        let trouve = magasin.as_str().and_then(Magasin::de).and_then(|magasin| {
            let id = jeu.get("id")?.as_str()?.to_owned();
            Some(CleDeJeu { magasin, id })
        });
        poser(&mut reglages.trouve, trouve.map(Some), pertes);
    }
    if let Some(masque) = masque {
        poser(&mut reglages.masque, masque.as_bool(), pertes);
    }
    let [programme, sauvegardes, image] = chemins.map(|valeur| valeur.map(chemin_entier));
    if let Some(programme) = programme {
        let programme = programme.and_then(|chemin| ProgrammeChoisi::lire(&chemin));
        poser(&mut reglages.programme, programme.map(Some), pertes);
    }
    if let Some(sauvegardes) = sauvegardes {
        poser(&mut reglages.sauvegardes, sauvegardes.map(Some), pertes);
    }
    if let Some(image) = image {
        poser(&mut reglages.image, image.map(Some), pertes);
    }
    reglages
}

fn chemin_entier(valeur: &Value) -> Option<PathBuf> {
    let retenu = CheminRetenu::deserialize(valeur).ok()?;
    Some(PathBuf::from(&retenu)).filter(|chemin| chemin.is_absolute())
}

#[derive(Serialize, Deserialize)]
struct ElementEcrit {
    chemin: CheminRetenu,
    est_dossier: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    nom: Option<String>,
    /// Se lit à part ([`lire_un_jeu`]).
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    jeu: Option<JeuEcrit>,
}

#[derive(Serialize)]
struct JeuEcrit {
    #[serde(skip_serializing_if = "Option::is_none")]
    magasin: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    masque: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    programme: Option<CheminRetenu>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sauvegardes: Option<CheminRetenu>,
    #[serde(skip_serializing_if = "Option::is_none")]
    image: Option<CheminRetenu>,
}

impl JeuEcrit {
    /// `None` si rien n'est réglé.
    fn de(jeu: &ReglagesDeJeu) -> Option<Self> {
        let trouve = jeu.trouve.as_ref();
        (*jeu != ReglagesDeJeu::default()).then(|| Self {
            magasin: trouve.map(|jeu| jeu.magasin.cle()),
            id: trouve.map(|jeu| jeu.id.clone()),
            masque: jeu.masque,
            programme: jeu.programme.as_ref().map(|exe| exe.chemin().into()),
            sauvegardes: jeu.sauvegardes.as_deref().map(CheminRetenu::from),
            image: jeu.image.as_deref().map(CheminRetenu::from),
        })
    }
}

impl From<&Element> for ElementEcrit {
    fn from(element: &Element) -> Self {
        Self {
            chemin: element.chemin.as_path().into(),
            est_dossier: element.est_dossier,
            nom: element.nom.clone(),
            jeu: JeuEcrit::de(&element.jeu),
        }
    }
}

#[derive(Serialize)]
struct PageEcrite<'a> {
    id: &'a IdPage,
    nom: &'a str,
    picto: &'static str,
    couleur: &'static str,
    /// La seule page Jeux en a un.
    #[serde(skip_serializing_if = "Option::is_none")]
    ordre: Option<&'static str>,
    elements: Vec<ElementEcrit>,
}

#[derive(Serialize)]
struct FichierEcrit<'a> {
    version: u64,
    prochain: u64,
    pages: Vec<PageEcrite<'a>>,
}

/// Le contenu de `pages.json`.
impl Serialize for Pages {
    fn serialize<S: Serializer>(&self, sortie: S) -> Result<S::Ok, S::Error> {
        FichierEcrit {
            version: VERSION,
            prochain: self.prochain,
            pages: self.pages.iter().map(PageEcrite::from).collect(),
        }
        .serialize(sortie)
    }
}

impl<'a> From<&'a Page> for PageEcrite<'a> {
    fn from(page: &'a Page) -> Self {
        Self {
            id: &page.id,
            nom: &page.nom,
            picto: page.picto.nom(),
            couleur: page.couleur.nom(),
            ordre: (page.id == IdPage::jeux()).then(|| page.ordre.nom()),
            elements: page.elements.iter().map(ElementEcrit::from).collect(),
        }
    }
}
