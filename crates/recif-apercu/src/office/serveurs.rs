//! Les programmes d'Office que l'aperçu a fait naître. Windows les lance pour lui (`svchost`), sans dire
//! lesquels : ce sont ceux du bon nom, enfants de `svchost`, nés depuis la demande. Un Word déjà ouvert
//! par l'utilisateur n'en est jamais un, même s'il sert l'aperçu : rien ici ne le touche.
//!
//! Excel et PowerPoint finissent d'eux-mêmes, 2 s après leur document. Word, lui, reste : l'aperçu lui
//! demande de se fermer quand plus aucune fenêtre de Récif ne s'en sert. Ce qui lui est permis est dans
//! `gestes.rs`.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::System::Threading::TerminateProcess;

use super::autres::{self, repit_de};
use super::fenetres::{FENETRE_DE_WORD, fenetres, fermer};
use super::filet;
use super::garde::Programme;
use super::gestes::{Geste, Vue, permis};
use super::hotes;
use super::processus::{Ouvert, maintenant, processus};
use super::{Dire, EvenementOffice};

/// Un programme né de l'aperçu ; son heure de naissance le distingue d'un autre du même numéro.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Serveur {
    pub nom: String,
    pub pid: u32,
    ne: u64,
    /// Il lui a été demandé de se fermer.
    congedie: bool,
    /// Un document y a échoué, ou Récif lui a refermé une boîte de dialogue : lui seul peut montrer une
    /// fenêtre vide que personne n'a demandée (R932).
    a_risque: bool,
}

/// Le programme de Word, qui n'a qu'une instance.
const WORD: &str = "winword.exe";
static NES: Mutex<Vec<Serveur>> = Mutex::new(Vec::new());
/// Les documents montrés, toutes fenêtres de Récif comprises.
static MONTES: Mutex<Vec<Montre>> = Mutex::new(Vec::new());
/// Un congé remis attend son heure sur un fil.
static CONGE_REMIS: AtomicBool = AtomicBool::new(false);

struct Montre {
    numero: u64,
    /// Le programme qui le sert ; aucun, le gestionnaire est dans Récif.
    programme: Option<String>,
    /// La fenêtre enfant où il se montre.
    fenetre: isize,
    dire: Dire,
}

fn nes() -> MutexGuard<'static, Vec<Serveur>> {
    NES.lock().unwrap_or_else(PoisonError::into_inner)
}

fn montes() -> MutexGuard<'static, Vec<Montre>> {
    MONTES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Un document montré, inscrit tant qu'il vit.
pub(super) struct Monte(u64);

impl Monte {
    /// Dans la fenêtre enfant `fenetre` ; `dire` apprendra que son programme a été arrêté.
    pub fn nouveau(programme: Option<&Programme>, fenetre: isize, dire: &Dire) -> Self {
        static DERNIER: AtomicU64 = AtomicU64::new(0);
        let numero = DERNIER.fetch_add(1, Ordering::Relaxed);
        montes().push(Montre {
            numero,
            programme: programme.map(|p| p.nom.clone()),
            fenetre,
            dire: Dire::clone(dire),
        });
        Self(numero)
    }
}

impl Drop for Monte {
    fn drop(&mut self) {
        montes().retain(|m| m.numero != self.0);
    }
}

/// Un programme `nom` a été arrêté : chaque document qu'il servait l'apprend, d'où qu'il soit.
pub(super) fn dire_perdus(nom: &str) {
    perdre(servis_dans(nom, |_| true));
}

/// De quoi parler aux documents qu'un programme `nom` sert dans une fenêtre enfant que `la` reconnaît.
pub(super) fn servis_dans(nom: &str, la: impl Fn(isize) -> bool) -> Vec<Dire> {
    let montes = montes();
    let servis = montes
        .iter()
        .filter(|m| m.programme.as_deref() == Some(nom) && la(m.fenetre));
    servis.map(|m| Dire::clone(&m.dire)).collect()
}

