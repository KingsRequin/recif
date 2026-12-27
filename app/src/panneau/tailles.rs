//! La taille des sous-dossiers du dossier montré, que dit Everything. Elle se demande à la fin d'une lecture,
//! après une opération de Récif et au retour de la fenêtre ; elle arrive d'un bloc, longtemps après la liste.
//! [`TaillesDuDossier::connues`] en garde le compte : les entrées qu'une relecture ou une salve apporte, lues
//! sur le disque, n'ont pas la leur, et la reprennent là. Un onglet caché ou endormi ne demande rien.

use std::cell::Cell;
use std::collections::HashMap;
use std::ffi::OsString;
use std::mem;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use recif_core::entree::Entree;
use recif_core::tri::{Colonne, trier};
use recif_sys::surveillance::Changement;
use slint::{Timer, TimerMode};

use super::Panneau;
use super::en_place::EnPlace;
use crate::apercu::horloge;
use crate::exterieur;
use crate::ouvriers::recherche::{DemandeTailles, Tailles};
use crate::ouvriers::{Lecture, nouvelle_generation};

/// Ce qu'Everything met au plus, en temps normal, à voir une opération.
const APRES_UNE_OPERATION: Duration = Duration::from_secs(1);
/// Des tailles plus jeunes ne se redemandent ni au retour de la fenêtre, ni à une relecture que personne n'a
/// demandée.
const FRAICHES: Duration = Duration::from_secs(10);

thread_local! {
    /// Quand la dernière opération de Récif a fini. Commune à tous les panneaux : celui qui change de dossier,
    /// se réveille ou naît dans la seconde ne l'a pas vue finir.
    static DERNIERE_OPERATION: Cell<Option<Duration>> = const { Cell::new(None) };
}

/// Une opération de Récif vient de finir ([`Panneau::mesurer_apres_une_operation`] ensuite).
pub fn noter_une_operation() {
    DERNIERE_OPERATION.set(Some(horloge::maintenant()));
}

/// Quand Everything aura vu la dernière opération ; `None` s'il a déjà pu la voir.
fn heure_de_la_voir() -> Option<Duration> {
    let maintenant = horloge::maintenant();
    let heure = DERNIERE_OPERATION.get()? + APRES_UNE_OPERATION;
    (heure > maintenant).then_some(heure)
}

/// Ce qu'un panneau sait des tailles de ses sous-dossiers.
pub(super) struct TaillesDuDossier {
    /// Celle de chaque sous-dossier du dossier montré, jamais 0.
    connues: HashMap<OsString, u64>,
    /// Le numéro du panneau chez l'ouvrier.
    numero: u64,
    /// La demande dont la réponse est attendue ; 0 sans elle. L'ouvrier la lit.
    courante: Arc<AtomicU64>,
    /// Les noms changés ou partis depuis cette demande : sa réponse peut les ignorer.
    depuis: Vec<(OsString, Option<OsString>)>,
    /// L'heure de la dernière demande ; `None` : la prochaine lecture n'attend pas.
    derniere: Option<Duration>,
    /// Quand elles se redemanderont, à l'horloge de l'appli.
    echeance: Option<Duration>,
    /// L'heure où la minuterie sonnera.
    armee: Option<Duration>,
    minuterie: Timer,
    /// Une demande est venue pendant que l'onglet était caché.
    a_faire: bool,
    /// Les demandes passent outre un silence récent d'Everything, jusqu'à une réponse : celle qui insistait a
    /// pu être remplacée avant la sienne.
    insister: bool,
}

impl Default for TaillesDuDossier {
    fn default() -> Self {
        Self {
            connues: HashMap::new(),
            numero: nouvelle_generation(),
            courante: Arc::default(),
            depuis: Vec::new(),
            derniere: None,
            echeance: None,
            armee: None,
            minuterie: Timer::default(),
            a_faire: false,
            insister: false,
        }
    }
}

impl Drop for TaillesDuDossier {
    fn drop(&mut self) {
        self.taire();
    }
}

impl TaillesDuDossier {
    /// Un autre dossier, ou plus aucun : rien n'en est connu, attendu ni prévu.
    pub(super) fn oublier(&mut self) {
        self.connues.clear();
        self.suspendre();
    }

    /// Plus rien n'est attendu ni prévu ; ce qui est connu reste.
    pub(super) fn suspendre(&mut self) {
        self.taire();
        self.derniere = None;
        self.echeance = None;
        self.a_faire = false;
    }

    /// La prochaine lecture finie les redemandera aussitôt.
    pub(super) fn perimer(&mut self) {
        self.derniere = None;
    }

    /// F5 : de même, et Everything est interrogé même s'il se taisait.
    pub(super) fn insister(&mut self) {
        self.perimer();
        self.insister = true;
    }

