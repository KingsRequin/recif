//! Un onglet sur la corbeille (R1403) : ce que l'utilisateur a jeté, de tous ses disques à la fois. Ce n'est
//! ni un dossier ni une page : une ligne est nommée par le chemin de son contenu, et se montre sous le nom
//! d'où elle vient. Chaque disque a son ouvrier ([`Suivi`]), qui le lit et le surveille tant que l'onglet
//! ne dort pas.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use recif_core::entree::Entree;
use recif_core::noms::{noms_distincts, verifier_nom};
use recif_core::tri::{Colonne, Tri, fusionner, trier};
use recif_core::vues::Affichage;
use recif_sys::corbeille::Racine;

use super::Panneau;
use super::composition::Apport;
use super::en_place::EnPlace;
use super::endroit::Emplacement;
use crate::exterieur::{self, Exterieur};
use crate::ouvriers::corbeille::{DeLaCorbeille, Issue, Suivi, chercher_les_racines};
use crate::ouvriers::{Lecture, Retour, nouvelle_generation};
use crate::raccourcis;

/// Son nom, partout où elle se nomme.
pub const NOM: &str = "Corbeille";

/// La corbeille d'un onglet, disque par disque.
#[derive(Default)]
pub(super) struct CorbeilleMontree {
    /// Celui de ses ouvriers : les réponses des autres sont jetées.
    numero: u64,
    /// `None` : pas encore cherchées.
    racines: Option<Vec<RacineMontree>>,
    /// Windows n'a pas dit où elle est.
    introuvable: bool,
    /// Ses disques se cherchent.
    cherche: bool,
    /// Ils sont à chercher de nouveau après.
    a_rechercher: bool,
}

struct RacineMontree {
    racine: Racine,
    /// `None` : son fil n'a pas pu naître.
    suivi: Option<Suivi>,
    etat: Etat,
    sans_fiche: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Etat {
    EnLecture,
    Lue,
    /// Ce disque n'a pas de corbeille.
    Absente,
    Illisible,
}

/// Ce que l'onglet sait de toute la corbeille.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BilanDeLaCorbeille {
    pub nombre: usize,
    pub taille: u64,
    /// Un de ses disques n'est pas encore lu.
    pub en_lecture: bool,
    /// Ceux qui ne le sont pas encore.
    pub attendus: Vec<PathBuf>,
    /// Ceux qui ne se lisent pas.
    pub illisibles: Vec<PathBuf>,
    /// Des contenus que rien ne décrit : ils ne se montrent pas (R1415).
    pub inconnus: usize,
}

/// Toujours en détails ; la dernière jetée d'abord, dossiers et fichiers mêlés.
pub(super) fn affichage_de_la_corbeille() -> Affichage {
    Affichage {
        tri: Tri {
            colonne: Colonne::Supprime,
            croissant: false,
            dossiers_d_abord: false,
            ..Tri::default()
        },
        ..Affichage::default()
    }
}

fn est_de(entree: &Entree, racine: &Path) -> bool {
    Path::new(&entree.nom).parent() == Some(racine)
}

impl CorbeilleMontree {
    /// Ses ouvriers s'arrêtent, et ne disent plus rien.
    pub(super) fn taire(&mut self) {
        *self = Self::default();
    }

    /// Un de ses disques, ou tous, sont encore à lire pour la première fois.
    pub(super) fn lit_encore(&self) -> bool {
        self.racines.as_ref().map_or(self.cherche, |racines| {
            racines.iter().any(|r| r.etat == Etat::EnLecture)
        })
    }
}

impl Panneau {
    /// L'onglet est sur la corbeille.
    pub fn montre_la_corbeille(&self) -> bool {
        self.corbeille_montree().is_some()
    }

    pub(super) fn corbeille_montree(&self) -> Option<&CorbeilleMontree> {
        match &self.emplacement {
            Emplacement::Corbeille(corbeille) => Some(corbeille),
            Emplacement::Dossier(_)
            | Emplacement::Page(_)
            | Emplacement::Recents(_)
            | Emplacement::Ailleurs(_) => None,
        }
    }

    pub(super) fn corbeille_montree_mut(&mut self) -> Option<&mut CorbeilleMontree> {
        match &mut self.emplacement {
            Emplacement::Corbeille(corbeille) => Some(corbeille),
            Emplacement::Dossier(_)
            | Emplacement::Page(_)
            | Emplacement::Recents(_)
            | Emplacement::Ailleurs(_) => None,
        }
    }

