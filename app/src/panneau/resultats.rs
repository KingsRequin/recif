//! L'état de la recherche d'un onglet (Ctrl+F) : ce qu'il cherche, les étages qu'Everything a rendus (ou, sans
//! lui, le parcours des sous-dossiers : `repli.rs`), et l'affichage de « Partout », qui n'est celui d'aucun dossier.

mod fraicheur;
mod repli;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use recif_core::entree::{Entree, attr};
use recif_core::requete::{Endroit, Portee, Recherche};
use recif_core::texte::Motif;
use recif_core::tri::{Colonne, Tri, trier};
use recif_core::vues::{Affichage, Vue};

use crate::apercu::horloge;
use crate::caches;
use crate::ouvriers::nouvelle_generation;
use crate::ouvriers::recherche::Echec;
pub(super) use fraicheur::AVANT_DE_REDEMANDER;
use fraicheur::Fraicheur;
use repli::Repli;

/// La recherche ouverte d'un onglet.
pub struct Resultats {
    recherche: Recherche,
    /// L'historique l'a rendue, et rien n'y a été cherché depuis : le clavier reste à ses résultats.
    rendue: bool,
    /// Celui de son texte, replié une fois ; `None` quand il ne cache rien.
    motif: Option<Motif>,
    /// Ce qui vient d'ailleurs que du dossier même, dans l'ordre où les étages se montrent.
    etages: Vec<Etage>,
    etat: Etat,
    /// Depuis quand elle est en cours, à l'horloge de l'appli : une frappe de plus n'y change rien.
    depuis: Option<Duration>,
    partout: Affichage,
    /// Le numéro que l'ouvrier, unique, donne à cet onglet.
    onglet: u64,
    /// La génération de la dernière demande : les réponses des autres sont jetées.
    generation: u64,
    /// La même, partagée avec l'ouvrier pour qu'il se taise une fois périmé.
    courante: Arc<AtomicU64>,
    /// Ce que les opérations de Récif ont changé depuis.
    fraicheur: Fraicheur,
    /// Ce qui tient lieu d'Everything quand il ne répond pas.
    repli: Repli,
}

/// Ce qu'un étage a rendu, encore juste pour la recherche en cours.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Etage {
    pub endroit: Endroit,
    /// Tout ce qui correspond, montré ou non ; `None` depuis un changement de la recherche, jusqu'à la
    /// réponse.
    pub total: Option<u32>,
    /// Triées selon la liste.
    pub entrees: Vec<Entree>,
    /// La demande qui l'a rendu.
    generation: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Etat {
    /// L'onglet est caché ou dort, ou son dossier ne se lit pas : elle partira ensuite.
    AFaire,
    EnCours,
    /// Tout ce qui devait venir est là.
    Finie,
    /// La suite ne viendra pas ; ce qui est montré reste.
    Echouee(Echec),
}

impl Default for Resultats {
    /// Rien n'est encore cherché. « Partout » part du plus récent au plus ancien (R1007).
    fn default() -> Self {
        Self {
            recherche: Recherche::default(),
            rendue: false,
            motif: None,
            etages: Vec::new(),
            etat: Etat::Finie,
            depuis: None,
            partout: Affichage {
                vue: Vue::default(),
                tri: Tri {
                    colonne: Colonne::Modifie,
                    croissant: false,
                    dossiers_d_abord: false,
                    ..Tri::default()
                },
            },
            onglet: nouvelle_generation(),
            generation: 0,
            courante: Arc::default(),
            fraicheur: Fraicheur::default(),
            repli: Repli::default(),
        }
    }
}

impl Resultats {
    /// Celle d'un lieu qui se remontre : ses étages reviendront.
    pub(super) fn de(recherche: Recherche) -> Self {
        let mut resultats = Self::default();
        resultats.changer(recherche, caches::montres());
        resultats.rendue = true;
        resultats
    }

    pub fn recherche(&self) -> &Recherche {
        &self.recherche
    }

    pub fn rendue(&self) -> bool {
        self.rendue
    }

    /// Le sien parmi toutes les recherches ouvertes : son champ sait qu'il en montre une autre.
    pub fn numero(&self) -> u64 {
        self.onglet
    }

    pub fn etages(&self) -> &[Etage] {
        &self.etages
    }

