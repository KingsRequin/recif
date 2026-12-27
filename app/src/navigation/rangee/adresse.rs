//! La barre d'adresse d'une rangée d'onglets : la saisie d'un chemin et la recherche, le menu du
//! chemin, ses segments et leur repli.

use std::path::{Component, Path};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use recif_core::chemin::{Repli, normaliser_saisie, replier};
use recif_core::distant::Ailleurs;
use recif_core::historique::Lieu;
use recif_core::pages::{IdPage, Pages};
use recif_core::requete::Portee;
use recif_sys::liste::resoudre_points;

use super::Rangee;
use crate::ailleurs::adresse as distante;
use crate::barre_laterale::lieux;
use crate::caches;
use crate::navigation::{Evenement, Poste};
use crate::ouvriers::{lire_les_sous_dossiers_d_ailleurs, nouvelle_generation};
use crate::pages;
use crate::sous_dossiers::{self, Ancre, Destination, Menu, lire_sous_dossiers};

/// Largeur du bouton « … » du chemin (maquette : `.ep-plis`).
const LARGEUR_PLIS: f32 = 28.0;

/// Le rang du segment avant lequel « … » se montre : le premier visible après la racine.
pub fn avant_plis(repli: &Repli) -> Option<usize> {
    let n = repli.replies.len();
    (1..n).find(|&i| !repli.replies[i]).filter(|_| repli.plis())
}

/// Où mène le menu de « … » : les segments repliés, du disque au plus proche. Rien si le
/// repli n'est pas celui de ces segments.
pub fn destinations_des_plis(segments: &[Destination], repli: &Repli) -> Vec<Destination> {
    if segments.len() != repli.replies.len() {
        return Vec::new();
    }
    segments
        .iter()
        .zip(&repli.replies)
        .filter(|(_, replie)| **replie)
        .map(|(segment, _)| segment.clone())
        .collect()
}

/// La page de ce nom, ou le lieu ; tant que leur fichier ne se lit pas, Projets et Jeux seules, comme dans la barre
/// latérale.
fn page_nommee(nom: &str) -> Option<IdPage> {
    let trouver = |pages: &Pages| pages.nommee(nom).map(|page| page.id.clone());
    let page = pages::avec(trouver).unwrap_or_else(|_| trouver(&Pages::default()));
    page.or_else(|| lieux::nomme(nom))
}

impl Rangee {
    // ---- Ce que la liaison montre ----

    pub fn saisie(&self) -> Option<&str> {
        self.saisie.as_deref()
    }

    pub fn menu(&self) -> Option<&Menu> {
        self.menu.as_ref()
    }

    pub fn menu_x(&self) -> f32 {
        self.menu_x
    }

    pub fn segments(&self) -> &[Destination] {
        &self.segments
    }

    pub fn version_chemin(&self) -> u64 {
        self.version_chemin
    }

    /// Le dernier repli des segments montrés ; `None` tant qu'ils ne sont pas tous mesurés.
    pub fn repli(&self) -> Option<&Repli> {
        self.repli.as_ref()
    }

    // ---- Les segments ----

    pub fn aller_segment(&mut self, i: usize) {
        if let Some(segment) = self.segments.get(i) {
            let lieu = segment.lieu.clone();
            self.aller_a(lieu);
        }
    }

    /// Le dossier montré a pu changer : ses segments aussi, à remesurer avant tout repli. Vrai
    /// s'ils ont changé.
    pub(super) fn suivre_chemin(&mut self) -> bool {
        let panneau = self.panneau();
        let segments = match (panneau.dossier_de_l_onglet(), panneau.lieu_distant()) {
            (Some(dossier), _) => sous_dossiers::segments(dossier),
            (None, Some(lieu)) => distante::segments(lieu),
            (None, None) => (panneau.docker()).map_or_else(Vec::new, distante::segments_de_docker),
        };
        if segments == self.segments {
            return false;
        }
        self.largeurs = vec![None; segments.len()];
        self.segments = segments;
        self.repli = None;
        self.version_chemin += 1;
        true
    }

    /// Cette rangée prend le côté d'`ancienne` : la place du chemin y est la sienne, et Slint
    /// recrée ses segments, donc les remesure.
    pub(in crate::navigation) fn prendre_la_place_de(&mut self, ancienne: &Rangee) {
        self.place = ancienne.place;
        self.version_chemin = self.version_chemin.max(ancienne.version_chemin);
        self.oublier_les_mesures();
    }

