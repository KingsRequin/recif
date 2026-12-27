//! Un onglet sur les Récents (R1405) : ce que l'historique de Récif retient (`crate::recents`), groupé par
//! jour. Une ligne est nommée par le chemin entier de son élément. Elle se montre aussitôt, sans rien lire ;
//! l'existence se vérifie ensuite, un appel par disque. Un élément disparu se cache, mais l'historique le
//! garde : son disque peut revenir. Un partage n'est jamais demandé, un disque endormi n'est pas réveillé : ce
//! qu'ils portent se montre tel quel.

use std::collections::{BTreeMap, HashMap};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use recif_core::chemin::{lettre_du_chemin, rebaser};
use recif_core::entree::{Entree, Ouverture};
use recif_core::groupes::Groupement;
use recif_core::recents::{Recent, Recents};
use recif_core::tri::{Colonne, Tri, trier};
use recif_core::vues::Affichage;
use recif_sys::temps::date_locale_de_ms;

use super::Panneau;
use super::composition::Apport;
use super::en_place::EnPlace;
use super::endroit::Emplacement;
use super::page::renommes;
use crate::contenu::{EtatDeFiche, Fiche, Fiches};
use crate::exterieur::{self, Relu};
use crate::navigation::nom_du_dossier;
use crate::ouvriers::{Lecture, nouvelle_generation, volume_de};
use crate::{jour, recents};

/// Leur nom, partout où ils se nomment.
pub const NOM: &str = "Récents";

/// L'historique d'un onglet, et ce que les disques en ont dit.
#[derive(Default)]
pub(super) struct RecentsMontres {
    /// Les chemins de l'historique, dans son ordre, même ceux qui se cachent.
    chemins: Vec<OsString>,
    /// Sous le nom de l'entrée.
    vus: HashMap<OsString, Vu>,
    /// Les dernières montrées ; `None` avant, et pendant le sommeil.
    fiches: Option<Rc<Fiches>>,
    /// L'en-tête proposait d'effacer.
    a_effacer: bool,
}

/// Ce qu'un disque a dit d'un élément.
struct Vu {
    /// L'ouverture que l'historique retenait alors.
    ouvert_ms: i64,
    /// La dernière vérification demandée : la réponse d'une autre est jetée. 0 : aucune.
    demandee: u64,
    /// Sa réponse n'est pas encore là.
    en_route: bool,
    etat: EtatDeFiche,
    /// Ce qu'il en a dit la dernière fois.
    lue: Option<Entree>,
}

impl Default for Vu {
    fn default() -> Self {
        Self {
            ouvert_ms: 0,
            demandee: 0,
            en_route: false,
            etat: EtatDeFiche::TelQuel,
            lue: None,
        }
    }
}

impl Vu {
    /// Il a servi depuis ce que son disque en a dit : il était là, et se revérifie.
    fn a_servi(&mut self, ouvert_ms: i64) {
        self.ouvert_ms = ouvert_ms;
        self.demandee = 0;
        self.en_route = false;
        if self.etat == EtatDeFiche::Introuvable {
            self.etat = EtatDeFiche::TelQuel;
        }
    }
}

impl RecentsMontres {
    /// Plus rien n'est attendu ; ce qui est connu reste.
    pub(super) fn taire(&mut self) {
        for vu in self.vus.values_mut() {
            vu.en_route = false;
        }
    }

    /// L'onglet s'endort : il ne garde aucune entrée.
    pub(super) fn oublier(&mut self) {
        *self = Self::default();
    }

    pub(super) fn fiches(&self) -> Option<&Rc<Fiches>> {
        self.fiches.as_ref()
    }

    /// Un élément a changé de chemin : ce qu'on en savait reste montré, et se vérifie là où il est.
    fn renommer(&mut self, ancien: &OsString, nouveau: &OsString) {
        if let Some(vu) = self.vus.remove(ancien) {
            let vu = Vu {
                demandee: 0,
                en_route: false,
                ..vu
            };
            self.vus.insert(nouveau.clone(), vu);
        }
    }

    /// Ce que la liste montre de ces éléments : tous, sauf ceux que leur disque n'a plus.
    fn montrer(&mut self, elements: &[Recent]) -> (Vec<Entree>, Fiches) {
        let mut vus = std::mem::take(&mut self.vus);
        let mut entrees = Vec::with_capacity(elements.len());
        let mut fiches = Fiches::with_capacity(elements.len());
        for (depuis, element) in elements.iter().enumerate() {
            let nom = element.chemin.clone().into_os_string();
            let mut vu = vus.remove(&nom).unwrap_or_default();
            if vu.ouvert_ms != element.ouvert_ms {
                vu.a_servi(element.ouvert_ms);
            }
            if vu.etat != EtatDeFiche::Introuvable {
                entrees.push(entree_de(element, depuis, &vu));
                let fiche = Fiche {
                    nom: nom_du_dossier(&element.chemin),
                    etat: vu.etat,
                    projet: None,
                    jeu: None,
                };
                fiches.insert(nom.clone(), fiche);
            }
            self.vus.insert(nom, vu);
        }
        (entrees, fiches)
    }
}

