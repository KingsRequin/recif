//! Les réglages (R2801) : un seul exemplaire pour toutes les fenêtres, sur le fil de l'interface. Lus au lancement
//! dans `reglages.toml`, que l'utilisateur modifie aussi à la main : un changement ne s'y écrit pas en réécrivant ce
//! qu'on en sait, mais en le rejouant sur le fichier relu ([`ecriture`], R2802). Tant qu'il n'y est pas, il est en
//! attente, et vaut quand même. Sans [`charger`] (un essai, le rendu hors écran), rien ne se lit ni ne s'écrit.

pub mod cibles;
mod ecriture;

use std::cell::RefCell;
use std::collections::HashMap;
use std::io;
use std::mem;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use recif_core::noms_suivis::{Deplacements, sans_les_remplaces};
use recif_core::reglages::fichier::{self, Constat};
use recif_core::reglages::origine::retenir_les_dossiers;
use recif_core::reglages::{Changement, GesteDeFavori, Reglages};
use recif_sys::dossiers::de_l_utilisateur;

use crate::ecrivain::Ecrivain;
use crate::ecrivain::attente::Attente;
use crate::incidents::{signaler, sur_la_boucle};
use crate::journal;
use crate::ouvriers;
use crate::vie::{dire_des_que_possible, relais};
use ecriture::{File, Issue, Ouvrier, lire_borne};

/// Autant de dossiers renommés gardés au plus : un fichier que Windows refuse pour de bon ne remplit pas la mémoire.
const PLAFOND: usize = 50_000;
/// Un dossier renommé qu'aucun réglage connu ne nomme attend les suivants : un seul coup d'œil au fichier pour tous.
const REPIT: Duration = Duration::from_secs(2);

/// Ce qui a changé : de quoi ne remontrer que cela.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Quoi {
    pub theme: bool,
    pub depart: bool,
    pub vue: bool,
    pub caches: bool,
    pub favoris: bool,
    /// Leur rôle ou leur couleur.
    pub disques: bool,
    pub hotes: bool,
    pub raccourcis: bool,
    /// Ce que vaut le fichier ([`constat`]), ou qu'il refuse ce qu'on y écrit ([`en_panne`]).
    pub fichier: bool,
}

impl Quoi {
    fn entre(a: &Reglages, b: &Reglages) -> Self {
        Self {
            theme: a.theme != b.theme,
            depart: a.dossier_demarrage != b.dossier_demarrage,
            vue: a.vue_par_defaut != b.vue_par_defaut,
            caches: a.voir_caches != b.voir_caches,
            favoris: a.favoris != b.favoris,
            disques: a.roles_disques != b.roles_disques || a.couleurs_disques != b.couleurs_disques,
            hotes: a.hotes_caches != b.hotes_caches,
            raccourcis: a.raccourcis != b.raccourcis,
            fichier: false,
        }
    }

    /// Prévient les fenêtres, si quelque chose a changé. Jamais pendant un emprunt.
    fn dire(self) {
        if self != Self::default() {
            #[cfg(test)]
            DITS.set(DITS.get() + 1);
            relais::reglages_changes(self);
        }
    }
}

/// Un changement que le fichier n'a pas encore.
struct EnAttente {
    /// Ils se suivent dans l'ordre des gestes.
    numero: u64,
    changement: Changement,
    /// Sa clé est écrite d'une façon qui ne se change pas sans perte : il attend qu'on la corrige à la main, qui a alors
    /// le dernier mot (R2842).
    refuse: bool,
}

