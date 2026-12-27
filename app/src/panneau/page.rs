//! Un onglet sur une page (R1203) : ses éléments, rangés n'importe où, dans l'ordre de la page. Rien n'y est
//! un dossier : ni lecture, ni surveillance, ni tailles. Chaque élément se vérifie à part, sur un ouvrier,
//! disque par disque : un disque muet ne retient que ses propres fiches ([`verification`]).

mod images;
mod jeux;
mod projets;
mod verification;

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use recif_core::entree::Entree;
use recif_core::historique::Lieu;
use recif_core::pages::{Element, IdPage, JeuMontre, LieuSansPage, Pages};
use recif_core::projet::Projet;
use recif_core::tri::Tri;
use recif_core::vues::{Affichage, GenreVue, Vue};
use slint::Timer;

use super::Panneau;
use super::composition::Apport;
use super::corbeille::affichage_de_la_corbeille;
use super::en_place::EnPlace;
use super::endroit::Emplacement;
use super::recents::affichage_des_recents;
use crate::contenu::{EtatDeFiche, Fiche, Fiches};
use crate::exterieur::{self, Exterieur};
use crate::navigation::nom_du_dossier;
use crate::pages;
use crate::recents::HISTORIQUE;
use images::{Porteur, porteurs};
use jeux::JeuxDeLOnglet;

/// Combien de fois une fiche dont le disque ne répond pas se redemande d'elle-même.
pub(super) const TENTATIVES: u32 = 3;

/// La page d'un onglet, et ce que les disques ont dit de ses éléments.
pub(super) struct PageMontree {
    pub(super) id: IdPage,
    /// Le fichier des pages ne s'est pas encore laissé lire : rien ne dit que celle-ci n'existe plus.
    attendue: bool,
    /// Sous le nom de l'entrée. Ce qui est connu reste montré pendant qu'il se vérifie de nouveau.
    connues: HashMap<OsString, Connue>,
    /// Les disques qui portent des images de jeux, mais aucune fiche.
    porteurs: HashMap<OsString, Porteur>,
    /// Les disques à qui F5 a demandé, et qui n'ont pas encore répondu.
    a_revoir: HashSet<OsString>,
    /// Les dernières montrées ; `None` avant, et pendant le sommeil.
    fiches: Option<Rc<Fiches>>,
    /// Quand celles qui attendent leur disque se redemanderont, à l'horloge de l'appli.
    relance: Option<Duration>,
    minuterie: Timer,
    jeux: JeuxDeLOnglet,
}

/// Un élément à montrer.
struct Montre {
    chemin: PathBuf,
    est_dossier: bool,
    nom: String,
    /// Sur la page Jeux.
    jeu: Option<Rc<JeuMontre>>,
}

impl Montre {
    fn de(element: &Element) -> Self {
        let nom = element.nom.clone();
        Self {
            chemin: element.chemin.clone(),
            est_dossier: element.est_dossier,
            nom: nom.unwrap_or_else(|| nom_du_dossier(&element.chemin)),
            jeu: None,
        }
    }

    fn nom_de_l_entree(&self) -> OsString {
        self.chemin.clone().into_os_string()
    }
}

/// Ce qui est connu d'un élément.
#[derive(Default)]
struct Connue {
    /// La dernière vérification demandée : la réponse d'une autre est jetée. 0 : aucune.
    demandee: u64,
    /// Sa réponse n'est pas encore là.
    en_route: bool,
    /// Combien de fois son disque n'a pas répondu depuis la dernière demande qui ne venait pas de la
    /// minuterie.
    silences: u32,
    etat: EtatDeFiche,
    /// Ce que le disque en a dit la dernière fois qu'il était présent ; `None` s'il n'est plus là.
    lue: Option<Entree>,
    /// Le dernier coup d'œil demandé à sa racine, tant que sa réponse n'est pas là ; 0 : aucun.
    regard: u64,
    /// Ce que dit la racine de ce dossier.
    projet: Projet,
}

impl Connue {
    fn a_redemander(&self) -> bool {
        self.etat == EtatDeFiche::EnAttente && !self.en_route && self.silences <= TENTATIVES
    }

