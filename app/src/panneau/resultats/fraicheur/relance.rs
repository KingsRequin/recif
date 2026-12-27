//! Ce que le panneau fait de ses résultats touchés par une opération : les perdre, les relire, les suivre, et
//! relancer la recherche une fois.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use recif_core::entree::{nom_seul, sous_dossier};
use recif_core::noms_suivis::{Deplacements, depuis};
use recif_sys::surveillance::Changement;
use slint::TimerMode;

use super::super::{Etat, Resultats};
use super::Fraicheur;
use crate::apercu::horloge;
use crate::exterieur::{self, Relu};
use crate::ouvriers::Lecture;
use crate::panneau::Panneau;

/// Ce qu'Everything met au plus, en temps normal, à voir une opération.
const DELAI_DE_RELANCE: Duration = Duration::from_secs(1);

impl Resultats {
    /// Quand la recherche se relancera d'elle-même ; `None` si rien ne l'attend, si elle partira avec
    /// l'onglet, ou si un parcours est en route : sa fin le redemandera.
    fn relance_prevue(&self) -> Option<Duration> {
        let retour = (self.fraicheur.revenue).then(|| self.repli.repose_a());
        let Fraicheur {
            echeance,
            seconde_chance,
            ..
        } = self.fraicheur;
        let prevues = [echeance, seconde_chance, retour];
        let libre = self.etat() != Etat::AFaire && !self.parcours_en_route();
        prevues.into_iter().flatten().min().filter(|_| libre)
    }
}

impl Panneau {
    /// Le nom qu'aurait `chemin` parmi les résultats ; `None` s'il est hors de leur portée.
    fn nom_de_resultat(&self, chemin: &Path) -> Option<OsString> {
        match self.dossier() {
            Some(dossier) => depuis(dossier, chemin).map(PathBuf::into_os_string),
            None => Some(chemin.into()),
        }
    }

    /// Une page, la corbeille et les Récents n'ont pas de résultats à eux : leurs éléments se vérifient à part.
    fn a_des_resultats(&self) -> bool {
        self.resultats().is_some_and(Resultats::actifs)
            && (self.en_partout() || self.dossier_de_l_onglet().is_some())
    }

    fn noms_de_resultats(&self, chemins: &[PathBuf]) -> Vec<OsString> {
        if !self.a_des_resultats() || self.dort() {
            return Vec::new();
        }
        let mut vus = HashSet::new();
        let noms = chemins.iter().filter_map(|c| self.nom_de_resultat(c));
        noms.filter(|nom| vus.insert(nom.clone())).collect()
    }

    /// Ces éléments n'existent plus : les résultats les perdent, avec ce qu'ils contenaient. Vrai si la
    /// liste a changé. Les fiches d'une page restent, et se vérifient.
    pub fn perdre_ces_resultats(&mut self, chemins: &[PathBuf]) -> bool {
        self.verifier_les_touchees(chemins);
        self.verifier_les_recents_touches(chemins);
        let noms = self.noms_de_resultats(chemins);
        let mut change = self.perdre_des_etages(&noms);
        if self.dossier().is_none() {
            return change;
        }
        // Ceux du dossier même partent aussi, sans attendre sa surveillance.
        let directs = noms.iter().filter(|nom| sous_dossier(nom).is_none());
        let directs: HashSet<&OsString> = directs.collect();
        if directs.is_empty() {
            return change;
        }
        let du_dossier: Vec<Changement> = self.dans_le_dossier(|dossier| {
            let partis = dossier.iter().filter(|e| directs.contains(&e.nom));
            partis
                .map(|e| Changement::Supprime(e.nom.clone()))
                .collect()
        });
        if !du_dossier.is_empty() {
            change |= self.changer(du_dossier, HashMap::new());
        }
        change
    }

    fn perdre_des_etages(&mut self, noms: &[OsString]) -> bool {
        let resultats = self.resultats.as_mut().filter(|_| !noms.is_empty());
        let change = resultats.is_some_and(|r| r.perdre(noms));
        if change {
            self.recomposer();
        }
        change
    }

