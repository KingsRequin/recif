//! Une fenêtre décrite par des données seules : ses onglets, leur historique et ce qu'ils
//! montraient. Ce qui se rouvre (Ctrl+Maj+T, la session) ou change de fenêtre passe par là, et
//! n'est relu qu'une fois montré.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

use recif_core::disposition::{Arrangement, Cote};
use recif_core::historique::Lieu;
use recif_core::noms_suivis::Deplacements;
use recif_core::pages::IdPage;
use recif_core::place::{Ecran, Place, PlaceRetenue};
use recif_core::session::{FenetreRetenue, OngletRetenu, RangeeRetenue};
use recif_core::vues::Affichage;

use super::rangee::{Onglet, Rangee};
use super::{Navigation, Poste, dossier_de_depart};
use crate::contenu::Defilement;
use crate::onglets_fermes::Ferme;
use crate::panneau::lieu::suivre_le_lieu;
use crate::panneau::{
    Panneau, TrisDesLieux, VuesDeDocker, affichage_d_ailleurs, affichage_d_une_page,
};
use crate::vues;

/// Un onglet, tel qu'il se refait. Sa recherche n'en est pas ; son choix est celui du lieu qu'il montre,
/// l'élément du curseur d'abord.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OngletDecrit {
    /// Les lieux de son historique, et le rang de celui qu'il montre.
    pub pas: Vec<Lieu>,
    pub position: usize,
    /// Celui de son dossier.
    pub affichage: Affichage,
    /// Ceux qu'il a pris à la corbeille et aux Récents. La session ne les retient pas.
    pub tris: TrisDesLieux,
    /// Ce qu'il a choisi et replié parmi les conteneurs de chaque serveur. La session ne le retient pas.
    pub docker: VuesDeDocker,
    /// Il montre son dossier à plat. La session ne le retient pas (R844).
    pub a_plat: bool,
    /// Un geste a mené au lieu distant qu'il montre : il se relit en se montrant. La session ne le retient pas : rouvert avec
    /// elle, l'onglet ne joint personne (R2223).
    pub voulu_ailleurs: bool,
    /// Le défilement de sa liste.
    pub defilement: Defilement,
}

/// Ce que la session retient d'un onglet, au rang `position` de ses `pas`. Un lieu distant sans adresse encore (un départ
/// inconnu, le choix d'un téléphone) n'est pas un endroit où revenir : c'est le pas d'avant qui se retient. Sans aucun,
/// l'onglet n'est pas retenu : la session écarte un chemin vide.
fn retenir(pas: &[Lieu], position: usize) -> OngletRetenu {
    let jusqu_ici = pas.iter().take(position + 1).rev();
    let retenu = jusqu_ici.map(|lieu| match (&lieu.page, &lieu.ailleurs) {
        (Some(page), _) => Some(OngletRetenu::Page { page: page.clone() }),
        (None, Some(ailleurs)) => ailleurs.dossier().map(|distant| OngletRetenu::Ailleurs {
            ailleurs: distant.clone(),
        }),
        (None, None) => Some(lieu.chemin.as_path().into()),
    });
    let premier = retenu.flatten().next();
    premier.unwrap_or_else(|| Path::new("").into())
}

impl OngletDecrit {
    /// Un onglet neuf sur ce dossier, dans l'affichage qu'il retient.
    fn sur(dossier: PathBuf) -> Self {
        let affichage = vues::avec_retenues(|vues| vues.de(&dossier));
        Self {
            pas: vec![Lieu::sur(dossier)],
            affichage,
            ..Self::default()
        }
    }

    fn depuis(retenu: &OngletRetenu) -> Self {
        match retenu {
            OngletRetenu::Dossier(chemin) => Self::sur(chemin.into()),
            OngletRetenu::Page { page } => Self {
                pas: vec![Lieu::page(page.clone())],
                affichage: affichage_d_une_page(page),
                ..Self::default()
            },
            OngletRetenu::Ailleurs { ailleurs } => {
                Self::pas_connecte(Lieu::ailleurs(ailleurs.clone()))
            }
        }
    }

