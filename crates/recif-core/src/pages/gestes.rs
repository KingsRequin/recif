//! Les gestes sur une page et ses fiches (R1201) : ajouter, retirer, ranger, nommer, et ceux de la page
//! entière ([`entieres`]). Aucun ne touche au disque, et chacun rend de quoi le défaire, même si la page a
//! changé depuis.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::{Element, IdPage, Pages, cles};
use crate::annulation::{Article, Libelle};
use crate::chemin::CleDeChemin;
use crate::citation::citer;
use crate::format::elements;
use crate::recents;

mod entieres;
mod jeux;
mod pas;
mod places;

pub use entieres::{Apparence, Creation, Modification, NOM_DE_PAGE_MAX, NomRefuse, Suppression};
pub(super) use jeux::Identite;
pub use jeux::{GesteDeJeux, Reglage};
pub use pas::Pas;
use places::{ranger_comme_avant, remettre};

/// Un geste fait sur une page, à défaire par [`Pages::defaire`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GesteDePage {
    Ajout(Ajout),
    Retrait(Retrait),
    Ordre(Ordre),
    Nom(Nom),
    Creation(Creation),
    Modification(Modification),
    Suppression(Suppression),
    /// Tous ceux de la page Jeux.
    Jeux(GesteDeJeux),
    /// Des lignes sorties des Récents : ils sont un lieu, pas une page, et le défont eux-mêmes
    /// ([`recents::Recents::rendre`]).
    Recents(recents::Retrait),
}

/// Ce que [`Pages::ajouter`] a ajouté.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ajout {
    page: IdPage,
    arrives: Vec<CleDeChemin>,
}

impl Ajout {
    pub fn combien(&self) -> usize {
        self.arrives.len()
    }
}

/// Ce que [`Pages::retirer`] a retiré.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Retrait {
    page: IdPage,
    /// Chaque élément et le rang qu'il avait, du premier au dernier.
    pub(super) elements: Vec<(usize, Element)>,
    /// La page d'avant, dans l'ordre.
    avant: Vec<CleDeChemin>,
}

impl Retrait {
    pub fn combien(&self) -> usize {
        self.elements.len()
    }
}

/// L'ordre que [`Pages::deplacer`] a changé.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ordre {
    page: IdPage,
    avant: Vec<CleDeChemin>,
    /// Au clavier seulement ([`Pages::avancer`]).
    pas: Option<PasFait>,
}

/// Un pas au clavier.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PasFait {
    fiches: HashSet<CleDeChemin>,
    /// La touche était tenue depuis le pas d'avant.
    tenue: bool,
}

/// Le nom que [`Pages::nommer`] a changé.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nom {
    page: IdPage,
    chemin: PathBuf,
    avant: Option<String>,
}

/// Ce que [`Pages::defaire`] a pu faire. Seul `Fait` a changé la page ; le reste est à dire à l'utilisateur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum Defait {
    Fait,
    /// La page n'existe plus.
    PagePartie,
    /// La fiche à qui rendre son nom n'est plus sur la page, ou son élément a changé de chemin.
    FichePartie,
    /// Rien de ce qui avait été ajouté n'est encore sur la page, à ce chemin.
    AjoutsPartis,
    /// La page créée a, depuis, d'autres éléments que les siens : elle reste.
    PageRemplie,
    /// La page est déjà comme avant le geste.
    DejaFait,
}

impl GesteDePage {
    fn page(&self) -> IdPage {
        match self {
            Self::Ajout(Ajout { page, .. })
            | Self::Retrait(Retrait { page, .. })
            | Self::Ordre(Ordre { page, .. })
            | Self::Nom(Nom { page, .. })
            | Self::Creation(Creation { page, .. })
            | Self::Modification(Modification { page, .. }) => page.clone(),
            Self::Suppression(suppression) => suppression.page.id.clone(),
            Self::Jeux(_) => IdPage::jeux(),
            Self::Recents(_) => IdPage::recents(),
        }
    }

    /// Vrai si ce geste continue `dernier` : un pas de plus des mêmes fiches, la touche restée tenue. Défaire
    /// `dernier` défait alors les deux.
    pub fn prolonge(&self, dernier: &Self) -> bool {
        let (pas, avant) = match (self, dernier) {
            (Self::Ordre(ordre), Self::Ordre(dernier)) if ordre.page == dernier.page => {
                (&ordre.pas, &dernier.pas)
            }
            (Self::Jeux(ordre), Self::Jeux(dernier)) => (&ordre.pas, &dernier.pas),
            _ => return false,
        };
        let (Some(pas), Some(avant)) = (pas, avant) else {
            return false;
        };
        pas.tenue && pas.fiches == avant.fiches
    }