/// Vrai si aucun document montré n'est servi par un programme `nom`.
pub(super) fn est_libre(nom: &str) -> bool {
    let montes = montes();
    montes.iter().all(|m| m.programme.as_deref() != Some(nom))
}

/// Le programme de ces documents a été arrêté.
pub(super) fn perdre(servis: Vec<Dire>) {
    for dire in servis {
        dire(EvenementOffice::Perdu);
    }
}

impl Serveur {
    /// Le processus, s'il vit encore et que c'est bien lui.
    pub fn ouvrir(&self) -> Option<Ouvert> {
        let ouvert = Ouvert::nouveau(self.pid)?;
        (ouvert.naissance() == Some(self.ne) && !ouvert.attendre(Duration::ZERO)).then_some(ouvert)
    }

    /// Le programme des essais, comme s'il était né de l'aperçu.
    #[cfg(test)]
    pub fn des_essais(congedie: bool, a_risque: bool) -> Self {
        let pid = std::process::id();
        Self {
            nom: "essai.exe".into(),
            pid,
            ne: Ouvert::nouveau(pid).unwrap().naissance().unwrap(),
            congedie,
            a_risque,
        }
    }

    #[cfg(test)]
    pub fn nomme(self, nom: &str) -> Self {
        Self {
            nom: nom.into(),
            ..self
        }
    }

    /// Lui demande de finir, si c'est un Word, et guette la fenêtre vide qu'il montrerait.
    /// `heure` est celle du geste, comme pour [`maintenant`].
    pub fn congedier(
        &mut self,
        libre: impl Fn() -> bool + Send + 'static,
        nes: &[Self],
        heure: u64,
    ) {
        if !self.congedie {
            for word in fenetres(self.pid) {
                if word.classe == FENETRE_DE_WORD && est_permis(Geste::Congedier, self, nes, heure)
                {
                    fermer(word.hwnd);
                    self.congedie = true;
                }
            }
        }
        self.guetter_le_vide(libre, nes, heure);
    }

    /// Referme sa fenêtre vide, ou tend le filet pour elle. Un Word qui n'a montré que de vrais documents
    /// n'en laisse pas : une fenêtre vide y serait celle de l'utilisateur, qui vient de le lancer.
    pub fn guetter_le_vide(
        &mut self,
        libre: impl Fn() -> bool + Send + 'static,
        nes: &[Self],
        heure: u64,
    ) {
        if !self.a_risque {
            return;
        }
        if libre() && filet::refermer(self.pid, || repit_de(&self.nom, nes, heure)) {
            self.congedie = true;
        } else if let Some(word) = self.ouvrir() {
            // Refermé par le filet, le document suivant attend son départ.
            let (pid, lui) = (self.pid, self.clone());
            let ferme = move || noter(&lui, |s| s.congedie = true);
            let nom = self.nom.clone();
            let repit = move || repit_de(&nom, &self::nes(), maintenant());
            filet::tendre(pid, word, libre, repit, ferme);
        }
    }
}

/// Retient les processus de `programme` nés depuis la demande. Jamais un hôte de Windows : celui d'une autre
/// appli a pu naître au même moment (`hotes.rs`).
pub(super) fn reperer(programme: &Programme) {
    if programme.hote_dans.is_some() {
        return;
    }
    let processus = processus();
    let est_de_windows = |parent: u32| {
        let parent = processus.iter().find(|p| p.pid == parent);
        parent.is_some_and(|p| p.nom == "svchost.exe")
    };
    let candidats = processus
        .iter()
        .filter(|p| p.nom == programme.nom && est_de_windows(p.parent));
    let mut nes = nes();
    nes.retain(|s| s.ouvrir().is_some());
    for candidat in candidats {
        let Some(ouvert) = Ouvert::nouveau(candidat.pid) else {
            continue;
        };
        let Some(ne) = ouvert.naissance() else {
            continue;
        };
        let connu = nes.iter().any(|s| (s.pid, s.ne) == (candidat.pid, ne));
        if ne >= programme.depuis && !connu {
            nes.push(Serveur {
                nom: programme.nom.clone(),
                pid: candidat.pid,
                ne,
                congedie: false,
                a_risque: false,
            });
            autres::oublier(candidat.pid, ne);
            if autres::n_a_qu_une_instance(&programme.nom) {
                // L'utilisateur peut lancer Word à tout moment, même pendant un aperçu coincé.
                let nom = programme.nom.clone();
                let regarder = move || {
                    repit_de(&nom, &self::nes(), maintenant());
                };
                filet::surveiller(candidat.pid, ouvert, regarder);
            }
        }
    }
}