    /// Plus aucun dossier n'est là : un regard encore en route parle de celui d'avant.
    fn oublier_le_projet(&mut self) {
        self.regard = 0;
        self.projet = Projet::default();
    }
}

impl PageMontree {
    pub(super) fn nouvelle(id: IdPage) -> Self {
        Self {
            id,
            attendue: false,
            connues: HashMap::new(),
            porteurs: HashMap::new(),
            a_revoir: HashSet::new(),
            fiches: None,
            relance: None,
            minuterie: Timer::default(),
            jeux: JeuxDeLOnglet::nouveaux(),
        }
    }

    /// Plus rien n'est attendu ni prévu ; ce qui est connu reste.
    pub(super) fn taire(&mut self) {
        self.jeux.taire();
        self.relance = None;
        self.minuterie.stop();
        for (_, connue) in self.a_verifier() {
            connue.en_route = false;
            connue.regard = 0;
        }
    }

    pub(super) fn attendue(&self) -> bool {
        self.attendue
    }

    pub(super) fn fiches(&self) -> Option<&Rc<Fiches>> {
        self.fiches.as_ref()
    }

    /// Le coup d'œil en route à la racine de `dossier`.
    #[cfg(test)]
    pub(super) fn numero_du_regard(&self, dossier: &std::path::Path) -> Option<u64> {
        let regard = self.connues.get(dossier.as_os_str())?.regard;
        (regard != 0).then_some(regard)
    }

    /// L'onglet s'endort : il ne garde aucune entrée.
    pub(super) fn oublier(&mut self) {
        self.connues = HashMap::new();
        self.porteurs = HashMap::new();
        self.fiches = None;
    }

    /// Les éléments de la page, dans l'ordre où elle les montre.
    fn elements(&mut self, pages: &Pages) -> Vec<Montre> {
        if self.est_celle_des_jeux() {
            return self.jeux.montrer(pages);
        }
        let page = pages.page(&self.id);
        page.map(|page| page.elements.iter().map(Montre::de).collect())
            .unwrap_or_default()
    }

    /// Les éléments qui ont changé de chemin depuis ce qui se montre.
    fn renommes(&self, avant: &[OsString], apres: &[Montre]) -> Vec<(OsString, OsString)> {
        match &self.fiches {
            Some(fiches) if self.est_celle_des_jeux() => jeux::renommes(fiches, apres),
            _ => {
                let apres: Vec<OsString> = apres.iter().map(Montre::nom_de_l_entree).collect();
                renommes(avant, &apres)
            }
        }
    }

    /// Ce que la liste montre de ces éléments.
    fn montrer(&mut self, elements: Vec<Montre>) -> (Vec<Entree>, Fiches) {
        let mut connues = std::mem::take(&mut self.connues);
        let mut entrees = Vec::with_capacity(elements.len());
        let mut fiches = Fiches::with_capacity(elements.len());
        for element in elements {
            let nom = element.nom_de_l_entree();
            let connue = connues.remove(&nom).unwrap_or_default();
            let entree = match &connue.lue {
                Some(lue) => Entree {
                    nom: nom.clone(),
                    ..lue.clone()
                },
                None => Entree {
                    nom: nom.clone(),
                    est_dossier: element.est_dossier,
                    ..Entree::default()
                },
            };
            let fiche = Fiche {
                nom: element.nom,
                etat: jeux::etat_montre(connue.etat, element.jeu.as_deref()),
                projet: projets::projet_montre(&self.id, entree.est_dossier, &connue.projet),
                jeu: element.jeu,
            };
            entrees.push(entree);
            fiches.insert(nom.clone(), fiche);
            self.connues.insert(nom, connue);
        }
        self.porteurs = porteurs(&fiches, std::mem::take(&mut self.porteurs));
        (entrees, fiches)
    }

    /// Un élément a changé de chemin : ce qu'on en savait reste montré, et se vérifie là où il est.
    fn renommer(&mut self, ancien: &OsString, nouveau: &OsString) {
        if let Some(connue) = self.connues.remove(ancien) {
            let connue = Connue {
                demandee: 0,
                en_route: false,
                regard: 0,
                ..connue
            };
            self.connues.insert(nouveau.clone(), connue);
        }
    }
}

