//! La page Jeux d'un onglet : les jeux du dernier relevé ([`crate::jeux`]) et ceux que l'utilisateur a ajoutés, moins
//! ceux qu'il a masqués.
//!
//! L'onglet montre le relevé qu'il a pris, et n'en prend un neuf que souris au repos : ce qui est sous elle ne change
//! pas entre l'appui et le relâché, ni entre les deux clics d'un double-clic.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::rc::Rc;
use std::time::Duration;

use recif_core::magasins::Presence;
use recif_core::magasins::releve::Releve;
use recif_core::pages::{CleDeJeu, IdPage, JeuMontre, Pages};
use recif_core::raccourcis::Commande;
use slint::{Timer, TimerMode};

use super::{Montre, PageMontree};
use crate::apercu::horloge;
use crate::contenu::{EtatDeFiche, Fiches};
use crate::jeux::{self, Quand};
use crate::ouvriers::Lecture;
use crate::panneau::Panneau;
use crate::raccourcis;
use crate::vie::relais;

/// Au-delà, un second appui n'est plus celui d'un double-clic (500 ms pour Windows, sauf réglage).
const APRES_L_APPUI: Duration = Duration::from_millis(600);

/// Ce qu'un onglet retient de la page Jeux ; rien ne sert pour les autres pages.
pub(super) struct JeuxDeLOnglet {
    releve: Rc<Releve>,
    /// Combien de jeux de la page sont masqués.
    masques: usize,
    /// Les jeux masqués se montrent aussi.
    avec_les_masques: bool,
    /// Le dernier appui de la souris dans la liste, à l'horloge de l'appli.
    appui: Cell<Option<Duration>>,
    /// Court tant qu'un relevé attend que la souris se repose.
    minuterie: Timer,
}

impl JeuxDeLOnglet {
    pub(super) fn nouveaux() -> Self {
        Self {
            releve: jeux::releve(),
            masques: 0,
            avec_les_masques: false,
            appui: Cell::new(None),
            minuterie: Timer::default(),
        }
    }

    pub(super) fn taire(&self) {
        self.minuterie.stop();
    }

    /// Les jeux à montrer, dans leur ordre.
    pub(super) fn montrer(&mut self, pages: &Pages) -> Vec<Montre> {
        let mut jeux = pages.jeux(&self.releve);
        self.masques = jeux.iter().filter(|jeu| jeu.reglages.masque).count();
        if !self.avec_les_masques {
            jeux.retain(|jeu| !jeu.reglages.masque);
        }
        let montres = jeux.into_iter().map(|jeu| Montre {
            chemin: jeu.chemin.clone(),
            est_dossier: jeu.est_dossier,
            nom: jeu.nom.clone(),
            jeu: Some(Rc::new(jeu)),
        });
        montres.collect()
    }
}

/// Un disque ou un magasin qui n'a pas répondu au relevé : le jeu est éteint avant même que l'onglet le vérifie.
pub(super) fn etat_montre(connu: EtatDeFiche, jeu: Option<&JeuMontre>) -> EtatDeFiche {
    let releve = jeu.and_then(|jeu| jeu.releve.as_ref());
    match releve {
        Some(releve) if connu == EtatDeFiche::Demande && releve.presence != Presence::Presente => {
            EtatDeFiche::EnAttente
        }
        _ => connu,
    }
}

/// Les jeux qui ont changé de dossier : un jeu trouvé se suit par son magasin, un jeu ajouté à la main s'il est le seul
/// à être parti, et un autre le seul à être arrivé.
pub(super) fn renommes(avant: &Fiches, apres: &[Montre]) -> Vec<(OsString, OsString)> {
    let cle = |jeu: &JeuMontre| {
        jeu.releve
            .as_ref()
            .map(|releve| CleDeJeu::from(&releve.jeu))
    };
    let la: HashSet<&OsStr> = apres
        .iter()
        .map(|montre| montre.chemin.as_os_str())
        .collect();
    let mut trouves: HashMap<CleDeJeu, &OsString> = HashMap::new();
    let mut ajoutes = Vec::new();
    for (nom, fiche) in avant
        .iter()
        .filter(|(nom, _)| !la.contains(nom.as_os_str()))
    {
        match fiche.jeu.as_deref().map(cle) {
            Some(Some(cle)) => {
                trouves.insert(cle, nom);
            }
            Some(None) => ajoutes.push(nom),
            None => {}
        }
    }
    let mut suivis = Vec::new();
    let mut arrives = Vec::new();
    let nouveaux = apres
        .iter()
        .filter(|montre| !avant.contains_key(montre.chemin.as_os_str()));
    for montre in nouveaux {
        match montre.jeu.as_deref().map(cle) {
            Some(Some(cle)) => {
                let ancien = trouves.remove(&cle);
                suivis.extend(ancien.map(|ancien| (ancien.clone(), montre.nom_de_l_entree())));
            }
            _ => arrives.push(montre.nom_de_l_entree()),
        }
    }
    if let ([ancien], [_]) = (&ajoutes[..], &arrives[..]) {
        suivis.extend(
            arrives
                .into_iter()
                .map(|nouveau| ((*ancien).clone(), nouveau)),
        );
    }
    suivis
}