    /// Une opération de Récif vient de changer ces chemins : ceux que la recherche peut montrer se relisent
    /// tout de suite, et elle se relancera.
    pub fn relire_ces_resultats(&mut self, chemins: &[PathBuf]) {
        self.verifier_les_touchees(chemins);
        self.verifier_les_recents_touches(chemins);
        let noms = self.noms_de_resultats(chemins);
        if noms.is_empty() {
            return;
        }
        self.relire_ces_noms(noms);
        if let Some(resultats) = &mut self.resultats {
            let echeance = horloge::maintenant() + DELAI_DE_RELANCE;
            resultats.fraicheur.echeance = Some(echeance);
        }
        self.armer_la_relance();
    }

    fn relire_ces_noms(&self, noms: Vec<OsString>) {
        let Some(resultats) = &self.resultats else {
            return;
        };
        let (recherche, partout) = (resultats.numero(), resultats.partout());
        // Un chemin par nom : les réponses se rangent dans leur ordre.
        let chemins: Option<Vec<_>> = noms.iter().map(|nom| self.chemin_de(nom)).collect();
        let Some(chemins) = chemins else {
            return;
        };
        let retour = self.retour.clone();
        let rendre = Arc::new(move |relus: Vec<Relu>| {
            retour(Lecture::Relus {
                recherche,
                partout,
                relus: noms.iter().cloned().zip(relus).collect(),
            });
        });
        exterieur::avec(|e| e.relire(chemins, rendre));
    }

    /// Ce qu'un étage vient de contredire se relit.
    pub(in crate::panneau) fn relire_les_contredits(&mut self) {
        let resultats = self.resultats.as_mut();
        let noms = resultats.map(|r| std::mem::take(&mut r.fraicheur.a_relire));
        if let Some(noms) = noms.filter(|noms| !noms.is_empty()) {
            self.relire_ces_noms(noms);
        }
    }

    /// Des éléments relus sur le disque pour la recherche `recherche` ; vrai si la liste a changé.
    pub(in crate::panneau) fn recevoir_les_relus(
        &mut self,
        recherche: u64,
        partout: bool,
        relus: Vec<(OsString, Relu)>,
    ) -> bool {
        let la_meme = |r: &Resultats| r.numero() == recherche && r.partout() == partout;
        if !self.resultats.as_ref().is_some_and(la_meme) || self.dort() {
            return false;
        }
        let (mut absents, mut presents, mut illisibles) = (Vec::new(), Vec::new(), Vec::new());
        for (nom, relu) in relus {
            match relu {
                Relu::La(entree) => presents.push((nom, entree)),
                Relu::Absent => absents.push(nom),
                Relu::Illisible | Relu::Refuse => illisibles.push(nom),
            }
        }
        if let Some(resultats) = &mut self.resultats {
            resultats.fraicheur.redemander_plus_tard(illisibles);
        }
        // Ceux du dossier même restent à sa surveillance : l'un d'eux a pu changer de nom, et son choix le suit.
        let mut change = self.perdre_des_etages(&absents);
        let (tri, a_plat) = (self.tri_montre(), self.a_plat());
        let dossier = self.dossier().map(Path::to_path_buf);
        let mis_a_jour = (self.resultats.as_mut())
            .is_some_and(|r| r.mettre_a_jour(presents, dossier.as_deref(), a_plat, &tri));
        if mis_a_jour {
            self.recomposer();
            change = true;
        }
        self.armer_la_relance();
        change
    }