struct Tenus {
    reglages: Reglages,
    constat: Constat,
    /// Les touches que le fichier donne et que les raccourcis refusent, par leur clé (R2848).
    raccourcis_faux: Vec<String>,
    chemin: Option<PathBuf>,
    en_attente: Vec<EnAttente>,
    /// Le numéro du dernier changement, et celui du dernier que le fichier a.
    dernier: u64,
    ecrits: u64,
    /// L'empreinte du fichier mal écrit qu'on a demandé de remplacer : la demande ne vaut plus dès qu'il change (R2804).
    neuf: Option<u64>,
    /// Combien de fois il a été relu.
    reprises: u64,
    /// Cette instance l'écrit.
    ecrit: bool,
    en_panne: bool,
    /// Un avis l'a déjà dit : le suivant attend que tout soit écrit.
    averti: bool,
    /// Le [`PLAFOND`] est atteint : le journal l'a dit.
    plein: bool,
    /// Des dossiers renommés partiront dans [`REPIT`].
    differe: bool,
    /// Combien de réglages changés le fichier n'avait pas, au dernier essai de l'écrivain.
    manquent: Arc<AtomicUsize>,
    ecrivain: Ecrivain<File>,
    /// Le fichier ne s'est pas laissé lire au lancement.
    attente: Option<Attente<Lus, ()>>,
}

type Lus = (Reglages, Constat);

thread_local! {
    static TENUS: RefCell<Tenus> = RefCell::new(Tenus::d_origine());
}