    /// Cette rangée et `autre` viennent de changer de côté : la place du chemin reste au côté, et
    /// Slint recrée les segments de chacune.
    pub(in crate::navigation) fn echanger_la_place(&mut self, autre: &mut Rangee) {
        std::mem::swap(&mut self.place, &mut autre.place);
        let version = self.version_chemin.max(autre.version_chemin);
        for rangee in [self, autre] {
            rangee.version_chemin = version;
            rangee.oublier_les_mesures();
        }
    }

    /// Slint recrée les segments : leurs largeurs s'annoncent de nouveau, et le chemin se replie
    /// ensuite.
    pub(super) fn oublier_les_mesures(&mut self) {
        self.largeurs = vec![None; self.segments.len()];
        self.repli = None;
        self.version_chemin += 1;
    }

    // ---- La saisie et la recherche ----

    /// Ctrl+L, Alt+D, un clic dans l'adresse : taper un chemin. Un geste (R165).
    pub fn saisir(&mut self) {
        self.panneau_mut().noter_un_geste();
        self.poser_menu(None);
        let panneau = self.panneau();
        self.saisie = Some(
            match (panneau.dossier_de_l_onglet(), panneau.lieu_distant()) {
                (Some(dossier), _) => dossier.to_string_lossy().into_owned(),
                (None, Some(lieu)) => distante::a_changer(lieu),
                (None, None) => String::new(),
            },
        );
    }

    pub fn valider_saisie(&mut self, texte: &str) {
        if self.saisie.take().is_none() {
            return;
        }
        // Un texte rendu tel quel désigne le dossier montré, même si son nom n'est pas de
        // l'Unicode valide (le texte l'a abîmé) : on ne le remplace pas par ce texte.
        let ici = self.panneau().dossier_de_l_onglet();
        if let Some(ici) = ici.filter(|ici| texte == ici.to_string_lossy()) {
            // `aller` sur le dossier montré le relit et ferme la recherche, comme toute saisie.
            let ici = ici.to_path_buf();
            self.aller(&ici);
            return;
        }
        if let Some(lieu) = distante::lire(texte, self.panneau().ailleurs()) {
            self.aller_a(Lieu::ailleurs(lieu));
            return;
        }
        // Puis `.` et `..` résolus comme Windows les résout (R241) : sans lire le disque.
        let chemin = normaliser_saisie(texte, &|v| std::env::var(v).ok());
        let chemin = Path::new(&chemin);
        // Sans disque ni partage, un chemin n'existe pour personne ici : c'est peut-être le nom d'une page.
        let sans_racine = matches!(chemin.components().next(), Some(Component::Normal(_)));
        if sans_racine && let Some(page) = page_nommee(texte) {
            self.aller_a(Lieu::page(page));
        } else if !chemin.as_os_str().is_empty() {
            self.aller(&resoudre_points(chemin));
        }
    }

    pub fn annuler_saisie(&mut self) {
        self.saisie = None;
    }

    /// Ferme la saisie et le menu du chemin : la recherche, qui filtre la liste, reste.
    pub(in crate::navigation) fn fermer_l_adresse(&mut self) {
        self.saisie = None;
        self.poser_menu(None);
    }

    /// Ouvre la recherche, sur tous les disques si `partout` ; déjà ouverte, elle n'y passe que pour cela.
    pub fn chercher(&mut self, partout: bool) {
        self.fermer_l_adresse();
        self.panneau_mut().ouvrir_recherche();
        if partout {
            self.panneau_mut().porter_la_recherche(Portee::Partout);
        }
    }

    pub fn filtrer(&mut self, texte: &str) {
        self.panneau_mut().filtrer(texte);
    }

    /// Une lettre tapée dans la liste.
    pub fn ecrire_dans_la_recherche(&mut self, c: char) {
        self.fermer_l_adresse();
        self.panneau_mut().ecrire_dans_la_recherche(c);
    }

    pub fn fermer_recherche(&mut self) {
        self.panneau_mut().fermer_recherche();
    }

    // ---- Le menu du chemin ----