    /// Une seule minuterie court ; une opération de plus ne fait que reculer l'échéance.
    pub(in crate::panneau) fn armer_la_relance(&mut self) {
        let Some(resultats) = &mut self.resultats else {
            return;
        };
        let (recherche, prevue) = (resultats.numero(), resultats.relance_prevue());
        let fraicheur = &mut resultats.fraicheur;
        let plus_tot = |heure: &Duration| fraicheur.armee.is_none_or(|armee| *heure < armee);
        let Some(prevue) = prevue.filter(plus_tot) else {
            return;
        };
        fraicheur.armee = Some(prevue);
        let reste = prevue.saturating_sub(horloge::maintenant());
        let retour = self.retour.clone();
        (fraicheur.minuterie).start(TimerMode::SingleShot, reste, move || {
            retour(Lecture::Relancer { recherche });
        });
    }

    /// La minuterie a sonné : la recherche se relance, sauf si l'échéance a reculé. Vrai si elle repart.
    pub(in crate::panneau) fn a_l_echeance(&mut self, recherche: u64) -> bool {
        let resultats = self.resultats.as_mut();
        let Some(resultats) = resultats.filter(|r| r.numero() == recherche) else {
            return false;
        };
        resultats.fraicheur.armee = None;
        let passee = |heure| heure <= horloge::maintenant();
        if !resultats.relance_prevue().is_some_and(passee) {
            self.armer_la_relance();
            return false;
        }
        self.relancer()
    }

    /// La fenêtre redevient active : ce que Récif ne surveille pas a pu changer. Everything se redemande
    /// aussitôt ; sans lui, un parcours en cours continue, et le suivant laisse le disque se reposer.
    pub fn relancer_au_retour(&mut self) {
        self.verifier_la_page();
        self.verifier_les_recents();
        let dort = self.dort();
        if let Some(resultats) = self.resultats.as_mut().filter(|_| !dort) {
            resultats.fraicheur.revenue = resultats.demande();
            if (resultats.relance_prevue()).is_none_or(|heure| heure > horloge::maintenant()) {
                return self.armer_la_relance();
            }
        }
        self.relancer();
    }

    /// Demande à nouveau la même recherche ; ce qui se montre reste jusqu'à la réponse. Vrai s'il y en a
    /// une.
    pub fn relancer(&mut self) -> bool {
        let demande = self.resultats().is_some_and(Resultats::demande) && !self.dort();
        if demande {
            self.demander();
        }
        demande
    }

    /// Récif a déplacé ou renommé des éléments : ceux des étages, et ce qu'ils contiennent, prennent leur
    /// nouveau chemin, avec le choix et le renommage en cours. Hors de la portée, ils s'en vont. À faire
    /// avant que le dossier montré ne suive. Vrai si la liste a changé.
    pub fn suivre_parmi_les_resultats(&mut self, deplacements: &Deplacements) -> bool {
        if !self.a_des_resultats() {
            return false;
        }
        let tri = self.tri_montre();
        let dossier = self.dossier().map(Path::to_path_buf);
        let Some(resultats) = &mut self.resultats else {
            return false;
        };
        let (renommes, sortis) = resultats.suivre(deplacements, dossier.as_deref(), &tri);
        if renommes.is_empty() && !sortis {
            return false;
        }
        for nom in &mut self.a_choisir {
            if let Some(nouveau) = renommes.get(nom) {
                nom.clone_from(nouveau);
            }
        }
        if let Some(renommage) = &mut self.renommage {
            renommage.suivre(&renommes);
        }
        (self.contenu.borrow_mut()).refaire_en_renommant(|entrees, suivre| {
            for entree in entrees {
                if let Some(nouveau) = renommes.get(&entree.nom) {
                    suivre(&entree.nom, nouveau);
                    entree.nom.clone_from(nouveau);
                }
            }
        });
        self.recomposer();
        true
    }

    /// Le renommage validé de `nom` en `nouveau` : son élément restera montré.
    pub(in crate::panneau) fn annoncer_le_renommage(&mut self, nom: &OsStr, nouveau: &OsStr) {
        if let Some(resultats) = self.resultats.as_mut().filter(|r| r.actifs()) {
            debug_assert!(nom_seul(nouveau) == nouveau);
            let chemin = Path::new(nom).with_file_name(nouveau);
            resultats.attendre_le_renommage(nom, chemin.into());
        }
    }
}
