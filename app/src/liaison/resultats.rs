//! Agir sur les résultats d'une recherche : Everything a pu en rendre qui n'existent plus. Un geste qui passe
//! par le chantier les fait relire là-bas (`actions::chantier::relecture`) ; les autres, ici. Les absents
//! quittent les listes de toutes les fenêtres, et la barre d'état le dit.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use recif_core::citation::citer;
use recif_core::format::{accorder, elements};
use recif_core::noms::NOM_PRIS;
use recif_sys::operations::Demande;

use super::{Liaison, Regard, a_chaque_fenetre, agir};
use crate::actions::chantier::{APoser, agir_au_chantier, avis_des_disparus};
use crate::exterieur::{self, Relu};
use crate::incidents::sur_la_boucle;
use crate::noms_jetes;

/// Ce qu'un geste retrouve de ses cibles.
pub(super) struct Relecture {
    /// Celles qui sont là, ou dont rien ne dit qu'elles n'y sont plus.
    pub restants: Vec<PathBuf>,
    /// Combien d'entre elles n'ont pas pu être relues.
    pub illisibles: usize,
    /// L'onglet, son dossier et son choix sont ceux du geste, sans les absentes.
    pub a_l_identique: bool,
}

/// « 1 élément n'a pas pu être vérifié : rien n'a été supprimé. »
pub(super) fn avis_du_doute(illisibles: usize) -> String {
    let verifie = accorder(
        illisibles as u64,
        "n'a pas pu être vérifié",
        "n'ont pas pu être vérifiés",
    );
    format!(
        "{} {verifie} : rien n'a été supprimé.",
        elements(illisibles)
    )
}

/// Ces éléments n'existent plus : aucun résultat ne les montre encore.
pub(super) fn perdre_partout(chemins: Vec<PathBuf>) {
    a_chaque_fenetre(move |liaison| liaison.perdre(&chemins));
}

/// Relit `chemins` hors du fil de l'interface, puis y fait `apres` avec ce que chacun est devenu.
pub(super) fn relire(chemins: Vec<PathBuf>, apres: impl FnOnce(Vec<Relu>) + Send + 'static) {
    let apres = Mutex::new(Some(apres));
    let retour = Arc::new(move |relus: Vec<Relu>| {
        let apres = apres.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(apres) = apres {
            sur_la_boucle(|| "la suite d'une relecture", move || apres(relus));
        }
    });
    exterieur::avec(|e| e.relire(chemins, retour));
}

impl Liaison {
    /// Vrai si la liste montre ce qu'une recherche a rendu : ses éléments se relisent avant d'agir.
    pub(super) fn parmi_des_resultats(&self) -> bool {
        let resultats = self.nav.panneau().resultats();
        resultats.is_some_and(|r| r.actifs())
    }

    /// Relit `chemins` sur un ouvrier s'ils viennent d'une recherche, puis fait `suite` avec ceux qui
    /// restent, dans cette fenêtre. Sinon, `suite` se fait aussitôt, avec tous.
    pub(super) fn relire_puis(
        &mut self,
        chemins: Vec<PathBuf>,
        suite: impl FnOnce(&mut Liaison, Relecture) + Send + 'static,
    ) {
        if chemins.is_empty() || !self.parmi_des_resultats() {
            let relecture = Relecture {
                restants: chemins,
                illisibles: 0,
                a_l_identique: true,
            };
            return suite(self, relecture);
        }
        let numero = self.numero;
        let regard = Regard::de(&self.nav);
        let apres = {
            let chemins = chemins.clone();
            move |relus: Vec<Relu>| {
                let paires = chemins.into_iter().zip(relus);
                let (absents, restants): (Vec<_>, Vec<_>) =
                    paires.partition(|(_, relu)| *relu == Relu::Absent);
                let chemins = |paires: Vec<(PathBuf, Relu)>| -> Vec<PathBuf> {
                    paires.into_iter().map(|(chemin, _)| chemin).collect()
                };
                let lus = (restants.iter()).filter(|(_, relu)| matches!(relu, Relu::La(_)));
                let illisibles = restants.len() - lus.count();
                let (absents, restants) = (chemins(absents), chemins(restants));
                let partout = absents.clone();
                agir(numero, move |liaison| {
                    let relecture = Relecture {
                        restants,
                        illisibles,
                        a_l_identique: regard.tient(&liaison.nav),
                    };
                    liaison.perdre(&absents);
                    if let Some(avis) = avis_des_disparus(absents.len()) {
                        liaison.dire(avis);
                    }
                    // Ce que la suite dit passe après : c'est ce que le geste a donné.
                    suite(liaison, relecture);
                });
                if !partout.is_empty() {
                    perdre_partout(partout);
                }
            }
        };
        relire(chemins, apres);
    }