    /// Ouvre, remplace ou ferme le menu. L'ouvrier d'un menu refermé ou remplacé s'arrête.
    pub(super) fn poser_menu(&mut self, menu: Option<Menu>) {
        let generation = menu.as_ref().map_or(0, |m| m.generation);
        self.menu_courant.store(generation, Ordering::Relaxed);
        self.menu = menu;
    }

    /// La flèche d'un segment, à `x` dans la fenêtre : ses sous-dossiers, lus par un ouvrier.
    /// La même flèche referme le menu.
    pub(in crate::navigation) fn derouler(&mut self, i: usize, x: f32, poste: &Poste) {
        if self.menu.as_ref().map(|m| m.ancre) == Some(Ancre::Fleche(i)) {
            self.poser_menu(None);
            return;
        }
        let Some(segment) = self.segments.get(i) else {
            return;
        };
        let lieu = segment.lieu.clone();
        if (lieu.ailleurs.as_ref()).is_some_and(|ailleurs| ailleurs.docker().is_some()) {
            // Ses conteneurs ne sont pas des dossiers.
            return;
        }
        let generation = nouvelle_generation();
        self.saisie = None;
        self.menu_x = x - 8.0;
        // Le menu est posé avant que l'ouvrier parte : il se sait attendu dès sa naissance.
        self.poser_menu(Some(Menu {
            ancre: Ancre::Fleche(i),
            generation,
            ici: self.segments.get(i + 1).map(|s| s.lieu.clone()),
            destinations: None,
        }));
        let poste = poste.clone();
        let retour = Arc::new(move |reponse| poste(Evenement::Menu(reponse)));
        let (voir_caches, courante) = (caches::montres(), self.menu_courant.clone());
        match lieu.ailleurs.as_ref().map(Ailleurs::dossier) {
            None => lire_sous_dossiers(lieu.chemin, voir_caches, generation, courante, retour),
            Some(Some(distant)) => {
                let distant = distant.clone();
                lire_les_sous_dossiers_d_ailleurs(
                    distant,
                    voir_caches,
                    generation,
                    courante,
                    retour,
                );
            }
            // Aucun segment n'y mène.
            Some(None) => {}
        }
    }

    /// « … », à `x` dans la fenêtre : les segments repliés, du disque au plus proche.
    pub fn derouler_plis(&mut self, x: f32) {
        if self.menu.as_ref().map(|m| m.ancre) == Some(Ancre::Plis) {
            self.poser_menu(None);
            return;
        }
        let Some(repli) = self.repli.as_ref().filter(|r| r.plis()) else {
            return;
        };
        let destinations = destinations_des_plis(&self.segments, repli);
        self.saisie = None;
        self.menu_x = x - 8.0;
        self.poser_menu(Some(Menu {
            ancre: Ancre::Plis,
            generation: 0,
            ici: None,
            destinations: Some(Ok(destinations)),
        }));
    }

    pub fn choisir_menu(&mut self, i: usize) {
        let lieu = match self.menu.as_ref().and_then(|m| m.destinations.as_ref()) {
            Some(Ok(destinations)) => destinations.get(i).map(|d| d.lieu.clone()),
            _ => None,
        };
        if let Some(lieu) = lieu {
            self.aller_a(lieu);
        }
    }

    pub fn fermer_menu(&mut self) {
        self.poser_menu(None);
    }

    // ---- Le repli du chemin ----

    /// La largeur naturelle d'un segment, annoncée par Slint ; vrai si elle a changé.
    pub fn mesure_segment(&mut self, i: usize, largeur: f32) -> bool {
        match self.largeurs.get_mut(i) {
            Some(case) if *case != Some(largeur) => {
                *case = Some(largeur);
                true
            }
            _ => false,
        }
    }

    /// La place du chemin, annoncée par Slint ; vrai si elle a changé.
    pub fn mesure_chemin(&mut self, place: f32) -> bool {
        let change = self.place != Some(place);
        self.place = Some(place);
        change
    }

    /// Replie le chemin selon les dernières mesures ; vrai si le repli a changé.
    pub fn replier_chemin(&mut self) -> bool {
        let Some(place) = self.place else {
            return false;
        };
        let Some(largeurs) = self.largeurs.iter().copied().collect::<Option<Vec<f32>>>() else {
            return false;
        };
        if largeurs.is_empty() {
            return false;
        }
        let repli = Some(replier(&largeurs, place, LARGEUR_PLIS));
        let change = repli != self.repli;
        self.repli = repli;
        change
    }
}