    /// Ce qu'« Annuler » en dit : « le retrait de 2 éléments de la page ».
    pub fn libelle(&self) -> Libelle {
        let (article, nom) = match self {
            Self::Jeux(geste) => return geste.libelle(),
            Self::Ajout(ajout) => (
                Article::Elide,
                format!("ajout de {} à une page", elements(ajout.combien())),
            ),
            Self::Retrait(retrait) => (
                Article::Le,
                format!("retrait de {} de la page", elements(retrait.combien())),
            ),
            Self::Recents(retrait) => (
                Article::Le,
                format!("retrait de {} des Récents", elements(retrait.combien())),
            ),
            Self::Ordre(_) => (Article::Le, "nouvel ordre de la page".to_owned()),
            Self::Nom(nom) => {
                let nom = citer(&vrai_nom(&nom.chemin));
                (Article::Le, format!("nouveau nom de {nom} sur la page"))
            }
            Self::Creation(creation) => (
                Article::La,
                format!("création de la page {}", citer(&creation.nom)),
            ),
            Self::Modification(modification) => (
                Article::La,
                format!("modification de la page {}", citer(&modification.avant.nom)),
            ),
            Self::Suppression(suppression) => (
                Article::La,
                format!("suppression de la page {}", citer(&suppression.page.nom)),
            ),
        };
        Libelle { article, nom }
    }
}

/// Le nom d'une fiche à qui l'utilisateur n'en a pas donné : le dernier de son chemin, ou lui tout entier.
pub(super) fn vrai_nom(chemin: &Path) -> String {
    let nom = chemin.file_name().unwrap_or(chemin.as_os_str());
    nom.to_string_lossy().into_owned()
}

/// Le nom que donne cette saisie à une fiche dont le vrai est `vrai` ; `None` s'il est vide, ou le même.
fn nom_saisi(saisie: &str, vrai: &str) -> Option<String> {
    let nom: String = saisie.chars().filter(|c| !c.is_control()).collect();
    Some(nom.trim().to_owned()).filter(|nom| !nom.is_empty() && *nom != vrai)
}

impl Pages {
    /// Ajoute à la fin de la page ce qu'elle n'a pas déjà, au même chemin ; un chemin relatif ne désigne
    /// rien. `None` si rien n'est arrivé.
    pub fn ajouter(
        &mut self,
        id: &IdPage,
        elements: impl IntoIterator<Item = Element>,
    ) -> Option<Ajout> {
        let page = self.page_mut(id)?;
        let mut presents = page.cles();
        let mut arrives = Vec::new();
        for element in elements {
            let cle = element.cle();
            if element.chemin.is_absolute() && presents.insert(cle.clone()) {
                arrives.push(cle);
                page.elements.push(element);
            }
        }
        (!arrives.is_empty()).then(|| Ajout {
            page: id.clone(),
            arrives,
        })
    }

    /// Retire ces chemins de la page, pas du disque ; `None` si elle n'en a aucun.
    pub fn retirer(&mut self, id: &IdPage, chemins: &[PathBuf]) -> Option<Retrait> {
        let page = self.page_mut(id)?;
        let partis = cles(chemins);
        let avant: Vec<CleDeChemin> = page.elements.iter().map(Element::cle).collect();
        if !avant.iter().any(|cle| partis.contains(cle)) {
            return None;
        }
        let (retires, restent): (Vec<_>, Vec<_>) = std::mem::take(&mut page.elements)
            .into_iter()
            .enumerate()
            .partition(|(rang, _)| partis.contains(&avant[*rang]));
        page.elements = restent.into_iter().map(|(_, element)| element).collect();
        Some(Retrait {
            page: id.clone(),
            elements: retires,
            avant,
        })
    }

    /// Réordonne la page : ces chemins, ensemble et dans leur ordre d'avant, passent devant l'élément du rang
    /// `vers` d'avant le geste, ou à la fin. `None` si l'ordre n'a pas changé.
    pub fn deplacer(&mut self, id: &IdPage, chemins: &[PathBuf], vers: usize) -> Option<Ordre> {
        let page = self.page_mut(id)?;
        let pris = cles(chemins);
        let vers = vers.min(page.elements.len());
        let avant: Vec<CleDeChemin> = page.elements.iter().map(Element::cle).collect();
        // Trois blocs, chacun dans son ordre : ce qui reste devant, ce qui se déplace, ce qui reste derrière.
        let bloc = |rang: usize| match (pris.contains(&avant[rang]), rang < vers) {
            (true, _) => 1,
            (false, true) => 0,
            (false, false) => 2,
        };
        if (0..avant.len()).is_sorted_by_key(bloc) {
            return None;
        }
        let mut ranges: Vec<(usize, Element)> = std::mem::take(&mut page.elements)
            .into_iter()
            .enumerate()
            .collect();
        ranges.sort_by_key(|(rang, _)| bloc(*rang));
        page.elements = ranges.into_iter().map(|(_, element)| element).collect();
        Some(Ordre {
            page: id.clone(),
            avant,
            pas: None,
        })
    }