    /// Un étage a répondu à la recherche en cours, même sans résultat, ou plus rien ne viendra.
    pub fn a_repondu(&self) -> bool {
        self.close() || self.etages.iter().any(|etage| etage.total.is_some())
    }

    pub fn etat(&self) -> Etat {
        self.etat
    }

    pub fn partout(&self) -> bool {
        self.recherche.portee == Portee::Partout
    }

    /// Un texte ou un filtre dit quoi chercher.
    pub fn demande(&self) -> bool {
        self.motif.is_some() || !self.recherche.filtres.est_vide()
    }

    /// La liste montre autre chose que le dossier entier.
    pub fn actifs(&self) -> bool {
        self.partout() || self.demande()
    }

    /// Plus rien ne viendra.
    pub fn close(&self) -> bool {
        matches!(self.etat, Etat::Finie | Etat::Echouee(_))
    }

    /// Combien de résultats ne se montrent pas : ceux que les étages n'ont pas rendus.
    pub fn restants(&self) -> u64 {
        (self.etages.iter())
            .filter_map(|e| u64::from(e.total?).checked_sub(e.entrees.len() as u64))
            .sum()
    }

    /// Depuis combien de temps elle est en cours, à l'heure `maintenant` ; `None` si elle ne l'est pas.
    pub fn attente(&self, maintenant: Duration) -> Option<Duration> {
        self.depuis.map(|depuis| maintenant.saturating_sub(depuis))
    }

    /// Un étage a plus de résultats qu'il n'en a rendu.
    pub(super) fn a_la_limite(&self) -> bool {
        self.restants() > 0
    }

    /// Une entrée du dossier même se montre-t-elle ?
    pub(super) fn montre_du_dossier(&self, entree: &Entree) -> bool {
        !self.partout() && (self.correspond(entree) || self.fraicheur.tient(&entree.nom))
    }

    /// Une entrée d'une page se montre-t-elle ? Son texte se cherche dans le nom de sa fiche.
    pub(super) fn montre_de_la_page(&self, entree: &Entree, nom: &str) -> bool {
        !self.partout()
            && self.recherche.filtres.montre(entree)
            && (self.motif.as_ref()).is_none_or(|motif| motif.trouve_dans(nom, nom))
    }

    fn correspond(&self, entree: &Entree) -> bool {
        self.recherche.filtres.montre(entree)
            && self.motif.as_ref().is_none_or(|motif| {
                // Le nom est un chemin à plat, et dans un étage.
                motif.trouve_dans(&entree.nom_affiche(), &entree.chemin_a_chercher())
            })
    }

    /// Cherche `recherche` à la place de celle d'avant : ce qui ne correspond plus s'en va aussitôt des
    /// étages. Ceux d'une autre portée ne valent rien ici, leurs noms y sont écrits autrement.
    pub(super) fn changer(&mut self, recherche: Recherche, voir_caches: bool) {
        let autre_portee = recherche.portee != self.recherche.portee;
        let motif = Motif::new(&recherche.texte);
        self.motif = (!motif.est_vide()).then_some(motif);
        self.recherche = recherche;
        self.rendue = false;
        self.fraicheur.changer(autre_portee);
        // La liste se refait de toute façon : le dossier même se filtre aussi.
        if autre_portee || !self.demande() {
            let _ = self.vider();
            // Un disque hors de l'index ne dit rien de « Partout ».
            self.repli.oublier();
        }
        let _ = self.trier_ce_qui_reste(voir_caches);
    }

    /// Retire des étages ce qui ne correspond plus, ou ne se montre plus ; leurs totaux ne valent plus.
    /// Vrai si ce qui se montre change.
    #[must_use = "la liste montrée se recompose"]
    pub(super) fn trier_ce_qui_reste(&mut self, voir_caches: bool) -> bool {
        let mut etages = std::mem::take(&mut self.etages);
        let mut change = false;
        for etage in &mut etages {
            etage.total = None;
            let avant = etage.entrees.len();
            (etage.entrees).retain(|e| {
                (self.correspond(e) || self.fraicheur.tient(&e.nom))
                    && attr::est_montre(e.attributs, voir_caches)
            });
            change |= etage.entrees.len() != avant;
        }
        self.etages = etages;
        change
    }