    /// Un onglet à ce lieu distant, que personne n'a encore demandé.
    pub(super) fn pas_connecte(lieu: Lieu) -> Self {
        Self {
            pas: vec![lieu],
            affichage: affichage_d_ailleurs(),
            ..Self::default()
        }
    }

    /// Voir [`Navigation::chemins_deplaces`]. Vrai si un pas a changé.
    pub fn chemins_deplaces(&mut self, suivis: &Deplacements) -> bool {
        let mut change = false;
        for lieu in &mut self.pas {
            if let Some(suivi) = suivre_le_lieu(lieu, suivis) {
                *lieu = suivi;
                change = true;
            }
        }
        change
    }
}

/// Les onglets d'un panneau, et le rang de celui qui se montre.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RangeeDecrite {
    pub onglets: Vec<OngletDecrit>,
    pub actif: usize,
}

impl RangeeDecrite {
    pub fn seul(onglet: OngletDecrit) -> Self {
        Self {
            onglets: vec![onglet],
            actif: 0,
        }
    }

    pub(crate) fn depuis(retenue: &RangeeRetenue) -> Self {
        Self {
            onglets: retenue.onglets.iter().map(OngletDecrit::depuis).collect(),
            actif: retenue.actif,
        }
    }

    pub(crate) fn retenue(&self) -> RangeeRetenue {
        let retenu = |onglet: &OngletDecrit| retenir(&onglet.pas, onglet.position);
        RangeeRetenue {
            onglets: self.onglets.iter().map(retenu).collect(),
            actif: self.actif,
        }
    }
}

/// Une fenêtre, telle qu'elle se refait.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FenetreDecrite {
    /// Le premier panneau, puis le second, même refermé (F10) : `double` dit s'il est ouvert.
    pub rangees: Vec<RangeeDecrite>,
    pub double: bool,
    pub actif: Cote,
    /// L'arrangement demandé par Ctrl+F10.
    pub force: Option<Arrangement>,
    /// Où elle s'ouvre ; sans elle, comme toute fenêtre, sur l'écran de la souris.
    pub place: Option<PlaceVoulue>,
    /// L'onglet qui a quitté une autre fenêtre pour elle, et où il s'y rouvre si elle ne naît pas.
    pub a_rendre: Option<Box<Ferme>>,
}

impl FenetreDecrite {
    /// Une fenêtre de la session, qui s'ouvre à `place` : chaque onglet repart sur son dossier.
    pub fn depuis(retenue: &FenetreRetenue, place: Option<PlaceVoulue>) -> Self {
        Self {
            rangees: retenue.rangees.iter().map(RangeeDecrite::depuis).collect(),
            double: retenue.double,
            actif: if retenue.second_actif {
                Cote::Second
            } else {
                Cote::Premier
            },
            force: retenue.force,
            place,
            a_rendre: None,
        }
    }

    /// Ce que la session en retient : ni historique, ni tri, ni choix (R626).
    pub fn retenue(&self) -> FenetreRetenue {
        let place = self.place.as_ref();
        FenetreRetenue {
            place: place.map(|voulue| PlaceRetenue::de(&voulue.ecran, &voulue.place)),
            double: self.double,
            second_actif: self.actif == Cote::Second,
            force: self.force,
            rangees: self.rangees.iter().map(RangeeDecrite::retenue).collect(),
        }
    }
}

/// Une place, et l'écran où elle est.
#[derive(Debug, Clone, PartialEq)]
pub struct PlaceVoulue {
    pub ecran: Ecran,
    pub place: Place,
}

/// Sur quoi s'ouvre une fenêtre.
#[derive(Debug, Clone, PartialEq)]
pub enum Depart {
    /// Un seul onglet, sur le dossier de démarrage, que personne n'a demandé : s'il n'est pas là, il se replie (R2917).
    Demarrage,
    /// Un seul onglet, sur ce dossier (déjà normalisé), qui a été demandé.
    Dossier(PathBuf),
    Fenetre(FenetreDecrite),
}