#[cfg(test)]
thread_local! {
    /// Combien de fois les fenêtres ont eu à suivre un changement (essais).
    pub static DITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Les avis donnés aux fenêtres, et combien de changements le dernier arrêt a perdus (essais).
    static AVERTIS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static PERDUS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Tenus {
    fn d_origine() -> Self {
        Self {
            reglages: Reglages::default(),
            constat: Constat::Absent,
            raccourcis_faux: Vec::new(),
            chemin: None,
            en_attente: Vec::new(),
            dernier: 0,
            ecrits: 0,
            neuf: None,
            reprises: 0,
            ecrit: false,
            en_panne: false,
            averti: false,
            plein: false,
            differe: false,
            manquent: Arc::default(),
            ecrivain: Ecrivain::aucun(),
            attente: None,
        }
    }

    /// Ce que `f` change, et si l'avis de panne vient ou part avec.
    fn suivi(&mut self, f: impl FnOnce(&mut Self) -> Quoi) -> Quoi {
        let avant = self.montre_une_panne();
        let quoi = f(self);
        Quoi {
            fichier: quoi.fichier || self.montre_une_panne() != avant,
            ..quoi
        }
    }

    fn montre_une_panne(&self) -> bool {
        self.en_panne || self.en_attente.iter().any(|a| a.refuse)
    }

    fn changer(&mut self, changements: impl IntoIterator<Item = Changement>) -> Quoi {
        let avant = self.reglages.clone();
        for changement in changements {
            self.faire(changement);
        }
        Quoi::entre(&avant, &self.reglages)
    }

    fn faire(&mut self, changement: Changement) {
        let bouge = changement.appliquer(&mut self.reglages);
        // Le fichier peut avoir, écrit à la main, ce qu'on n'a pas encore lu : cela aussi suit son dossier.
        let suit = self.ecrit && dossiers_suivis(&changement) > 0;
        let a_corriger = match &self.constat {
            Constat::Fausses(cles) => changement.vise_une_de(cles),
            // On ne sait pas ce qu'il a : ce qui semble ne rien changer peut l'y changer.
            Constat::Illisible => true,
            _ => false,
        };
        let attendent = &self.en_attente[..];
        let refait = |rang: usize| attendent[rang].refuse && remplace(attendent, rang, &changement);
        let voulu = bouge || !suit;
        if bouge || a_corriger || suit || (0..attendent.len()).any(refait) {
            if voulu {
                journal::info(format_args!("Réglage « {} » changé", changement.cle()));
            }
            self.mettre_en_attente(changement);
            match voulu {
                true => self.envoyer(),
                false => self.envoyer_bientot(),
            }
        }
    }

    /// Un geste plus récent remplace ceux qui attendaient sur la même clé (R2842).
    fn mettre_en_attente(&mut self, mut changement: Changement) {
        self.garder(|attendent, rang| !remplace(attendent, rang, &changement));
        let suivis = |a: &EnAttente| dossiers_suivis(&a.changement);
        let attendent: usize = self.en_attente.iter().map(suivis).sum();
        if let Changement::Favoris(
            GesteDeFavori::Suivre(paires) | GesteDeFavori::SuivreDeVue(paires),
        ) = &mut changement
            && attendent + paires.len() > PLAFOND
        {
            ne_garder_que_les_tetes(paires);
            // Seule, même énorme, une opération se suit : ses noms étaient déjà en mémoire.
            if attendent > 0 && attendent + paires.len() > PLAFOND {
                if !mem::replace(&mut self.plein, true) {
                    journal::avertissement(
                        "Trop de dossiers renommés attendent le fichier des réglages",
                    );
                }
                return;
            }
        }
        self.dernier += 1;
        self.en_attente.push(EnAttente {
            numero: self.dernier,
            changement,
            refuse: false,
        });
    }

    /// Oublie ceux qui attendent et que `garde` refuse, par leur rang.
    fn garder(&mut self, garde: impl Fn(&[EnAttente], usize) -> bool) {
        let rangs = 0..self.en_attente.len();
        let gardes: Vec<_> = rangs.map(|rang| garde(&self.en_attente, rang)).collect();
        let mut gardes = gardes.into_iter();
        self.en_attente.retain(|_| gardes.next().unwrap_or(true));
    }

    /// Au dernier regard, le fichier ne se réécrivait pas (R2804). Il a pu être corrigé depuis : l'écrivain, qui le relit,
    /// en juge seul (R2951).
    fn ne_s_ecrit_pas(&self) -> bool {
        matches!(self.constat, Constat::Abime { .. } | Constat::PlusRecent)
    }

    /// Fait écrire ce qui attend, encore si le fichier l'avait refusé. L'écrivain apprend aussi que plus rien n'attend : sa
    /// panne est finie.
    fn envoyer(&mut self) {
        self.differe = false;
        self.ecrivain.ecrire(&self.file());
    }

    fn envoyer_bientot(&mut self) {
        if !mem::replace(&mut self.differe, true) {
            slint::Timer::single_shot(REPIT, || {
                TENUS.with_borrow_mut(|tenus| {
                    if tenus.differe {
                        tenus.envoyer();
                    }
                });
            });
        }
    }

    /// Fait écrire ce qui attend avant un arrêt, sur le fichier tel qu'il est maintenant.
    fn envoyer_avant_l_arret(&mut self) {
        if self.ne_s_ecrit_pas() && !self.en_attente.is_empty() {
            self.reprises += 1;
        }
        self.envoyer();
    }

    /// Ce qu'une fenêtre doit dire de ce qui ne s'écrit pas ; une fois, jusqu'à ce que tout s'écrive.
    fn avis(&mut self) -> Option<String> {
        let voulus = |a: &EnAttente| dossiers_suivis(&a.changement) == 0;
        let refuses = self.montre_une_panne() || self.ne_s_ecrit_pas();
        let manque = refuses && self.en_attente.iter().any(voulus);
        if mem::replace(&mut self.averti, manque) || !manque {
            return None;
        }
        Some(match pourquoi(&self.constat) {
            Some(pourquoi) => {
                format!("{pourquoi} : ce réglage ne vaut que jusqu'à l'arrêt de Récif.")
            }
            None => "Un réglage ne s'est pas écrit dans reglages.toml : il vaut quand même. La page des réglages dit pourquoi."
                .to_owned(),
        })
    }

    fn file(&self) -> File {
        File {
            changements: (self.en_attente.iter())
                .map(|a| (a.numero, a.changement.clone()))
                .collect(),
            dernier: self.dernier,
            neuf: self.neuf,
            reprises: self.reprises,
        }
    }

    /// Ce que vaut le fichier ; vrai si ce n'est plus la même chose.
    fn constater(&mut self, constat: Constat) -> bool {
        // Illisible, on ne sait pas s'il a changé.
        let autre = !matches!(constat, Constat::Illisible)
            && !matches!(constat, Constat::Abime { empreinte, .. } if self.neuf == Some(empreinte));
        if autre {
            self.neuf = None;
        }
        let change = constat != self.constat;
        if change && let Some(texte) = a_dire(&constat) {
            journal::avertissement(texte);
        }
        self.constat = constat;
        change
    }

    /// Le fichier vaut maintenant cela : ce qui n'y est pas encore vaut par-dessus. Mal écrit ou refusé par Windows, il
    /// n'apprend rien : ce qui valait vaut toujours.
    fn recevoir(&mut self, (lus, constat): Lus) -> Quoi {
        let avant = self.reglages.clone();
        if !matches!(constat, Constat::Abime { .. } | Constat::Illisible) {
            self.reglages = lus;
            for a in &self.en_attente {
                a.changement.appliquer(&mut self.reglages);
            }
            // Il se lit, et n'attend plus rien : ce qui n'allait pas est réparé.
            self.en_panne &= self.en_attente.iter().any(|a| !a.refuse);
        }
        Quoi {
            fichier: self.constater(constat),
            ..Quoi::entre(&avant, &self.reglages)
        }
    }

    /// L'écrivain a répondu.
    fn suivre(&mut self, issue: Issue) -> Quoi {
        match issue {
            Issue::Ecrits {
                jusqu_a,
                refuses,
                lus,
                ..
            } => {
                for a in &mut self.en_attente {
                    if a.numero <= jusqu_a {
                        a.refuse = refuses.contains(&a.numero);
                    }
                }
                self.garder(|attendent, rang| match &attendent[rang] {
                    // Refusé, il ne revient pas sur un geste plus récent parti avec lui.
                    a if a.refuse => !(rang + 1..attendent.len()).any(|autre| {
                        remplace(&attendent[..autre], rang, &attendent[autre].changement)
                    }),
                    a => a.numero > jusqu_a,
                });
                self.ecrits = jusqu_a;
                self.en_panne = false;
                self.plein = false;
                self.recevoir(*lus)
            }
            Issue::Refuse(constat) => {
                self.en_panne = false;
                Quoi {
                    fichier: self.constater(constat),
                    ..Quoi::default()
                }
            }
            Issue::Panne => {
                self.en_panne = true;
                Quoi::default()
            }
        }
    }
}

/// Vrai si `changement`, fait après tous ceux d'`attendent`, remplace celui de ce rang.
fn remplace(attendent: &[EnAttente], rang: usize, changement: &Changement) -> bool {
    let ancien = &attendent[rang];
    let entre = attendent[rang + 1..].iter().map(|a| &a.changement);
    changement.remplace(&ancien.changement, ancien.refuse, entre)
}

/// Retire ce qu'un dossier de la même opération emmène déjà avec lui.
fn ne_garder_que_les_tetes(paires: &mut Vec<(PathBuf, PathBuf)>) {
    let vers: HashMap<_, _> = paires.iter().cloned().collect();
    paires.retain(|(ancien, nouveau)| {
        !ancien.ancestors().skip(1).any(|dossier| {
            let reste = ancien.strip_prefix(dossier).ok();
            let mene = vers.get(dossier).zip(reste);
            mene.is_some_and(|(vers, reste)| vers.join(reste) == *nouveau)
        })
    });
}

/// Combien de dossiers renommés ce changement fait suivre aux favoris.
fn dossiers_suivis(changement: &Changement) -> usize {
    match changement {
        Changement::Favoris(GesteDeFavori::Suivre(paires) | GesteDeFavori::SuivreDeVue(paires)) => {
            paires.len()
        }
        _ => 0,
    }
}

/// Pourquoi ce fichier ne se réécrit pas, pour une fenêtre.
fn pourquoi(constat: &Constat) -> Option<String> {
    match constat {
        Constat::Abime { ligne, .. } => Some(format!("reglages.toml est mal écrit, ligne {ligne}")),
        Constat::PlusRecent => Some("reglages.toml vient d'un Récif plus récent".to_owned()),
        _ => None,
    }
}

/// Ce que le journal dit d'un fichier lu : jamais ce qu'il contient.
fn a_dire(constat: &Constat) -> Option<String> {
    Some(match constat {
        Constat::Bon | Constat::Absent => return None,
        Constat::Fausses(cles) => {
            // Le nom d'une entrée est à l'utilisateur.
            let mut cles: Vec<_> = (cles.iter().filter_map(|c| c.split('.').next())).collect();
            cles.dedup();
            format!(
                "Fichier des réglages : valeur fausse, d'origine en attendant : {}",
                cles.join(", ")
            )
        }
        Constat::Abime { ligne, .. } => {
            format!("Fichier des réglages mal écrit, ligne {ligne} : il ne se lit ni ne se réécrit")
        }
        Constat::PlusRecent => {
            "Fichier des réglages d'un Récif plus récent : il ne se réécrit pas".to_owned()
        }
        Constat::Illisible => "Windows ne laisse pas lire le fichier des réglages".to_owned(),
    })
}

fn lire_le_fichier(chemin: &Path, _: bool) -> io::Result<Lus> {
    lire_borne(chemin).map(|octets| fichier::lire(octets.as_deref()))
}

/// Lit les réglages dans `chemin` et démarre leur écrivain, si `ecrire`. Le fichier ne naît qu'au premier changement
/// (R2806). À appeler avant la boucle de Slint, puis [`lacher`] après elle.
pub fn charger(chemin: Option<PathBuf>, ecrire: bool) {
    demander_les_dossiers();
    let Some(chemin) = chemin else {
        // Rien ne se lit : les réglages d'origine, avec les dossiers de ce PC.
        return TENUS.set(Tenus::d_origine());
    };
    let manquent = Arc::default();
    let mut tenus = Tenus {
        ecrivain: match ecrire {
            true => demarrer_l_ecrivain(&chemin, &manquent),
            false => Ecrivain::aucun(),
        },
        manquent,
        chemin: Some(chemin.clone()),
        ecrit: ecrire,
        ..Tenus::d_origine()
    };
    let lus = lire_le_fichier(&chemin, ecrire).unwrap_or_else(|_| {
        // Un antivirus ou un éditeur le tient : il se relira tout seul.
        let attente =
            Attente::demarrer("les réglages", chemin, ecrire, lire_le_fichier, accueillir);
        tenus.attente = Some(attente);
        (Reglages::default(), Constat::Illisible)
    });
    tenus.recevoir(lus);
    TENUS.set(tenus);
}

/// Où sont le Bureau, les Téléchargements… de ce PC : les réglages d'origine en dépendent (R3020).
fn demander_les_dossiers() {
    let dossiers = de_l_utilisateur();
    retenir_les_dossiers(|voulu| {
        let sien = dossiers.iter().find(|(dossier, _)| *dossier == voulu);
        // Un nom que `reglages.toml` ne saurait pas écrire.
        sien.and_then(|(_, chemin)| chemin.to_str().map(str::to_owned))
    });
}

fn demarrer_l_ecrivain(chemin: &Path, manquent: &Arc<AtomicUsize>) -> Ecrivain<File> {
    let mut ouvrier = Ouvrier::nouveau(chemin.to_path_buf());
    let manquent = Arc::clone(manquent);
    let ecrire = move |file: &File| {
        let ecrit = ouvrier.ecrire(file);
        let manque = |numero: u64| match &ecrit {
            Ok(None) => false,
            Ok(Some(Issue::Ecrits { refuses, .. })) => refuses.contains(&numero),
            Ok(Some(Issue::Refuse(_) | Issue::Panne)) | Err(_) => true,
        };
        let voulus = (file.changements.iter()).filter(|(_, c)| dossiers_suivis(c) == 0);
        let nombre = voulus.filter(|(numero, _)| manque(*numero)).count();
        manquent.store(nombre, Ordering::Relaxed);
        if let Ok(Some(Issue::Ecrits { remplaces, .. })) = &ecrit
            && !remplaces.is_empty()
        {
            journal::avertissement(format_args!(
                "Fichier des réglages réparé : il remplace ce qui attendait : {}",
                remplaces.join(", ")
            ));
        }
        if let Some(issue) = ecrit? {
            sur_la_boucle(|| "la suite des réglages écrits", || suivre(issue));
        }
        Ok(())
    };
    let en_panne = || sur_la_boucle(|| "l'avis des réglages", || suivre(Issue::Panne));
    Ecrivain::avec("les réglages", File::default(), ecrire, en_panne)
}

fn suivre(issue: Issue) {
    let (garde, remplace) = match &issue {
        Issue::Ecrits {
            garde, remplaces, ..
        } => (garde.clone(), !remplaces.is_empty()),
        _ => (None, false),
    };
    let remplace = remplace.then(|| {
        "reglages.toml est réparé : ce qu'il dit remplace un réglage changé entre-temps.".to_owned()
    });
    let (quoi, avis) = TENUS.with_borrow_mut(|tenus| {
        let quoi = tenus.suivi(|t| t.suivre(issue));
        // Refusé, il attend le prochain changement : le retenter tout de suite n'y changerait rien.
        if !tenus.en_panne && !tenus.ne_s_ecrit_pas() {
            tenus.envoyer();
        }
        (quoi, tenus.avis())
    });
    quoi.dire();
    let garde = garde.map(|nom| {
        format!(
            "Les réglages repartent de ceux d'origine. L'ancien fichier est gardé à côté : {nom}."
        )
    });
    for texte in garde.into_iter().chain(remplace).chain(avis) {
        avertir(texte);
    }
}

fn avertir(texte: String) {
    #[cfg(test)]
    AVERTIS.with_borrow_mut(|avertis| avertis.push(texte.clone()));
    dire_des_que_possible(texte);
}

/// Au lancement : pourquoi tous les réglages sont ceux d'origine.
pub fn dire_un_fichier_mal_ecrit() {
    let mal_ecrit = TENUS.with_borrow(|t| {
        let abime = matches!(t.constat, Constat::Abime { .. });
        abime.then(|| pourquoi(&t.constat)).flatten()
    });
    if let Some(pourquoi) = mal_ecrit {
        avertir(format!(
            "{pourquoi} : tous les réglages sont ceux d'origine."
        ));
    }
}

/// L'ouvrier de l'attente a lu les réglages.
fn accueillir() {
    let quoi = TENUS.with_borrow_mut(|tenus| {
        let lus = tenus.attente.as_ref()?.recues()?;
        tenus.attente = None;
        // Écrits entre-temps, ils ont été relus.
        (tenus.constat == Constat::Illisible).then(|| {
            let quoi = tenus.suivi(|t| t.recevoir(lus));
            tenus.envoyer();
            quoi
        })
    });
    quoi.unwrap_or_default().dire();
}

/// Lit les réglages. `f` n'appelle rien qui les lise ou les change à son tour.
pub fn avec<R>(f: impl FnOnce(&Reglages) -> R) -> R {
    TENUS.with_borrow(|tenus| f(&tenus.reglages))
}

/// Fait ce changement : il vaut aussitôt dans chaque fenêtre, et part au fichier.
pub fn changer(changement: Changement) {
    changer_ensemble([changement]);
}

/// Fait ces changements d'un coup : les fenêtres ne suivent qu'une fois, et aucune n'en voit une partie.
pub fn changer_ensemble(changements: impl IntoIterator<Item = Changement>) {
    TENUS
        .with_borrow_mut(|tenus| tenus.suivi(|t| t.changer(changements)))
        .dire();
}

/// Récif a fait ces déplacements, d'un bloc : les favoris et le dossier au démarrage les suivent (R2816, R2950).
pub fn chemins_deplaces(suivis: &Deplacements) {
    suivre_les_dossiers(GesteDeFavori::Suivre(suivis.paires().to_vec()));
}

/// Une salve de la surveillance a vu ces éléments bouger, dans l'ordre, et ceux-ci naître à la place d'un parti : de même,
/// sauf pour ce qu'un autre a remplacé (R1226).
pub fn chemins_vus_bouger(deplacements: &[(PathBuf, PathBuf)], crees: &[PathBuf]) {
    let suivis = sans_les_remplaces(deplacements, crees);
    if !suivis.is_empty() {
        suivre_les_dossiers(GesteDeFavori::SuivreDeVue(suivis));
    }
}

fn suivre_les_dossiers(geste: GesteDeFavori) {
    let quoi = TENUS.with_borrow_mut(|tenus| {
        let quoi = tenus.suivi(|t| t.changer([Changement::Favoris(geste.clone())]));
        // Avant que les fenêtres ne cherchent leurs favoris.
        cibles::suivre(&geste, &tenus.reglages.favoris);
        quoi
    });
    quoi.dire();
}

/// Où est le fichier, s'il y en a un à lire.
pub fn chemin() -> Option<PathBuf> {
    TENUS.with_borrow(|tenus| tenus.chemin.clone())
}

/// Ce que vaut le fichier, touches refusées comprises ([`dire_les_raccourcis_faux`]).
pub fn constat() -> Constat {
    TENUS.with_borrow(|tenus| match (&tenus.constat, &tenus.raccourcis_faux) {
        (constat, faux) if faux.is_empty() => constat.clone(),
        (Constat::Bon | Constat::Absent, faux) => Constat::Fausses(faux.clone()),
        (Constat::Fausses(cles), faux) => {
            let autres = faux.iter().filter(|f| !cles.contains(f));
            Constat::Fausses(cles.iter().chain(autres).cloned().collect())
        }
        (constat, _) => constat.clone(),
    })
}

/// Les commandes dont le fichier donne une touche qui ne se comprend pas, ou déjà prise : elles se disent avec les autres
/// valeurs fausses, sous « raccourcis.<commande> » (R2848). À redire en entier chaque fois que les raccourcis se
/// relisent (`Quoi::raccourcis`) ; la même liste ne prévient personne.
pub fn dire_les_raccourcis_faux<'a>(commandes: impl IntoIterator<Item = &'a str>) {
    let neufs = commandes.into_iter().map(|c| format!("raccourcis.{c}"));
    let neufs: Vec<_> = neufs.collect();
    let fichier =
        TENUS.with_borrow_mut(|t| mem::replace(&mut t.raccourcis_faux, neufs) != t.raccourcis_faux);
    Quoi {
        fichier,
        ..Quoi::default()
    }
    .dire();
}

