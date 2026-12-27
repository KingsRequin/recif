//! Ce que les disques disent des fiches d'une page : les demandes, une par disque, leurs réponses, et la relance de
//! celles dont le disque se tait.

use std::collections::{BTreeMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use recif_core::chemin::{lettre_du_chemin, rebaser};
use slint::TimerMode;

use super::Connue;
use crate::apercu::horloge;
use crate::contenu::EtatDeFiche;
use crate::exterieur::{self, Relu};
use crate::jeux::Quand;
use crate::ouvriers::{Lecture, nouvelle_generation, volume_de};
use crate::panneau::Panneau;
use crate::panneau::resultats::AVANT_DE_REDEMANDER;

impl Panneau {
    /// Demande au disque ce que sont devenus les éléments que `voulu` désigne ; un onglet caché le fera quand
    /// il se montrera. Ceux dont le disque se tait auront de nouveau toutes leurs tentatives.
    pub(super) fn verifier_les_fiches(&mut self, voulu: impl Fn(&Path, &Connue) -> bool) {
        self.demander_les_fiches(|chemin, connue| {
            let voulue = voulu(chemin, connue);
            if voulue {
                connue.silences = 0;
            }
            voulue
        });
    }

    /// Un appel par disque : chacun a son délai, et répond pour lui seul.
    fn demander_les_fiches(&mut self, voulu: impl Fn(&Path, &mut Connue) -> bool) {
        if self.est_cache() || self.dort() {
            return;
        }
        let Some(page) = self.page_montree_mut() else {
            return;
        };
        let numero = nouvelle_generation();
        let mut par_disque: BTreeMap<OsString, Vec<PathBuf>> = BTreeMap::new();
        for (chemin, connue) in page.a_verifier() {
            if voulu(chemin, connue) {
                connue.demandee = numero;
                connue.en_route = true;
                let du_disque = par_disque.entry(volume_de(chemin)).or_default();
                du_disque.push(chemin.to_path_buf());
            }
        }
        for mut chemins in par_disque.into_values() {
            chemins.sort_unstable();
            let (retour, noms) = (self.retour.clone(), chemins.clone());
            let rendre = Arc::new(move |relus: Vec<Relu>| {
                let noms = noms.iter().map(|chemin| chemin.clone().into_os_string());
                retour(Lecture::Fiches {
                    numero,
                    relus: noms.zip(relus).collect(),
                });
            });
            exterieur::avec(|e| e.relire(chemins, rendre));
        }
    }

    /// Tout se vérifie : la page s'ouvre, sa fenêtre redevient active, ou son onglet se remontre.
    pub(in crate::panneau) fn verifier_la_page(&mut self) {
        self.chercher_les_jeux(Quand::SiVieux);
        self.verifier_les_fiches(|_, _| true);
    }

    /// Une opération de Récif a touché ces chemins : les éléments qui en sont, ou sont dessous, se vérifient.
    pub(in crate::panneau) fn verifier_les_touchees(&mut self, chemins: &[PathBuf]) {
        self.verifier_les_fiches(|fiche, _| {
            (chemins.iter()).any(|touche| rebaser(fiche, touche, Path::new("")).is_some())
        });
    }

    /// Des lecteurs sont apparus, ou partis : les fiches qu'ils portent se vérifient.
    pub fn volumes_des_fiches_changes(
        &mut self,
        present: &impl Fn(char) -> bool,
        apparus: &[char],
    ) {
        self.verifier_les_fiches(|fiche, connue| {
            let lettre = lettre_du_chemin(fiche);
            lettre.is_some_and(|lettre| {
                let absente =
                    matches!(connue.etat, EtatDeFiche::Demande | EtatDeFiche::Introuvable);
                !absente && !present(lettre) || apparus.contains(&lettre)
            })
        });
    }

    /// Un disque a dit ce que sont devenus ses éléments ; vrai si la liste a changé. Absent, un élément
    /// reste ; si son disque se tait, il attend et se redemandera ; si Windows refuse, il le dit.
    pub(in crate::panneau) fn recevoir_les_fiches(
        &mut self,
        numero: u64,
        relus: Vec<(OsString, Relu)>,
    ) -> bool {
        let dort = self.dort();
        let Some(page) = self.page_montree_mut().filter(|_| !dort) else {
            return false;
        };
        let mut muet = false;
        let mut dossiers = Vec::new();
        let mut revenus = HashSet::new();
        for (nom, relu) in relus {
            let vu = page.verifie(&nom);
            let Some((connue, d_une_fiche)) =
                vu.filter(|(connue, _)| connue.en_route && connue.demandee == numero)
            else {
                continue;
            };
            connue.en_route = false;
            if relu != Relu::Illisible {
                revenus.insert(volume_de(Path::new(&nom)));
            }
            match relu {
                Relu::La(entree) => {
                    if d_une_fiche && entree.est_dossier {
                        dossiers.push(PathBuf::from(&nom));
                    } else {
                        connue.oublier_le_projet();
                    }
                    connue.etat = EtatDeFiche::Presente;
                    connue.lue = Some(entree);
                }
                Relu::Absent => {
                    connue.etat = EtatDeFiche::Introuvable;
                    connue.lue = None;
                    connue.oublier_le_projet();
                }
                // Rien ne dit qu'il a changé : ce qu'on en savait reste.
                Relu::Illisible => {
                    connue.etat = EtatDeFiche::EnAttente;
                    connue.silences += 1;
                    muet = true;
                }
                Relu::Refuse => connue.etat = EtatDeFiche::Refusee,
            }
        }
        if muet {
            self.prevoir_une_relance();
        }
        self.regarder_les_projets(dossiers);
        let a_relire = self.disques_revenus(&revenus);
        self.montrer_la_page() || a_relire
    }

    /// Un disque en veille répond après le délai, et sa réponse n'est alors pour personne : ses fiches se
    /// redemanderont d'elles-mêmes, [`TENTATIVES`](super::TENTATIVES) fois au plus. Une seule minuterie court.
    fn prevoir_une_relance(&mut self) {
        if self.est_cache() || self.dort() {
            return;
        }
        let Some(page) = self.page_montree_mut() else {
            return;
        };
        let a_redemander = page.a_verifier().any(|(_, connue)| connue.a_redemander());
        if page.relance.is_some() || !a_redemander {
            return;
        }
        page.relance = Some(horloge::maintenant() + AVANT_DE_REDEMANDER);
        self.armer_la_minuterie(AVANT_DE_REDEMANDER);
    }

    fn armer_la_minuterie(&self, reste: Duration) {
        let retour = self.retour.clone();
        if let Some(page) = self.page_montree() {
            (page.minuterie).start(TimerMode::SingleShot, reste, move || {
                retour(Lecture::RedemanderLesFiches);
            });
        }
    }

    /// La minuterie a sonné : les seules fiches qui attendent leur disque se redemandent, si l'onglet se
    /// montre. Sa liste n'en change pas.
    pub(in crate::panneau) fn redemander_les_fiches(&mut self) {
        let page = self.page_montree_mut();
        let Some((page, heure)) = page.and_then(|page| page.relance.map(|heure| (page, heure)))
        else {
            return;
        };
        let reste = heure.saturating_sub(horloge::maintenant());
        if !reste.is_zero() {
            // Elle compte en millisecondes entières, et peut sonner un peu tôt.
            return self.armer_la_minuterie(reste);
        }
        page.relance = None;
        self.demander_les_fiches(|_, connue| connue.a_redemander());
    }
}