/// Les programmes `nom` nés de l'aperçu, encore vivants.
fn vivants(nom: &str) -> Vec<(Serveur, Ouvert)> {
    let nes = nes();
    let du_nom = nes.iter().filter(|s| s.nom == nom);
    du_nom
        .filter_map(|s| Some((s.clone(), s.ouvrir()?)))
        .collect()
}

/// Vrai si un programme `nom` né de l'aperçu vit encore.
#[cfg(test)]
pub(super) fn vit(nom: &str) -> bool {
    !vivants(nom).is_empty()
}

/// Vrai si `geste` est permis à cette `heure` sur `serveur`, un de `nes`, relu à l'instant (R481).
pub(super) fn est_permis(geste: Geste, serveur: &Serveur, nes: &[Serveur], heure: u64) -> bool {
    let vues: Vec<Vue> = fenetres(serveur.pid).iter().map(|f| f.vue).collect();
    permis(geste, &vues, false) && repit_de(&serveur.nom, nes, heure).is_none()
}

/// Referme les boîtes de dialogue que `nom` montre, comme leur croix.
pub(super) fn fermer_les_boites(nom: &str) {
    for (serveur, _) in vivants(nom) {
        let boites = fenetres(serveur.pid).into_iter();
        for boite in boites.filter(|f| f.vue.visible && f.vue.a_un_maitre) {
            let nes = nes();
            if est_permis(Geste::FermerUneBoite, &serveur, &nes, maintenant()) {
                fermer(boite.hwnd);
                drop(nes);
                noter(&serveur, |s| s.a_risque = true);
            }
        }
    }
}

/// Un document a échoué dans `nom` : un Word peut alors montrer une fenêtre vide, lui seul.
pub(super) fn un_document_a_echoue(nom: &str) {
    let mut nes = nes();
    let words = nes.iter_mut().filter(|s| s.nom == nom && nom == WORD);
    words.for_each(|s| s.a_risque = true);
}

/// Note quelque chose de `serveur`, s'il est encore suivi.
fn noter(serveur: &Serveur, note: impl Fn(&mut Serveur)) {
    let mut nes = nes();
    let lui = nes
        .iter_mut()
        .filter(|s| (s.pid, s.ne) == (serveur.pid, serveur.ne));
    lui.for_each(note);
}

/// Un document vient d'échouer : la fenêtre vide n'attend pas la prochaine libération.
pub(super) fn guetter_les_vides() {
    let mut nes = nes();
    let tous = nes.clone();
    for serveur in nes.iter_mut() {
        let nom = serveur.nom.clone();
        serveur.guetter_le_vide(move || est_libre(&nom), &tous, maintenant());
    }
}

/// Arrête les programmes `nom` nés de l'aperçu. Les autres documents qu'ils servaient l'apprennent.
pub(super) fn arreter(nom: &str) {
    let mut arretes = false;
    for (serveur, ouvert) in vivants(nom) {
        if est_permis(Geste::Arreter, &serveur, &nes(), maintenant()) {
            // SAFETY: notre poignée, vivante ; le processus est né de l'aperçu.
            arretes |= unsafe { TerminateProcess(ouvert.poignee(), 1) }.is_ok();
        }
    }
    if arretes {
        dire_perdus(nom);
    }
}