/// Vrai si des changements n'ont pas pu s'écrire (disque plein, lecture seule, fichier tenu, clé qui ne sait pas se
/// changer sans perte) : ils valent, attendent, et se retentent à [`relire`] et, sauf les derniers, au prochain
/// changement et à l'arrêt.
pub fn en_panne() -> bool {
    TENUS.with_borrow(Tenus::montre_une_panne)
}

/// Relit le fichier sur un ouvrier (R2806) : ce que la main y a changé vaut dans chaque fenêtre, et ce qui attendait se
/// retente.
pub fn relire() {
    let Some((chemin, ecrits)) = TENUS.with_borrow(|t| Some((t.chemin.clone()?, t.ecrits))) else {
        return;
    };
    let travail = move || {
        let lus = lire_le_fichier(&chemin, false)
            .unwrap_or_else(|_| (Reglages::default(), Constat::Illisible));
        sur_la_boucle(|| "les réglages relus", move || relus(ecrits, lus));
    };
    if let Err(e) = ouvriers::lancer("recif-reglages", travail) {
        signaler(format_args!("Relecture des réglages impossible : {e}"));
    }
}

/// `lus` date d'un moment où `ecrits` était le dernier changement écrit.
fn relus(ecrits: u64, lus: Lus) {
    if TENUS.with_borrow(|tenus| tenus.ecrits != ecrits) {
        // Un changement s'est écrit depuis : cette lecture le déferait.
        return relire();
    }
    let quoi = TENUS.with_borrow_mut(|tenus| {
        // L'écrivain a de quoi faire : il relit le fichier lui-même, et son compte rendu dira ce qu'il vaut. Cette
        // lecture-ci a pu voir ce qu'il vient d'écrire, qui se rejouerait par-dessus (R2849).
        let en_cours = tenus.ecrit
            && !tenus.en_attente.is_empty()
            && !tenus.en_panne
            && !tenus.ne_s_ecrit_pas()
            && matches!(lus.1, Constat::Bon | Constat::Absent | Constat::Fausses(_));
        let quoi = match en_cours {
            true => Quoi::default(),
            false => tenus.suivi(|t| t.recevoir(lus)),
        };
        // Une clé refusée a pu être corrigée à la main.
        tenus.reprises += 1;
        if !tenus.ne_s_ecrit_pas() {
            tenus.envoyer();
        }
        quoi
    });
    quoi.dire();
}