impl PageMontree {
    pub(super) fn est_celle_des_jeux(&self) -> bool {
        self.id == IdPage::jeux()
    }
}

impl Panneau {
    fn page_jeux(&self) -> Option<&PageMontree> {
        self.page_montree().filter(|page| page.est_celle_des_jeux())
    }

    /// La liste montre la page Jeux.
    pub fn montre_les_jeux(&self) -> bool {
        self.page_de_la_liste() == Some(&IdPage::jeux())
    }

    /// Demande un relevé si l'onglet est sur la page Jeux et se montre. Les fenêtres en suivront la réponse.
    pub(in crate::panneau) fn chercher_les_jeux(&self, quand: Quand) {
        if self.page_jeux().is_none() || self.est_cache() || self.dort() {
            return;
        }
        if quand == Quand::SiVieux && jeux::cherche() {
            return;
        }
        jeux::demander(
            quand,
            Rc::new(|avis| {
                if avis.change || avis.fini {
                    relais::pages_changees();
                }
            }),
        );
    }

    /// Un bouton de la souris se presse dans la liste.
    pub(in crate::panneau) fn noter_un_appui(&self) {
        if let Some(page) = self.page_jeux() {
            page.jeux.appui.set(Some(horloge::maintenant()));
        }
    }

    fn souris_occupee(&self, page: &PageMontree) -> bool {
        let recent = |appui| horloge::maintenant().saturating_sub(appui) < APRES_L_APPUI;
        self.contenu().retient_un_choix() || page.jeux.appui.get().is_some_and(recent)
    }

    /// Prend le dernier relevé, ou le prendra quand la souris se reposera.
    pub(super) fn prendre_le_releve(&mut self) {
        let Some(page) = self.page_jeux() else {
            return;
        };
        let releve = jeux::releve();
        if Rc::ptr_eq(&releve, &page.jeux.releve) {
            return;
        }
        if self.souris_occupee(page) {
            let retour = self.retour.clone();
            let sonner = move || retour(Lecture::PrendreLeReleve);
            (page.jeux.minuterie).start(TimerMode::SingleShot, APRES_L_APPUI, sonner);
        } else if let Some(page) = self.page_montree_mut() {
            page.jeux.minuterie.stop();
            page.jeux.releve = releve;
        }
    }

    /// La minuterie a sonné ; vrai si la liste a changé.
    pub(in crate::panneau) fn prendre_le_releve_attendu(&mut self) -> bool {
        self.page_jeux().is_some() && !self.dort() && self.remontrer_la_page()
    }

    /// Combien de jeux de la page sont masqués.
    pub fn jeux_masques(&self) -> usize {
        self.page_jeux().map_or(0, |page| page.jeux.masques)
    }

    /// Les jeux masqués se montrent aussi.
    pub fn montre_les_masques(&self) -> bool {
        self.page_jeux()
            .is_some_and(|page| page.jeux.avec_les_masques)
    }

    /// Le relevé d'où viennent les jeux que l'onglet montre ; hors de la page Jeux, le dernier.
    pub fn releve_des_jeux(&self) -> Rc<Releve> {
        let montre = self.page_jeux().map(|page| page.jeux.releve.clone());
        montre.unwrap_or_else(jeux::releve)
    }

    /// Montre aussi les jeux masqués, ou plus. L'onglet l'oublie en allant ailleurs. Vrai si la liste a changé.
    pub fn montrer_les_masques(&mut self, oui: bool) -> bool {
        if self.page_jeux().is_none() || self.dort() {
            return false;
        }
        if let Some(page) = self.page_montree_mut() {
            page.jeux.avec_les_masques = oui;
        }
        self.remontrer_la_page()
    }

    /// Ce que dit la page Jeux quand elle n'a rien à montrer.
    pub fn message_des_jeux(&self) -> &'static str {
        let Some(page) = self.page_jeux() else {
            return "";
        };
        if page.jeux.masques > 0 {
            "Tous les jeux de cette page sont masqués."
        } else if jeux::cherche() {
            "Recherche des jeux…"
        } else if page.jeux.releve.heure == 0 {
            recommencer("Les jeux de ce PC n'ont pas pu être cherchés.")
        } else if !page.jeux.releve.complet {
            recommencer("Aucun jeu trouvé pour l'instant : un disque ne répond pas.")
        } else {
            "Aucun jeu trouvé sur ce PC. « Ajouter un jeu », au-dessus, en ajoute un par son dossier."
        }
    }
}

/// `debut`, puis comment les chercher encore.
fn recommencer(debut: &str) -> &'static str {
    raccourcis::dire(Commande::Actualiser, |touche| match touche {
        Some(touche) => format!("{debut} {touche} recommence."),
        None => format!("{debut} Actualise pour recommencer."),
    })
}