    /// [`Self::deplacer`], d'un pas au clavier (voir [`Pas::vers`]) : `tenue`, la touche l'était depuis le pas
    /// d'avant, et les deux se défont ensemble.
    pub fn avancer(
        &mut self,
        id: &IdPage,
        chemins: &[PathBuf],
        vers: usize,
        tenue: bool,
    ) -> Option<Ordre> {
        let ordre = self.deplacer(id, chemins, vers)?;
        let fiches = cles(chemins);
        Some(Ordre {
            pas: Some(PasFait { fiches, tenue }),
            ..ordre
        })
    }

    /// Donne à la fiche de `chemin` le nom qui se montre sur la page ; l'élément garde le sien sur le disque,
    /// et tout caractère qui se voit est permis. Un nom vide, ou le vrai, rend le vrai. `None` si rien n'a
    /// changé.
    pub fn nommer(&mut self, id: &IdPage, chemin: &Path, saisie: &str) -> Option<Nom> {
        let element = self.element_mut(id, chemin)?;
        let nom = nom_saisi(saisie, &vrai_nom(&element.chemin));
        if element.nom == nom {
            return None;
        }
        Some(Nom {
            page: id.clone(),
            chemin: element.chemin.clone(),
            avant: std::mem::replace(&mut element.nom, nom),
        })
    }

    /// Défait `geste`, pour ce qui en reste à défaire.
    pub fn defaire(&mut self, geste: GesteDePage) -> Defait {
        let geste = match geste {
            GesteDePage::Suppression(suppression) => return self.rendre_la_page(suppression),
            GesteDePage::Jeux(geste) => return self.defaire_sur_les_jeux(geste),
            geste => geste,
        };
        let id = geste.page();
        let Some(page) = self.page(&id) else {
            return Defait::PagePartie;
        };
        let avant = page.clone();
        match geste {
            GesteDePage::Ajout(ajout) => {
                if !self.reprendre(&ajout) {
                    return Defait::AjoutsPartis;
                }
            }
            GesteDePage::Retrait(Retrait {
                elements, avant, ..
            }) => {
                let page = self.page_mut(&id).expect("la page est là");
                remettre(&mut page.elements, elements, &avant, Element::cle);
            }
            GesteDePage::Ordre(ordre) => {
                let page = self.page_mut(&id).expect("la page est là");
                ranger_comme_avant(&mut page.elements, &ordre.avant, Element::cle);
            }
            GesteDePage::Nom(nom) => match self.element_mut(&nom.page, &nom.chemin) {
                Some(element) => element.nom = nom.avant,
                None => return Defait::FichePartie,
            },
            GesteDePage::Creation(creation) => {
                if avant
                    .elements
                    .iter()
                    .any(|e| !creation.elements.contains(&e.cle()))
                {
                    return Defait::PageRemplie;
                }
                self.supprimer(&id);
            }
            GesteDePage::Modification(Modification { avant: voulue, .. }) => {
                let nom = match voulue.nom == avant.nom {
                    true => voulue.nom,
                    false => self.nom_libre(voulue.nom, &id),
                };
                self.modifier(&id, &nom, voulue.picto, voulue.couleur);
            }
            GesteDePage::Suppression(_) | GesteDePage::Jeux(_) | GesteDePage::Recents(_) => {}
        }
        match self.page(&id) == Some(&avant) {
            true => Defait::DejaFait,
            false => Defait::Fait,
        }
    }

    /// Retire ce que `ajout` avait ajouté et qui y est encore ; faux s'il n'en reste rien.
    fn reprendre(&mut self, ajout: &Ajout) -> bool {
        let Some(page) = self.page_mut(&ajout.page) else {
            return false;
        };
        let avant = page.elements.len();
        page.elements.retain(|e| !ajout.arrives.contains(&e.cle()));
        page.elements.len() != avant
    }

    /// La page supprimée revient à son rang, ou la dernière.
    fn rendre_la_page(&mut self, Suppression { rang, mut page }: Suppression) -> Defait {
        if self.page(&page.id).is_some() {
            return Defait::DejaFait;
        }
        page.nom = self.nom_libre(page.nom, &page.id);
        self.pages.insert(rang.min(self.pages.len()), page);
        Defait::Fait
    }

    fn element_mut(&mut self, id: &IdPage, chemin: &Path) -> Option<&mut Element> {
        let cle = CleDeChemin::des_composants(chemin);
        let elements = self.page_mut(id)?.elements.iter_mut();
        elements.into_iter().find(|element| element.cle() == cle)
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_entieres;