impl Depart {
    /// Sur `premier`, et, s'il y a un `second`, à deux panneaux, le premier actif.
    pub fn sur(premier: PathBuf, second: Option<PathBuf>) -> Self {
        let Some(second) = second else {
            return Depart::Dossier(premier);
        };
        let seul = |dossier| RangeeDecrite::seul(OngletDecrit::sur(dossier));
        Depart::Fenetre(FenetreDecrite {
            rangees: vec![seul(premier), seul(second)],
            double: true,
            ..FenetreDecrite::default()
        })
    }

    /// Un seul onglet, sur cette page.
    pub fn page(page: IdPage) -> Self {
        let onglet = OngletDecrit::depuis(&OngletRetenu::Page { page });
        Depart::Fenetre(FenetreDecrite {
            rangees: vec![RangeeDecrite::seul(onglet)],
            ..FenetreDecrite::default()
        })
    }

    /// L'onglet à rendre si la fenêtre ne naît pas.
    pub fn a_rendre(&self) -> Option<Ferme> {
        match self {
            Depart::Demarrage | Depart::Dossier(_) => None,
            Depart::Fenetre(decrite) => decrite.a_rendre.as_deref().cloned(),
        }
    }

    /// Voir [`Navigation::chemins_deplaces`] : la fenêtre pas encore née suit aussi. Vrai si un
    /// chemin a changé.
    pub fn chemins_deplaces(&mut self, suivis: &Deplacements) -> bool {
        match self {
            // Les réglages le suivent.
            Depart::Demarrage => false,
            Depart::Dossier(chemin) => {
                let suivi = suivis.suivre_d_un_bloc(chemin);
                suivi.map(|suivi| *chemin = suivi).is_some()
            }
            Depart::Fenetre(decrite) => {
                let onglets = decrite.rangees.iter_mut().flat_map(|r| &mut r.onglets);
                let a_rendre = decrite.a_rendre.iter_mut().map(|ferme| &mut ferme.onglet);
                let mut change = false;
                for onglet in onglets.chain(a_rendre) {
                    change |= onglet.chemins_deplaces(suivis);
                }
                change
            }
        }
    }

    /// Ce que la session retient d'une fenêtre qui n'est pas encore née.
    pub fn retenue(&self) -> FenetreRetenue {
        let seul = |dossier| {
            FenetreDecrite {
                rangees: vec![RangeeDecrite::seul(OngletDecrit::sur(dossier))],
                ..FenetreDecrite::default()
            }
            .retenue()
        };
        match self {
            Depart::Demarrage => seul(dossier_de_depart(None)),
            Depart::Dossier(chemin) => seul(chemin.clone()),
            Depart::Fenetre(decrite) => decrite.retenue(),
        }
    }
}

impl Navigation {
    /// Une navigation sur `depart` ; ses ouvriers rapportent par `poste`.
    pub fn sur(depart: &Depart, poste: Poste) -> Self {
        match depart {
            Depart::Demarrage => {
                let mut nav = Self::new(&dossier_de_depart(None), poste);
                nav.panneau_mut().venir_du_demarrage();
                nav
            }
            Depart::Dossier(chemin) => Self::new(chemin, poste),
            Depart::Fenetre(decrite) => Self::decrite(decrite, poste),
        }
    }

    /// Une fenêtre cachée resert, sur `depart`.
    pub fn repartir(&mut self, depart: &Depart) {
        match depart {
            Depart::Demarrage => {
                self.recommencer(&dossier_de_depart(None));
                self.panneau_mut().venir_du_demarrage();
            }
            Depart::Dossier(chemin) => self.recommencer(chemin),
            Depart::Fenetre(decrite) => self.reprendre(decrite),
        }
    }

    /// Un onglet sur le dossier de démarrage, montré.
    pub fn nouvel_onglet_au_demarrage(&mut self) {
        self.nouvel_onglet_sur(&dossier_de_depart(None));
        self.panneau_mut().venir_du_demarrage();
    }