    /// Vrai si ce qui se montre change.
    #[must_use = "la liste montrée se recompose"]
    pub(super) fn vider(&mut self) -> bool {
        let etages = std::mem::take(&mut self.etages);
        etages.iter().any(|etage| !etage.entrees.is_empty())
    }

    /// Les étages se rangent selon `tri`.
    pub(super) fn ranger(&mut self, tri: &Tri) {
        for etage in &mut self.etages {
            trier(&mut etage.entrees, tri);
        }
    }

    pub(super) fn affichage_de_partout(&self) -> Affichage {
        self.partout
    }

    pub(super) fn poser_l_affichage_de_partout(&mut self, affichage: Affichage) {
        self.partout = affichage;
    }

    /// Toute demande d'avant se tait : ses réponses seront jetées.
    pub(super) fn taire(&mut self, etat: Etat) {
        self.generation = nouvelle_generation();
        self.courante.store(self.generation, Ordering::Relaxed);
        self.repli.taire();
        self.fraicheur.taire();
        self.passer(etat);
    }

    fn passer(&mut self, etat: Etat) {
        self.etat = etat;
        self.depuis =
            (etat == Etat::EnCours).then(|| self.depuis.unwrap_or_else(horloge::maintenant));
    }

    /// Rien n'est à demander à Everything.
    pub(super) fn ne_rien_demander(&mut self) {
        self.taire(Etat::Finie);
        self.repli.oublier();
    }

    pub(super) fn everything_repond(&mut self) {
        self.repli.oublier();
    }

    /// Ce que l'ouvrier rapporte à une demande faite maintenant : l'onglet, sa génération, et la même
    /// partagée.
    pub(super) fn adresse(&self) -> (u64, u64, Arc<AtomicU64>) {
        (self.onglet, self.generation, Arc::clone(&self.courante))
    }

    /// Vrai si l'onglet attend encore la réponse de cette génération.
    pub(super) fn attend(&self, generation: u64) -> bool {
        self.etat == Etat::EnCours && self.generation == generation
    }

    /// Un étage arrive, trié selon `tri`, à la place de celui d'avant ; le dossier même n'en est pas un.
    /// Vrai si ce qui se montre change.
    #[must_use = "la liste montrée se recompose"]
    pub(super) fn poser(
        &mut self,
        endroit: Endroit,
        total: u32,
        entrees: Vec<Entree>,
        tri: &Tri,
    ) -> bool {
        if endroit == Endroit::Dossier {
            return false;
        }
        let mut neuf = Etage {
            endroit,
            total: Some(total),
            entrees,
            generation: self.generation,
        };
        let place = self.etages.binary_search_by_key(&endroit, |e| e.endroit);
        match place {
            Ok(rang) => {
                let ancien = self.etages.remove(rang);
                self.corriger(&mut neuf, Some(&ancien), tri);
                let change = ancien.entrees != neuf.entrees;
                self.etages.insert(rang, neuf);
                change
            }
            Err(rang) => {
                self.corriger(&mut neuf, None, tri);
                let change = !neuf.entrees.is_empty();
                self.etages.insert(rang, neuf);
                change
            }
        }
    }

    /// La dernière réponse est là : un étage d'avant qu'elle n'a pas refait n'existe plus. Vrai si ce qui
    /// se montre change.
    #[must_use = "la liste montrée se recompose"]
    pub(super) fn finir(&mut self) -> bool {
        self.passer(Etat::Finie);
        let mut change = false;
        let mut etages = std::mem::take(&mut self.etages);
        etages.retain_mut(|etage| {
            if etage.generation == self.generation {
                return true;
            }
            let avant = etage.entrees.len();
            let reste = self.reduire(etage);
            change |= etage.entrees.len() != avant;
            reste
        });
        self.etages = etages;
        change
    }

    /// La suite ne viendra pas.
    pub(super) fn echouer(&mut self, echec: Echec) {
        self.repli.cesser_de_parcourir();
        self.repli.taire();
        self.passer(Etat::Echouee(echec));
    }
}

impl Drop for Resultats {
    /// La recherche fermée, ou son onglet, l'ouvrier se tait (aucune génération ne vaut 0).
    fn drop(&mut self) {
        self.courante.store(0, Ordering::Relaxed);
    }
}