    /// Ce que l'onglet sait de toute la corbeille, filtrée ou non ; `None` ailleurs.
    pub fn bilan_de_la_corbeille(&self) -> Option<BilanDeLaCorbeille> {
        let corbeille = self.corbeille_montree()?;
        let racines = corbeille.racines.as_deref().unwrap_or_default();
        let volumes = |etat| {
            let siens = racines.iter().filter(|r| r.etat == etat);
            siens.map(|r| r.racine.volume.clone()).collect()
        };
        let (nombre, taille) = self.dans_le_dossier(|tous| {
            let taille = tous.iter().fold(0u64, |t, e| t.saturating_add(e.taille));
            (tous.len(), taille)
        });
        Some(BilanDeLaCorbeille {
            nombre,
            taille,
            en_lecture: corbeille.lit_encore(),
            attendus: volumes(Etat::EnLecture),
            illisibles: volumes(Etat::Illisible),
            inconnus: racines.iter().map(|r| r.sans_fiche).sum(),
        })
    }

    /// Les noms sous lesquels ces éléments jetés arrivent dans un autre programme, dans le même ordre : ceux
    /// d'origine, rendus distincts, ou ceux de leurs contenus s'ils sont impossibles. Aucun, ailleurs qu'à la
    /// corbeille.
    pub fn noms_perdus(&self, chemins: &[PathBuf]) -> Vec<OsString> {
        if !self.montre_la_corbeille() {
            return Vec::new();
        }
        self.dans_le_dossier(|tous| {
            let noms = tous.iter().filter_map(|entree| {
                let origine = &entree.jete.as_ref()?.origine;
                let nom = origine.file_name()?;
                // La fiche dit ce qu'elle veut : un nom que Windows refuserait perdrait le dépôt.
                verifier_nom(&nom.to_string_lossy()).ok()?;
                let sien = (nom.to_os_string(), entree.est_dossier);
                Some((entree.nom.as_os_str(), sien))
            });
            let noms: HashMap<&OsStr, (OsString, bool)> = noms.collect();
            let sien = |c: &PathBuf| {
                let inconnu = || (c.file_name().unwrap_or_default().to_os_string(), false);
                noms.get(c.as_os_str()).cloned().unwrap_or_else(inconnu)
            };
            noms_distincts(&chemins.iter().map(sien).collect::<Vec<_>>())
        })
    }

    /// Les disques qui ont une corbeille, pour ce que l'onglet en sait : un disque muet en a peut-être une.
    #[cfg(test)]
    pub fn racines_de_la_corbeille(&self) -> Vec<Racine> {
        let racines = self.corbeille_montree().and_then(|c| c.racines.as_ref());
        let racines = racines.into_iter().flatten();
        let racines = racines.filter(|r| r.etat != Etat::Absente);
        racines.map(|r| r.racine.clone()).collect()
    }