    /// La navigation décrite ; ses ouvriers rapportent par `poste`.
    pub fn decrite(decrite: &FenetreDecrite, poste: Poste) -> Self {
        let (premiere, seconde) = rangees(decrite, &poste);
        let mut nav = Self::avec(premiere, poste);
        nav.completer(decrite, seconde);
        nav
    }

    /// Ce que la session en retient (R626), sauf ce que la navigation ne sait pas : sa place, et son
    /// arrangement `force`.
    pub fn retenue(&self, force: Option<Arrangement>) -> FenetreRetenue {
        let retenu = |panneau: &Panneau| {
            let (pas, position) = panneau.historique.pas();
            retenir(pas, position.unwrap_or_default())
        };
        FenetreRetenue {
            place: None,
            double: self.double,
            second_actif: self.actif == Cote::Second,
            force,
            rangees: (self.rangees())
                .map(|rangee| RangeeRetenue {
                    onglets: rangee.panneaux().map(retenu).collect(),
                    actif: rangee.onglet_actif(),
                })
                .collect(),
        }
    }

    /// Change avec [`Self::retenue`] : un choix, un tri ou une recherche n'en sont pas.
    pub fn empreinte(&self, force: Option<Arrangement>) -> u64 {
        let mut empreinte = DefaultHasher::new();
        (self.double, self.actif == Cote::Second, force).hash(&mut empreinte);
        for rangee in self.rangees() {
            for panneau in rangee.panneaux() {
                let lieu = panneau.historique.actuel();
                lieu.map(|lieu| (&lieu.page, &lieu.ailleurs, &lieu.chemin))
                    .hash(&mut empreinte);
            }
            rangee.onglet_actif().hash(&mut empreinte);
        }
        empreinte.finish()
    }

    /// Une fenêtre cachée repart comme elle est décrite. Les lectures des anciens onglets sont
    /// jetées à leur retour. La place de chaque chemin reste à son côté : Slint ne l'annonce que
    /// quand elle change.
    pub fn reprendre(&mut self, decrite: &FenetreDecrite) {
        let (mut premiere, mut seconde) = rangees(decrite, &self.poste);
        premiere.prendre_la_place_de(&self.premiere);
        if let (Some(neuve), Some(ancienne)) = (&mut seconde, &self.seconde) {
            neuve.prendre_la_place_de(ancienne);
        }
        self.premiere = premiere;
        self.suspendue = false;
        self.completer(decrite, seconde);
    }

    /// Le premier panneau est posé : le reste suit, et les onglets montrés se réveillent.
    fn completer(&mut self, decrite: &FenetreDecrite, seconde: Option<Rangee>) {
        self.double = decrite.double && seconde.is_some();
        self.seconde = seconde;
        self.actif = if self.double {
            decrite.actif
        } else {
            Cote::Premier
        };
        for cote in Cote::TOUS {
            if let Some(rangee) = self.rangee_mut(cote) {
                rangee.reveiller();
            }
        }
    }

    /// L'onglet décrit s'ouvre au rang `rang` de ce côté, ou de l'actif si ce côté n'est pas là,
    /// et se montre ; son panneau devient l'actif. Rien sans aucun dossier.
    pub fn inserer(&mut self, cote: Cote, rang: usize, decrit: &OngletDecrit) {
        if decrit.pas.is_empty() {
            return;
        }
        self.activer_cote(cote);
        let onglet = Onglet::endormi(decrit, &self.poste);
        self.active_mut().inserer(rang, onglet);
    }
}

/// Les deux panneaux décrits, leurs onglets endormis ; un panneau sans onglet n'est pas là. Sans
/// aucun, le premier est sur le dossier de démarrage.
fn rangees(decrite: &FenetreDecrite, poste: &Poste) -> (Rangee, Option<Rangee>) {
    let rangee = |r| Rangee::decrite(r, poste);
    let mut rangees = decrite.rangees.iter().filter_map(rangee);
    let premiere = rangees.next().unwrap_or_else(|| {
        let depart = dossier_de_depart(None);
        let mut rangee = Rangee::nouvelle(Onglet::sur(&depart, poste));
        rangee.panneau_mut().venir_du_demarrage();
        rangee
    });
    (premiere, rangees.next())
}
