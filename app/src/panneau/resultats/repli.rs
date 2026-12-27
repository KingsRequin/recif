//! Les résultats sans Everything : pourquoi il manque, ce que le parcours des sous-dossiers trouve à sa
//! place, et son lancement.
//!
//! Les lots s'ajoutent à ce qui se montre, sans le refaire. À la fin, le parcours remplace tout ce qui était
//! là avant lui : ce qu'il n'a pas retrouvé s'en va, sauf s'il s'est arrêté avant d'avoir tout regardé ; le
//! reste prend les dates et les tailles qu'il a lues.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use recif_core::chemin::CleDeChemin;
use recif_core::entree::Entree;
use recif_core::noms_suivis::{NomsSuivis, Suivi};
use recif_core::requete::Endroit;
use recif_core::tri::{Tri, fusionner, trier};

use super::{Etat, Resultats};
use crate::apercu::horloge;
use crate::exterieur::{self, SiEchec, avis_sans_everything};
use crate::ouvriers::Lecture;
use crate::ouvriers::parcours::{Arret, BilanDuParcours};
use crate::ouvriers::recherche::{Echec, LIMITE, Sans};
use crate::panneau::Panneau;
use crate::panneau::a_plat::attente;

/// Ce qu'on sait d'Everything.
#[derive(Default)]
pub(super) struct Repli {
    /// Pourquoi il n'a pas répondu à la dernière recherche.
    sans: Option<Sans>,
    /// Récif le lance.
    lancement: bool,
    pub(super) parcours: Option<Parcours>,
    /// Comment le dernier parcours a fini.
    bilan: Option<BilanDuParcours>,
    /// Quand le dernier parcours a fini, à l'horloge de l'appli, et combien il a duré.
    dernier: Option<(Duration, Duration)>,
}

/// Un parcours en cours.
#[derive(Default)]
pub(super) struct Parcours {
    /// Son début, à l'horloge de l'appli.
    depuis: Duration,
    /// Ce que les étages montrent déjà.
    montres: HashSet<CleDeChemin>,
    trouves: Vec<Entree>,
}

impl Repli {
    /// Une autre demande part, ou plus aucune : elle dira elle-même ce qu'il en est d'Everything.
    pub(super) fn taire(&mut self) {
        self.parcours = None;
        self.bilan = None;
    }

    /// Everything répond, ou rien ne lui est demandé.
    pub(super) fn oublier(&mut self) {
        self.sans = None;
        self.dernier = None;
    }

    /// Le parcours en cours est fini, ou a échoué.
    pub(super) fn cesser_de_parcourir(&mut self) -> Option<Parcours> {
        let parcours = self.parcours.take()?;
        let fin = horloge::maintenant();
        self.dernier = Some((fin, fin.saturating_sub(parcours.depuis)));
        Some(parcours)
    }

    /// L'heure où le disque se sera reposé du dernier parcours autant qu'il a duré ([`attente`]).
    pub(super) fn repose_a(&self) -> Duration {
        let maintenant = horloge::maintenant();
        self.dernier.map_or(maintenant, |(fin, duree)| {
            maintenant + attente(maintenant.saturating_sub(fin), duree)
        })
    }
}

impl Parcours {
    /// Ce qu'il a trouvé change de nom, ou sort de la portée.
    pub(super) fn suivre(&mut self, suivis: &NomsSuivis<'_>) {
        (self.trouves).retain(|e| suivis.suivre(&e.nom) != Suivi::Sort);
        for entree in &mut self.trouves {
            if let Suivi::Devient(nouveau) = suivis.suivre(&entree.nom) {
                entree.nom = nouveau;
            }
        }
    }
}

impl Resultats {
    /// Pourquoi Everything n'a pas répondu ; `None` s'il l'a fait, ou si rien ne lui est demandé.
    pub fn sans(&self) -> Option<Sans> {
        self.repli.sans.filter(|_| self.demande())
    }

    /// Récif le lance, et l'attend.
    pub fn lancement(&self) -> bool {
        self.repli.lancement
    }

    /// Comment a fini le parcours qui a trouvé ce qui se montre ; `None` si c'est Everything.
    pub fn parcouru(&self) -> Option<BilanDuParcours> {
        self.repli.bilan
    }

    pub(in crate::panneau) fn se_parcourt(&self) -> bool {
        self.repli.parcours.is_some()
    }

    /// Un parcours est en cours, ou va commencer si Everything ne répond toujours pas.
    pub(super) fn parcours_en_route(&self) -> bool {
        !self.partout() && self.etat() == Etat::EnCours && self.repli.sans.is_some()
    }

    /// Everything ne répond pas. « Ici », un parcours commence, et ce qui se montre reste d'ici là ;
    /// « Partout », il n'y a plus rien. Vrai si ce qui se montre change.
    #[must_use = "la liste montrée se recompose"]
    pub(in crate::panneau) fn sans_everything(&mut self, sans: Sans) -> bool {
        self.repli.sans = Some(sans);
        if self.partout() {
            self.echouer(Echec::Everything);
            return self.vider();
        }
        self.repli.parcours = Some(Parcours {
            depuis: horloge::maintenant(),
            ..Parcours::default()
        });
        // Un étage d'Everything a pu arriver avant qu'il ne se taise.
        for etage in &mut self.etages {
            etage.total = None;
        }
        self.noter_ce_qui_se_montre();
        false
    }