    /// Ce qui se dit à la place des lignes d'une corbeille sans rien à montrer.
    pub fn message_de_la_corbeille(&self) -> &'static str {
        let illisible = |c: &CorbeilleMontree| {
            let racines = c.racines.iter().flatten();
            c.introuvable || racines.into_iter().any(|r| r.etat == Etat::Illisible)
        };
        match self.corbeille_montree().is_some_and(illisible) {
            true => raccourcis::pour_actualiser("La corbeille ne se lit pas.", "réessayer."),
            false => "La corbeille est vide. Ce que tu supprimes arrive ici, et peut en revenir.",
        }
    }

    /// Ce que [`Panneau::lire`] fait de la corbeille : ses disques se cherchent, et chacun se lit.
    pub(super) fn lire_la_corbeille(&mut self) {
        self.suivi.repartir(self.generation, false);
        self.chargement = None;
        self.chercher_les_corbeilles();
    }

    /// Un disque est apparu, ou parti.
    pub fn volumes_de_la_corbeille_changes(&mut self) {
        if !self.dort() {
            self.chercher_les_corbeilles();
        }
    }

    /// Une recherche des disques à la fois : la suivante attend, et une seule.
    fn chercher_les_corbeilles(&mut self) {
        let retour = self.retour.clone();
        let Some(corbeille) = self.corbeille_montree_mut() else {
            return;
        };
        if corbeille.cherche {
            corbeille.a_rechercher = true;
            return;
        }
        if corbeille.numero == 0 {
            corbeille.numero = nouvelle_generation();
        }
        corbeille.cherche = true;
        let retour = rapporter(corbeille.numero, retour);
        chercher_les_racines(exterieur::avec(Exterieur::corbeille), retour);
    }

    /// Un ouvrier de la corbeille a répondu ; vrai si ce que l'onglet montre a changé.
    pub(super) fn recevoir_de_la_corbeille(&mut self, numero: u64, quoi: DeLaCorbeille) -> bool {
        let sienne = |corbeille: &CorbeilleMontree| corbeille.numero == numero;
        if !self.corbeille_montree().is_some_and(sienne) {
            return false;
        }
        match quoi {
            DeLaCorbeille::Racines(racines) => self.recevoir_les_racines(racines),
            DeLaCorbeille::Lot {
                racine,
                mut entrees,
            } => {
                if self.racine_montree(&racine).is_none() {
                    return false;
                }
                trier(&mut entrees, &self.du_dossier.tri);
                self.ajouter(entrees);
                self.liste_changee();
            }
            DeLaCorbeille::Lue { racine, issue } => self.recevoir_une_racine(&racine, issue),
        }
        if self.reposer() {
            self.liste_changee();
        }
        true
    }

    fn racine_montree(&mut self, dossier: &Path) -> Option<&mut RacineMontree> {
        let racines = self.corbeille_montree_mut()?.racines.as_mut()?;
        racines.iter_mut().find(|r| r.racine.dossier == dossier)
    }

    /// Les disques sont connus : ceux qui sont partis emportent leurs lignes, les nouveaux se lisent, et les
    /// autres se relisent.
    fn recevoir_les_racines(&mut self, racines: Option<Vec<Racine>>) {
        let retour = self.retour.clone();
        let deja_montrees = !self.dans_le_dossier(<[Entree]>::is_empty);
        let Some(corbeille) = self.corbeille_montree_mut() else {
            return;
        };
        corbeille.cherche = false;
        corbeille.introuvable = racines.is_none();
        let encore = std::mem::take(&mut corbeille.a_rechercher);
        let mut avant = corbeille.racines.take().unwrap_or_default();
        let retour = rapporter(corbeille.numero, retour);
        let suivre = |racine: Racine| {
            if let Some(rang) = avant.iter().position(|r| r.racine == racine) {
                let connue = avant.swap_remove(rang);
                if let Some(suivi) = &connue.suivi {
                    suivi.relire();
                    return connue;
                }
            }
            let ouvrier = exterieur::avec(Exterieur::corbeille);
            let suivi = Suivi::lancer(ouvrier, racine.clone(), deja_montrees, retour.clone());
            RacineMontree {
                etat: match suivi {
                    Ok(_) => Etat::EnLecture,
                    Err(_) => Etat::Illisible,
                },
                racine,
                suivi: suivi.ok(),
                sans_fiche: 0,
            }
        };
        let racines: Vec<RacineMontree> = racines
            .unwrap_or_default()
            .into_iter()
            .map(suivre)
            .collect();
        let dossiers: Vec<PathBuf> = racines.iter().map(|r| r.racine.dossier.clone()).collect();
        corbeille.racines = Some(racines);
        self.remplacer_les_jetes(
            |e| dossiers.iter().any(|dossier| est_de(e, dossier)),
            Vec::new(),
        );
        if encore {
            self.chercher_les_corbeilles();
        }
    }

    fn recevoir_une_racine(&mut self, dossier: &Path, issue: Issue) {
        let Some(montree) = self.racine_montree(dossier) else {
            return;
        };
        let lu = match issue {
            Issue::Lue(lu) => {
                montree.etat = Etat::Lue;
                Some(lu)
            }
            Issue::Absente => {
                montree.etat = Etat::Absente;
                None
            }
            Issue::Illisible => {
                montree.etat = Etat::Illisible;
                None
            }
        };
        let orphelins = lu.as_ref().map(|lu| lu.orphelins).unwrap_or_default();
        montree.sans_fiche = orphelins.sans_fiche + orphelins.illisibles;
        // Illisible ou absente, elle ne montre plus rien : ses lignes ne diraient plus ce qui est là.
        let toutes = lu.map_or_else(|| Some(Vec::new()), |lu| lu.toutes);
        if let Some(toutes) = toutes {
            self.remplacer_les_jetes(|e| !est_de(e, dossier), toutes);
        }
    }

    /// La liste garde les éléments que `garder` désigne, et reçoit `arrives` ; ce qu'on y regardait reste en
    /// place, et le choix aussi.
    fn remplacer_les_jetes(&mut self, garder: impl Fn(&Entree) -> bool, mut arrives: Vec<Entree>) {
        let tri = self.du_dossier.tri;
        trier(&mut arrives, &tri);
        let mut entrees: Vec<Entree> =
            self.dans_le_dossier(|tous| tous.iter().filter(|e| garder(e)).cloned().collect());
        fusionner(&mut entrees, arrives, &tri);
        if self.dans_le_dossier(|tous| tous == entrees) {
            return;
        }
        let anciennes = self.composer(Apport::Dossier(entrees));
        let tri = self.tri_montre();
        EnPlace::apres_la_relecture(&anciennes, &mut self.contenu.borrow_mut(), &tri);
        self.liste_changee();
    }
}

/// Le retour des ouvriers de la corbeille numéro `numero`.
fn rapporter(numero: u64, retour: Retour<Lecture>) -> Retour<DeLaCorbeille> {
    Arc::new(move |quoi| retour(Lecture::Corbeille { numero, quoi }))
}

#[cfg(test)]
mod tests;