/// L'élément qui a servi avant `depuis` autres.
fn entree_de(element: &Recent, depuis: usize, vu: &Vu) -> Entree {
    Entree {
        nom: element.chemin.clone().into_os_string(),
        recent: Some(Box::new(Ouverture {
            depuis,
            ouvert: date_locale_de_ms(element.ouvert_ms),
            lu: vu.lue.is_some(),
        })),
        ..vu.lue.clone().unwrap_or_else(|| Entree {
            est_dossier: element.est_dossier,
            ..Entree::default()
        })
    }
}

/// Toujours en détails, groupés par jour ; le dernier ouvert d'abord, dossiers et fichiers mêlés.
pub(super) fn affichage_des_recents() -> Affichage {
    Affichage {
        tri: Tri {
            colonne: Colonne::Ouvert,
            croissant: false,
            dossiers_d_abord: false,
            groupe: Groupement::Date(jour::aujourd_hui()),
            ..Tri::default()
        },
        ..Affichage::default()
    }
}

impl Panneau {
    /// La liste montre les Récents, filtrés ou non.
    pub fn montre_les_recents(&self) -> bool {
        self.recents_montres().is_some() && !self.en_partout()
    }

    pub(super) fn recents_montres(&self) -> Option<&RecentsMontres> {
        match &self.emplacement {
            Emplacement::Recents(recents) => Some(recents),
            Emplacement::Dossier(_)
            | Emplacement::Page(_)
            | Emplacement::Corbeille(_)
            | Emplacement::Ailleurs(_) => None,
        }
    }

    pub(super) fn recents_montres_mut(&mut self) -> Option<&mut RecentsMontres> {
        match &mut self.emplacement {
            Emplacement::Recents(recents) => Some(recents),
            Emplacement::Dossier(_)
            | Emplacement::Page(_)
            | Emplacement::Corbeille(_)
            | Emplacement::Ailleurs(_) => None,
        }
    }

    /// Combien d'éléments l'onglet a à montrer, filtrés ou non.
    pub fn nombre_de_recents(&self) -> usize {
        self.dans_le_dossier(<[Entree]>::len)
    }