    /// [`Self::relire_puis`], pour les éléments choisis : `suite` reçoit ceux qui restent, et vrai pour un
    /// dossier.
    pub(super) fn relire_les_choisis_puis(
        &mut self,
        suite: impl FnOnce(&mut Liaison, Vec<(PathBuf, bool)>) + Send + 'static,
    ) {
        let mut choisis = self.choisis();
        let chemins = choisis.iter().map(|(chemin, _)| chemin.clone()).collect();
        self.relire_puis(chemins, move |liaison, relecture| {
            // Dans le même ordre : seuls les absents manquent.
            let mut restants = relecture.restants.iter().peekable();
            choisis.retain(|(chemin, _)| restants.next_if(|reste| *reste == chemin).is_some());
            suite(liaison, choisis);
        });
    }

    /// Lance `demande` sur des résultats.
    pub(super) fn agir_sur_des_resultats(&self, demande: Demande) {
        let origine = self.origine();
        agir_au_chantier(move |c| c.agir_sur_des_resultats(origine, demande));
    }

    /// Copie ou coupe `chemins`.
    pub(super) fn poser(&self, chemins: Vec<PathBuf>, coupes: bool) {
        let (origine, resultats) = (self.origine(), self.parmi_des_resultats());
        let noms = self.nav.panneau().noms_perdus(&chemins);
        noms_jetes::retenir(&chemins, &noms);
        agir_au_chantier(move |c| match (resultats, coupes) {
            (true, _) => c.poser_des_resultats(origine, chemins, coupes),
            (false, true) => c.couper(origine, APoser { chemins, noms }),
            (false, false) => c.copier(origine, APoser { chemins, noms }),
        });
    }

    fn perdre(&mut self, chemins: &[PathBuf]) {
        if self.nav.perdre_ces_resultats(chemins) {
            self.montrer_les_panneaux();
        }
    }

    /// Le nom validé pour le résultat `chemin` est pris dans son dossier : son champ se rouvre avec ce
    /// nom et sa bulle, si l'utilisateur en est encore là. Sinon, la barre d'état le dit.
    pub(super) fn reprendre_un_nom(&mut self, chemin: &Path, nom: &OsStr) {
        let panneau = self.nav.panneau();
        // Sur une page, le champ est celui du nom affiché, pas du vrai.
        let la = panneau.renommage().is_none()
            && !panneau.montre_une_page()
            && self.chemins_choisis() == [chemin];
        let ui = self.ui.upgrade();
        let libre = |ui: &recif_ui::FenetrePrincipale| !ui.get_focus_ailleurs();
        match ui.filter(|ui| la && self.boite.is_none() && libre(ui)) {
            Some(ui) => {
                self.commencer_renommage();
                ui.set_texte_edite(nom.to_string_lossy().as_ref().into());
                ui.set_erreur_nom(NOM_PRIS.into());
            }
            None => {
                let ancien = chemin.file_name().unwrap_or_default().to_string_lossy();
                self.dire(format!(
                    "{} n'a pas été renommé : {} est déjà pris.",
                    citer(&ancien),
                    citer(&nom.to_string_lossy())
                ));
            }
        }
    }
}