    /// Les étages ont changé de noms pendant un parcours.
    pub(super) fn noter_ce_qui_se_montre(&mut self) {
        if let Some(parcours) = &mut self.repli.parcours {
            let entrees = self.etages.iter().flat_map(|etage| &etage.entrees);
            parcours.montres = entrees.map(|e| CleDeChemin::de(&e.nom)).collect();
        }
    }

    /// Un lot du parcours. Rend ce qui ne se montrait pas encore, trié selon `montre`, l'ordre de la liste.
    pub(in crate::panneau) fn recevoir_un_lot(
        &mut self,
        lot: Vec<Entree>,
        montre: &Tri,
    ) -> Vec<Entree> {
        let Some(mut parcours) = self.repli.parcours.take() else {
            return Vec::new();
        };
        let partis = self.fraicheur.disparus();
        let neuf = |e: &&Entree| {
            !partis
                .as_ref()
                .is_some_and(|partis| partis.contient(&e.nom))
                && parcours.montres.insert(CleDeChemin::de(&e.nom))
        };
        let mut neufs: Vec<Entree> = lot.iter().filter(neuf).cloned().collect();
        parcours.trouves.extend(lot);
        self.repli.parcours = Some(parcours);
        trier(&mut neufs, montre);
        for endroit in [Endroit::SousDossiers, Endroit::Technique] {
            let du_lot = neufs.iter().filter(|e| e.endroit == endroit);
            let du_lot: Vec<Entree> = du_lot.cloned().collect();
            if !du_lot.is_empty() {
                let etage = self.etage_mut(endroit);
                etage.total = None;
                fusionner(&mut etage.entrees, du_lot, montre);
            }
        }
        neufs
    }

    /// Ce que les étages montrent, qui correspond encore, et qui n'est pas dans `trouves`.
    fn non_retrouves(&self, trouves: &[Entree]) -> Vec<Entree> {
        let trouves: HashSet<_> = trouves.iter().map(|e| CleDeChemin::de(&e.nom)).collect();
        let montres = self.etages.iter().flat_map(|etage| &etage.entrees);
        montres
            .filter(|e| self.correspond(e) || self.fraicheur.tient(&e.nom))
            .filter(|e| !trouves.contains(&CleDeChemin::de(&e.nom)))
            .cloned()
            .collect()
    }

    /// Le parcours est fini ; arrêté en route, il ne dit rien de ce qu'il n'a pas retrouvé, qui reste tant que
    /// la liste ne passe pas [`LIMITE`], et compte parmi ce qui a été regardé. Vrai si ce qui se montre change.
    #[must_use = "la liste montrée se recompose"]
    pub(in crate::panneau) fn finir_le_parcours(
        &mut self,
        mut bilan: BilanDuParcours,
        tri: &Tri,
    ) -> bool {
        let parcours = self.repli.cesser_de_parcourir().unwrap_or_default();
        let mut gardes = match bilan.arret {
            Some(_) => self.non_retrouves(&parcours.trouves),
            None => Vec::new(),
        };
        gardes.truncate((LIMITE as usize).saturating_sub(parcours.trouves.len()));
        if let Some(Arret::Regardes(regardes)) = &mut bilan.arret {
            *regardes += gardes.len();
        }
        let (mut techniques, mut trouves): (Vec<_>, Vec<_>) =
            (parcours.trouves.into_iter().chain(gardes))
                .partition(|e| e.endroit == Endroit::Technique);
        let mut change = false;
        for (endroit, trouves) in [
            (Endroit::SousDossiers, &mut trouves),
            (Endroit::Technique, &mut techniques),
        ] {
            trier(trouves, tri);
            let total = trouves.len() as u32;
            change |= self.poser(endroit, total, std::mem::take(trouves), tri);
        }
        self.repli.bilan = Some(bilan);
        self.finir() || change
    }
}

impl Panneau {
    /// « Lancer Everything » : la recherche repartira quand il répondra, si elle est encore là. Un échec se
    /// dit par `si_echec`, depuis n'importe quel fil. Rien s'il se lance déjà.
    pub fn lancer_everything(&mut self, si_echec: SiEchec) {
        let retour = self.retour.clone();
        let Some(resultats) = &mut self.resultats else {
            return;
        };
        let arrete = matches!(resultats.sans(), Some(Sans::Arrete { installe: true }));
        if !arrete || std::mem::replace(&mut resultats.repli.lancement, true) {
            return;
        }
        let recherche = resultats.numero();
        // Fermée, la recherche ne vaut plus aucune génération.
        let courante = Arc::clone(&resultats.courante);
        let attendu = move || courante.load(Ordering::Relaxed) != 0;
        let rendre = Arc::new(move |fait: std::io::Result<()>| {
            if let Err(erreur) = &fait {
                si_echec(avis_sans_everything(erreur));
            }
            retour(Lecture::EverythingLance {
                recherche,
                lance: fait.is_ok(),
            });
        });
        exterieur::avec(|e| e.lancer_everything(attendu, rendre));
    }

    /// Everything répond, ou n'a pas répondu à temps : la recherche `recherche` repart, sauf s'il l'a reprise
    /// entre-temps. Vrai si ce que l'onglet montre a changé.
    pub(in crate::panneau) fn everything_est_lance(&mut self, recherche: u64, lance: bool) -> bool {
        let resultats = self.resultats.as_mut();
        let Some(resultats) = resultats.filter(|r| r.numero() == recherche) else {
            return false;
        };
        resultats.repli.lancement = false;
        if lance && resultats.repli.sans.is_some() && resultats.etat() != Etat::AFaire {
            self.insister();
        }
        true
    }
}