/// Une page se montre toujours en fiches, dans son ordre (R1204) ; celle des jeux, en jaquettes. La corbeille et
/// les Récents, des lieux qui ne sont pas des pages, ont le leur.
pub fn affichage_d_une_page(id: &IdPage) -> Affichage {
    match id.lieu() {
        None => {}
        Some(LieuSansPage::Corbeille) => return affichage_de_la_corbeille(),
        Some(LieuSansPage::Recents) => return affichage_des_recents(),
    }
    let genre = match *id == IdPage::jeux() {
        true => GenreVue::Jeux,
        false => GenreVue::Fiches,
    };
    Affichage {
        vue: Vue {
            genre,
            ..Vue::default()
        },
        tri: Tri::default(),
    }
}

/// Où va l'onglet d'une page supprimée.
pub(super) fn dossier_de_l_utilisateur() -> Lieu {
    let profil = exterieur::avec(|e: &Exterieur| e.variable("USERPROFILE"));
    Lieu::sur(PathBuf::from(profil.as_deref().unwrap_or(r"C:\")))
}

/// Une page que plus personne ne connaît. Faux tant que leur fichier ne s'est pas laissé lire, et d'un lieu, qui
/// n'y est jamais : la corbeille est toujours là, et les Récents tant que Récif a un historique.
fn est_partie(id: &IdPage) -> bool {
    match id.lieu() {
        None => pages::avec(|pages| pages.page(id).is_none()).unwrap_or(false),
        Some(LieuSansPage::Corbeille) => false,
        Some(LieuSansPage::Recents) => !HISTORIQUE,
    }
}

/// `lieu`, ou le dossier de l'utilisateur si c'est une page supprimée.
pub(super) fn lieu_qui_existe(lieu: Lieu) -> Lieu {
    match &lieu.page {
        Some(id) if est_partie(id) => dossier_de_l_utilisateur(),
        _ => lieu,
    }
}

/// Les éléments qui ont changé de chemin sans changer de place.
pub(super) fn renommes(avant: &[OsString], apres: &[OsString]) -> Vec<(OsString, OsString)> {
    if avant.len() != apres.len() {
        return Vec::new();
    }
    let la: HashSet<_> = apres.iter().collect();
    let y_etaient: HashSet<_> = avant.iter().collect();
    (avant.iter().zip(apres))
        .filter(|(ancien, nouveau)| !la.contains(ancien) && !y_etaient.contains(nouveau))
        .map(|(ancien, nouveau)| (ancien.clone(), nouveau.clone()))
        .collect()
}

impl Panneau {
    /// La page où est l'onglet, même si sa liste est celle de « Partout ». Ce qui agit sur un élément de la
    /// liste demande [`Self::page_de_la_liste`].
    pub fn page_de_l_onglet(&self) -> Option<&IdPage> {
        self.page_montree().map(|page| &page.id)
    }

    /// La page dont la liste montre les fiches ; `None` en « Partout », qui montre de vrais éléments.
    pub fn page_de_la_liste(&self) -> Option<&IdPage> {
        self.page_de_l_onglet().filter(|_| !self.en_partout())
    }

    /// La liste montre une page.
    pub fn montre_une_page(&self) -> bool {
        self.page_de_la_liste().is_some()
    }

    /// La page de l'onglet attend encore un relevé des jeux, ou ce qu'un disque dit de ses fiches.
    pub fn verifie_encore(&self) -> bool {
        self.page_montree().is_some_and(|page| {
            page.verifie_encore() || page.est_celle_des_jeux() && crate::jeux::cherche()
        })
    }

    pub(super) fn page_montree(&self) -> Option<&PageMontree> {
        match &self.emplacement {
            Emplacement::Page(page) => Some(page),
            Emplacement::Dossier(_)
            | Emplacement::Corbeille(_)
            | Emplacement::Recents(_)
            | Emplacement::Ailleurs(_) => None,
        }
    }

    pub(super) fn page_montree_mut(&mut self) -> Option<&mut PageMontree> {
        match &mut self.emplacement {
            Emplacement::Page(page) => Some(page),
            Emplacement::Dossier(_)
            | Emplacement::Corbeille(_)
            | Emplacement::Recents(_)
            | Emplacement::Ailleurs(_) => None,
        }
    }

    /// Ce que [`Panneau::lire`] fait d'une page : ses éléments se montrent aussitôt, puis se vérifient tous.
    pub(super) fn lire_la_page(&mut self) {
        self.suivi.repartir(self.generation, false);
        self.chargement = None;
        self.montrer_la_page();
        self.verifier_la_page();
        if self.reposer() {
            self.liste_changee();
        }
    }

    /// Montre la page telle qu'elle est, avec ce qui est connu de ses éléments ; ce qu'on y regardait reste
    /// en place. Vrai si la liste a changé.
    fn montrer_la_page(&mut self) -> bool {
        self.prendre_le_releve();
        let avant: Vec<OsString> =
            self.dans_le_dossier(|page| page.iter().map(|e| e.nom.clone()).collect());
        let Some(page) = self.page_montree_mut() else {
            return false;
        };
        let lus = pages::avec(|pages| page.elements(pages));
        let (attendue, elements) = (lus.is_err(), lus.unwrap_or_default());
        let suivis = page.renommes(&avant, &elements);
        // Les résultats de « Partout » suivent de leur côté ([`Panneau::suivre_parmi_les_resultats`]).
        if !self.en_partout() {
            let mut contenu = self.contenu.borrow_mut();
            for (ancien, nouveau) in &suivis {
                contenu.renommer(ancien, nouveau);
            }
        }
        let Some(page) = self.page_montree_mut() else {
            return false;
        };
        page.attendue = attendue;
        for (ancien, nouveau) in &suivis {
            page.renommer(ancien, nouveau);
        }
        let (entrees, fiches) = page.montrer(elements);
        let memes = page.fiches.as_deref() == Some(&fiches);
        let disques = self.dire_les_disques_des_images();
        if memes && self.dans_le_dossier(|avant| avant == entrees) {
            return disques;
        }
        if let Some(page) = self.page_montree_mut() {
            page.fiches = Some(Rc::new(fiches));
        }
        let anciennes = self.composer(Apport::Dossier(entrees));
        let tri = self.tri_montre();
        EnPlace::apres_la_relecture(&anciennes, &mut self.contenu.borrow_mut(), &tri);
        self.version_du_dossier += 1;
        self.liste_changee();
        true
    }

    /// Les pages ont changé, ou viennent de se lire. L'onglet d'une page supprimée va au dossier de
    /// l'utilisateur, et son historique saute les autres ; celui d'une page la montre telle qu'elle est. Vrai
    /// si ce que l'onglet montre, ou retient, a pu changer.
    pub fn pages_changees(&mut self) -> bool {
        let quittees = self.quitter_les_pages_parties();
        if self.page_montree().is_none() || self.dort() {
            return quittees || self.page_montree().is_some();
        }
        self.remontrer_la_page();
        true
    }

    /// Montre la page telle qu'elle est devenue, et vérifie ce qui vient d'y arriver. Vrai si la liste a changé.
    fn remontrer_la_page(&mut self) -> bool {
        let mut change = self.montrer_la_page();
        self.verifier_les_fiches(|_, connue| connue.demandee == 0);
        if self.reposer() {
            self.liste_changee();
            change = true;
        }
        change
    }

    /// Vrai si l'historique en avait.
    pub(super) fn quitter_les_pages_parties(&mut self) -> bool {
        let parti = |lieu: &Lieu| lieu.page.as_ref().is_some_and(est_partie);
        let montree_partie = self.historique.actuel().is_some_and(parti);
        let ailleurs = dossier_de_l_utilisateur();
        let memes = |a: &Lieu, b: &Lieu| a.meme_endroit(b) && a.recherche == b.recherche;
        let change = (self.historique).oublier_les_pas(parti, &ailleurs, memes);
        if montree_partie && self.dort() {
            self.prendre_le_lieu(ailleurs);
        } else if montree_partie {
            self.ouvrir(ailleurs);
        }
        change
    }
}