    /// Ce qui se dit à la place des lignes, s'il n'y en a aucune.
    pub fn message_des_recents(&self) -> &'static str {
        if recents::est_illisible() {
            "L'historique ne se lit pas : un autre programme tient son fichier."
        } else if recents::avec(Recents::est_vide) {
            "Rien de récent. Les fichiers que tu ouvres et les dossiers où tu t'arrêtes arrivent ici."
        } else {
            "Rien de ce que tu as ouvert n'est encore à sa place."
        }
    }

    /// Ce que [`Panneau::lire`] fait des Récents : ils se montrent aussitôt, puis se vérifient tous.
    pub(super) fn lire_les_recents(&mut self) {
        self.suivi.repartir(self.generation, false);
        self.chargement = None;
        self.montrer_les_recents();
        self.verifier_les_recents();
        if self.reposer() {
            self.liste_changee();
        }
    }

    /// L'historique a changé, d'ici ou d'une autre fenêtre. Vrai si ce que l'onglet montre a changé.
    pub fn recents_changes(&mut self) -> bool {
        if self.recents_montres().is_none() || self.dort() {
            return false;
        }
        let change = self.montrer_les_recents();
        self.verifier_des_recents(|_, vu| vu.demandee == 0);
        if self.reposer() {
            self.liste_changee();
            return true;
        }
        change
    }

    /// Montre l'historique tel qu'il est, avec ce que les disques en ont dit ; ce qu'on y regardait reste en
    /// place. Vrai si la liste ou l'en-tête a changé.
    fn montrer_les_recents(&mut self) -> bool {
        let en_partout = self.en_partout();
        let tri = self.du_dossier.tri;
        let Some(montres) = self.recents_montres_mut() else {
            return false;
        };
        let proposait = std::mem::replace(&mut montres.a_effacer, recents::reste_a_effacer());
        let entete = montres.a_effacer != proposait;
        let elements = recents::avec(|recents| recents.elements().to_vec());
        let chemins: Vec<OsString> = (elements.iter())
            .map(|e| e.chemin.clone().into_os_string())
            .collect();
        let suivis = renommes(&montres.chemins, &chemins);
        montres.chemins = chemins;
        for (ancien, nouveau) in &suivis {
            montres.renommer(ancien, nouveau);
        }
        let (mut entrees, fiches) = montres.montrer(&elements);
        let memes = montres.fiches.as_deref() == Some(&fiches);
        montres.fiches = Some(Rc::new(fiches));
        // Les résultats de « Partout » suivent de leur côté ([`Panneau::suivre_parmi_les_resultats`]).
        if !en_partout {
            let mut contenu = self.contenu.borrow_mut();
            for (ancien, nouveau) in &suivis {
                contenu.renommer(ancien, nouveau);
            }
        }
        trier(&mut entrees, &tri);
        if memes && self.dans_le_dossier(|avant| avant == entrees) {
            return entete;
        }
        let anciennes = self.composer(Apport::Dossier(entrees));
        let tri = self.tri_montre();
        EnPlace::apres_la_relecture(&anciennes, &mut self.contenu.borrow_mut(), &tri);
        self.version_du_dossier += 1;
        self.liste_changee();
        true
    }

    /// Tout se vérifie : l'onglet s'ouvre ou se remontre, sa fenêtre redevient active, ou F5.
    pub(super) fn verifier_les_recents(&mut self) {
        self.verifier_des_recents(|_, _| true);
    }

    /// Une opération de Récif a touché ces chemins : les éléments qui en sont, ou sont dessous, se vérifient.
    pub(super) fn verifier_les_recents_touches(&mut self, chemins: &[PathBuf]) {
        self.verifier_des_recents(|recent, _| {
            (chemins.iter()).any(|touche| rebaser(recent, touche, Path::new("")).is_some())
        });
    }

    /// Des lecteurs sont apparus, ou partis : ce qu'ils portent se vérifie.
    pub fn volumes_des_recents_changes(
        &mut self,
        present: &impl Fn(char) -> bool,
        apparus: &[char],
    ) {
        self.verifier_des_recents(|recent, vu| {
            lettre_du_chemin(recent).is_some_and(|lettre| {
                vu.etat == EtatDeFiche::Presente && !present(lettre) || apparus.contains(&lettre)
            })
        });
    }

    /// Demande au disque, un appel pour chacun, si ceux que `voulu` désigne sont là. Un onglet caché le fera
    /// quand il se montrera.
    fn verifier_des_recents(&mut self, voulu: impl Fn(&Path, &Vu) -> bool) {
        if self.est_cache() || self.dort() {
            return;
        }
        let Some(montres) = self.recents_montres_mut() else {
            return;
        };
        let numero = nouvelle_generation();
        let mut par_disque: BTreeMap<OsString, Vec<PathBuf>> = BTreeMap::new();
        for (nom, vu) in &mut montres.vus {
            let chemin = Path::new(nom);
            // Sans lettre, c'est un partage : le demander réveillerait un serveur.
            if lettre_du_chemin(chemin).is_some() && voulu(chemin, vu) {
                vu.demandee = numero;
                vu.en_route = true;
                let du_disque = par_disque.entry(volume_de(chemin)).or_default();
                du_disque.push(chemin.to_path_buf());
            }
        }
        for mut chemins in par_disque.into_values() {
            chemins.sort_unstable();
            let (retour, noms) = (self.retour.clone(), chemins.clone());
            let rendre = Arc::new(move |relus: Vec<Relu>| {
                let noms = noms.iter().map(|chemin| chemin.clone().into_os_string());
                retour(Lecture::Recents {
                    numero,
                    relus: noms.zip(relus).collect(),
                });
            });
            exterieur::avec(|e| e.relire_sans_reveiller(chemins, rendre));
        }
    }

    /// Un disque a dit ce que sont devenus ses éléments ; vrai si la liste a changé. Rien ne se redemande : un
    /// disque qui se tait laisse ses lignes telles quelles.
    pub(super) fn recevoir_les_recents(
        &mut self,
        numero: u64,
        relus: Vec<(OsString, Relu)>,
    ) -> bool {
        if self.dort() {
            return false;
        }
        let Some(montres) = self.recents_montres_mut() else {
            return false;
        };
        for (nom, relu) in relus {
            let vu = montres.vus.get_mut(&nom);
            let Some(vu) = vu.filter(|vu| vu.en_route && vu.demandee == numero) else {
                continue;
            };
            vu.en_route = false;
            match relu {
                Relu::La(entree) => {
                    vu.etat = EtatDeFiche::Presente;
                    vu.lue = Some(entree);
                }
                Relu::Absent => {
                    vu.etat = EtatDeFiche::Introuvable;
                    vu.lue = None;
                }
                Relu::Refuse => vu.etat = EtatDeFiche::Refusee,
                // Il a pu partir depuis : ce qu'on en savait se montre, sans plus rien y lire.
                Relu::Illisible if vu.etat == EtatDeFiche::Presente => {
                    vu.etat = EtatDeFiche::TelQuel;
                }
                Relu::Illisible => {}
            }
        }
        self.montrer_les_recents()
    }
}

#[cfg(test)]
mod tests;