    fn taire(&mut self) {
        self.courante.store(0, Ordering::Relaxed);
        self.depuis.clear();
    }

    fn attendues(&self) -> bool {
        self.courante.load(Ordering::Relaxed) != 0
    }

    /// Donne leur taille aux sous-dossiers que contient directement le dossier montré ; `change` reçoit le
    /// rang de chacune qui change.
    fn completer(&self, entrees: &mut [Entree], mut change: impl FnMut(usize)) {
        for (rang, entree) in entrees.iter_mut().enumerate() {
            // Le nom d'un résultat de la recherche est un chemin : il a déjà la sienne.
            if !entree.est_dossier || entree.sous_dossier().is_some() {
                continue;
            }
            let taille = self.connues.get(&entree.nom).copied().unwrap_or_default();
            if entree.taille != taille {
                entree.taille = taille;
                change(rang);
            }
        }
    }

    /// Un changement du dossier : la taille suit un renommage, et part avec ce qui part.
    fn suivre(&mut self, changement: &Changement) {
        let (ancien, nouveau) = match changement {
            Changement::Renomme { ancien, nouveau } => (ancien, Some(nouveau)),
            Changement::Supprime(nom) => (nom, None),
            _ => return,
        };
        let taille = self.connues.remove(ancien);
        if let Some(nouveau) = nouveau {
            // Ce qu'il remplace portait déjà ce nom.
            self.connues.remove(nouveau);
            self.connues
                .extend(taille.map(|taille| (nouveau.clone(), taille)));
        }
        if self.attendues() {
            self.depuis.push((ancien.clone(), nouveau.cloned()));
        }
    }

    /// Retient une réponse ; faux si elle n'est pas attendue ou n'apprend rien. Un dossier qu'elle ne nomme
    /// pas garde sa taille ; un dossier de 0 octet n'en a plus.
    fn retenir(&mut self, reponse: Tailles) -> bool {
        if !self.attendues() || reponse.generation != self.courante.load(Ordering::Relaxed) {
            return false;
        }
        self.insister = false;
        let mut tailles = reponse.tailles;
        for (ancien, nouveau) in mem::take(&mut self.depuis) {
            // Everything a pu voir le nouveau nom avant de répondre.
            if let (Some(taille), Some(nouveau)) = (tailles.remove(&ancien), nouveau) {
                tailles.entry(nouveau).or_insert(taille);
            }
        }
        self.taire();
        let mut change = false;
        for (nom, taille) in tailles {
            change |= match taille {
                0 => self.connues.remove(&nom).is_some(),
                _ => self.connues.insert(nom, taille) != Some(taille),
            };
        }
        change
    }
}

impl Panneau {
    /// Des entrées lues sur le disque, triées selon le tri du dossier : leurs dossiers reprennent la taille
    /// déjà connue.
    pub(super) fn completer_les_tailles(&self, entrees: &mut [Entree]) {
        let mut change = false;
        self.tailles.completer(entrees, |_| change = true);
        if change && self.du_dossier.tri.colonne == Colonne::Taille {
            trier(entrees, &self.du_dossier.tri);
        }
    }

    /// Le dossier montré a changé ainsi.
    pub(super) fn tailles_renommees(&mut self, changements: &[Changement]) {
        for changement in changements {
            self.tailles.suivre(changement);
        }
    }

    /// Vrai tant que des tailles demandées ne sont pas arrivées.
    pub fn mesure_encore(&self) -> bool {
        self.tailles.attendues()
    }

    /// Demande la taille des sous-dossiers, à la place de la demande d'avant. Une opération qu'Everything n'a
    /// peut-être pas encore vue les fera redemander à son heure.
    fn demander_les_tailles(&mut self) {
        // Seul un dossier en montre.
        let Some(dossier) = self.dossier_de_l_onglet().map(Path::to_path_buf) else {
            return;
        };
        self.tailles.echeance = heure_de_la_voir();
        self.armer_les_tailles();
        if self.est_cache() {
            self.tailles.a_faire = true;
            return;
        }
        if self.chargement.is_some() {
            // Sa fin les demandera.
            return self.tailles.perimer();
        }
        let illisible = self.erreur.is_some() || self.sans_reponse();
        if self.dort() || self.a_plat() || illisible || self.generation == 0 {
            return;
        }
        let generation = nouvelle_generation();
        self.tailles.taire();
        self.tailles.courante.store(generation, Ordering::Relaxed);
        self.tailles.derniere = Some(horloge::maintenant());
        let demande = DemandeTailles {
            numero: self.tailles.numero,
            generation,
            courante: Arc::clone(&self.tailles.courante),
            dossier,
            insister: self.tailles.insister,
        };
        let retour = self.retour.clone();
        exterieur::avec(|e| e.mesurer(demande, move |tailles| retour(Lecture::Tailles(tailles))));
    }