/// Plus aucun document n'est montré : les Word nés de l'aperçu, qui ne montrent rien, ou qu'une fenêtre
/// vide (R932), se ferment. Ce congé est remis d'un répit ([`repit_de`]).
pub(super) fn congedier() {
    if !montes().is_empty() {
        return;
    }
    hotes::congedier(|| montes().is_empty());
    // L'arrêt d'un hôte s'attend : un document a pu arriver.
    if !montes().is_empty() {
        return;
    }
    let mut nes = nes();
    nes.retain(|s| s.ouvrir().is_some());
    if nes.iter().all(|s| s.congedie && !s.a_risque) {
        return;
    }
    if let Some(reste) = congedier_ceux(&mut nes, est_libre, maintenant()) {
        remettre_le_conge(reste);
    }
}

/// Congédie `nes`, à cette `heure` ; sinon, rend le temps à leur laisser. `libre` dit si un programme de ce nom
/// ne sert plus aucun document.
pub(super) fn congedier_ceux(
    nes: &mut [Serveur],
    libre: impl Fn(&str) -> bool + Clone + Send + 'static,
    heure: u64,
) -> Option<Duration> {
    let reste = nes
        .iter()
        .filter_map(|s| repit_de(&s.nom, nes, heure))
        .max();
    if reste.is_none() {
        let tous = nes.to_vec();
        for serveur in nes.iter_mut() {
            let (nom, libre) = (serveur.nom.clone(), libre.clone());
            serveur.congedier(move || libre(&nom), &tous, heure);
        }
    }
    reste
}

/// Refait le congé dans `delai`, sur un fil à part : celui de l'hôte a pu finir avec sa fenêtre.
fn remettre_le_conge(delai: Duration) {
    if CONGE_REMIS.swap(true, Ordering::AcqRel) {
        return;
    }
    let fil = thread::Builder::new().name("recif-office-conge".into());
    let lance = fil.spawn(move || {
        thread::sleep(delai);
        CONGE_REMIS.store(false, Ordering::Release);
        congedier();
    });
    if lance.is_err() {
        // Au prochain congé.
        CONGE_REMIS.store(false, Ordering::Release);
    }
}

/// Attend, `delai` au plus en tout, que les programmes `nom` congédiés aient fini : le document suivant ne doit
/// pas naître dans l'un d'eux. Celui qui n'a pas fini (l'utilisateur s'en sert, ou il est coincé) ne se fait plus
/// attendre ; le prochain congé le lui redemandera, s'il ne montre rien.
pub(super) fn attendre_le_depart(nom: &str, delai: Duration) {
    let partants: Vec<(Serveur, Ouvert)> = {
        let nes = nes();
        let congedies = nes.iter().filter(|s| s.congedie && s.nom == nom);
        congedies
            .filter_map(|s| Some((s.clone(), s.ouvrir()?)))
            .collect()
    };
    let debut = Instant::now();
    for (serveur, partant) in partants {
        if !partant.attendre(delai.saturating_sub(debut.elapsed())) {
            noter(&serveur, |s| s.congedie = false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_programme_qui_ne_finit_pas_n_est_plus_attendu_mais_se_recongedie() {
        // Le programme des essais lui-même, congédié sans que rien ne lui soit demandé.
        let pid = std::process::id();
        nes().push(Serveur::des_essais(true, false));
        // Un message n'attend pas le départ de Word.
        attendre_le_depart("prevhost.exe", Duration::ZERO);
        assert!(nes().iter().any(|s| s.pid == pid && s.congedie));
        attendre_le_depart("essai.exe", Duration::ZERO);
        let mut nes = nes();
        let lui = nes.iter().position(|s| s.pid == pid);
        let lui = nes.remove(lui.expect("un congé pourra le lui redemander"));
        assert!(!lui.congedie, "le document suivant ne l'attend plus");
    }
}