/// Met de côté le fichier mal écrit, et en commence un avec ce qui attend (R2804). Rien si le fichier n'est pas mal écrit.
pub fn repartir_d_un_fichier_neuf() {
    TENUS.with_borrow_mut(|tenus| {
        if let Constat::Abime { empreinte, .. } = tenus.constat {
            tenus.neuf = Some(empreinte);
            journal::info("Fichier des réglages mal écrit : mis de côté, un neuf le remplace");
            tenus.ecrivain.ecrire(&tenus.file());
        }
    });
}

/// Attend au plus `limite` que ce qui attend soit écrit ; faux si ce ne l'est pas. Vrai pour un fichier qui ne se réécrit
/// pas : un avis l'a dit.
pub fn vider(limite: Duration) -> bool {
    TENUS.with_borrow_mut(|tenus| {
        tenus.envoyer_avant_l_arret();
        tenus.ecrivain.vider(limite)
    })
}

/// Récif s'arrête : attend la dernière écriture, retentée si le fichier la refusait. Avant la fin du fil, qui ne
/// pourrait pas attendre celui de l'écrivain.
pub fn lacher() {
    let mut tenus = TENUS.replace(Tenus::d_origine());
    tenus.envoyer_avant_l_arret();
    let manquent = Arc::clone(&tenus.manquent);
    // Attend l'écrivain.
    drop(tenus);
    let perdus = manquent.load(Ordering::Relaxed);
    #[cfg(test)]
    PERDUS.set(perdus);
    if perdus > 0 {
        journal::avertissement(format_args!(
            "Récif s'arrête, et le fichier des réglages n'a pas pris {perdus} changement(s)"
        ));
    }
}

/// Les réglages d'un rendu : ceux d'un fichier qui aurait ce texte. Rien ne s'écrit.
pub fn lire_un_texte(texte: &str) {
    let (reglages, constat) = fichier::lire(Some(texte.as_bytes()));
    TENUS.set(Tenus {
        reglages,
        constat,
        ..Tenus::d_origine()
    });
}

/// Les réglages d'un essai.
#[cfg(test)]
pub fn poser(reglages: Reglages) {
    TENUS.set(Tenus {
        reglages,
        ..Tenus::d_origine()
    });
}

/// Les favoris et les rôles inventés des rendus.
#[cfg(test)]
pub fn poser_les_communs() {
    lire_un_texte(crate::rendu::reglages_communs::COMMUNS);
}

#[cfg(test)]
mod tests;