    /// Le dossier vient d'être lu. Une relecture que personne n'a demandée attend que les dernières tailles
    /// ne soient plus fraîches : un dossier où tout bouge se relit sans arrêt.
    pub(super) fn mesurer_apres_la_lecture(&mut self) {
        let fraiches = self.tailles.derniere.map(|derniere| derniere + FRAICHES);
        match fraiches.filter(|&fin| fin > horloge::maintenant()) {
            Some(fin) => {
                self.tailles.echeance.get_or_insert(fin);
                self.armer_les_tailles();
            }
            None => self.demander_les_tailles(),
        }
    }

    /// Une opération de Récif, déjà notée, vient de finir : des tailles ont pu changer, même loin sous le
    /// dossier montré.
    pub fn mesurer_apres_une_operation(&mut self) {
        if !self.dort() && self.dossier_de_l_onglet().is_some() {
            self.tailles.echeance = Some(heure_de_la_voir().unwrap_or_else(horloge::maintenant));
            self.armer_les_tailles();
        }
    }

    /// Everything, que Récif a lancé, répond.
    pub fn mesurer_everything_lance(&mut self) {
        self.tailles.insister();
        self.demander_les_tailles();
    }

    /// La fenêtre redevient active : un autre programme a pu les changer.
    pub fn mesurer_au_retour(&mut self) {
        let fraiches = (self.tailles.derniere)
            .is_some_and(|derniere| horloge::maintenant() <= derniere + FRAICHES);
        if !fraiches {
            self.demander_les_tailles();
        }
    }

    /// L'onglet se montre, ou se cache derrière un autre.
    pub(super) fn montrer_les_tailles(&mut self, montre: bool) {
        if !montre {
            self.tailles.a_faire |= self.tailles.attendues();
            self.tailles.taire();
        } else if mem::take(&mut self.tailles.a_faire) {
            self.demander_les_tailles();
        }
    }

    /// Une seule minuterie court ; une opération de plus ne fait que reculer l'échéance.
    fn armer_les_tailles(&mut self) {
        let tailles = &mut self.tailles;
        let plus_tot = |heure: &Duration| tailles.armee.is_none_or(|armee| *heure < armee);
        let Some(echeance) = tailles.echeance.filter(plus_tot) else {
            return;
        };
        tailles.armee = Some(echeance);
        let reste = echeance.saturating_sub(horloge::maintenant());
        let (retour, panneau) = (self.retour.clone(), tailles.numero);
        (tailles.minuterie).start(TimerMode::SingleShot, reste, move || {
            retour(Lecture::MesurerLesDossiers { panneau });
        });
    }

    /// La minuterie du panneau `numero` a sonné.
    pub(super) fn a_l_heure_des_tailles(&mut self, numero: u64) {
        if numero != self.tailles.numero {
            return;
        }
        self.tailles.armee = None;
        match self.tailles.echeance {
            Some(echeance) if echeance <= horloge::maintenant() => self.demander_les_tailles(),
            _ => self.armer_les_tailles(),
        }
    }

    /// Des tailles arrivent, et se posent d'un bloc : en un parcours, et un tri si la liste est rangée par
    /// elles. Ni le choix, ni ce qu'on regarde ne bouge. Vrai si la liste montrée a changé.
    pub(super) fn recevoir_les_tailles(&mut self, reponse: Tailles) -> bool {
        if !self.tailles.retenir(reponse) {
            return false;
        }
        if let Some(mut tout) = self.tout.take() {
            self.completer_les_tailles(&mut tout);
            self.tout = Some(tout);
        }
        if self.en_partout() {
            return false;
        }
        let montre = self.tri_montre();
        let change = {
            let mut contenu = self.contenu.borrow_mut();
            let par_taille = montre.colonne == Colonne::Taille;
            let en_place = par_taille
                .then(|| EnPlace::au_rangement(&contenu, &montre))
                .flatten();
            let tri = par_taille.then_some(&montre);
            let completer = |entrees: &mut [Entree], change: &mut dyn FnMut(usize)| {
                self.tailles.completer(entrees, change);
            };
            let change = contenu.changer_sur_place(completer, tri);
            if let Some(en_place) = en_place.filter(|_| change) {
                en_place.reposer(&mut contenu, &montre);
            }
            change
        };
        if change {
            self.liste_changee();
        }
        change
    }

    #[cfg(test)]
    pub(super) fn numero_des_tailles(&self) -> u64 {
        self.tailles.numero
    }
}
