//! Les pages (R1202) : un seul exemplaire pour toutes les fenêtres, sur le fil de l'interface. Lues au
//! lancement dans `pages.json`, chaque changement part aussitôt à leur [`Ecrivain`] : rien n'attend une
//! minuterie, ni la vie de l'appli. Tenu au lancement par un autre programme, le fichier se relit plus tard
//! ([`attente`]). Sans [`charger`] (un essai, le rendu hors écran), elles ne vivent que le temps du processus.

use std::cell::RefCell;
use std::io;
use std::mem;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use recif_core::noms_suivis::Deplacements;
use recif_core::pages::{Constat, Lecture, Pages, lire};

use crate::ecrivain::Ecrivain;
use crate::ecrivain::attente::Attente;
use crate::ecrivain::lu::{Ecriture, ecriture};
use crate::incidents::sur_la_boucle;
use crate::journal;
use crate::vie::relais;

/// L'attente d'une dernière lecture quand Récif s'arrête, celle qu'un écrivain donne à un fichier tenu.
const DERNIERE_LECTURE: Duration = Duration::from_secs(2);

/// Ce que dit un geste sur une page que rien ne peut changer encore.
pub const PAS_ENCORE_LUES: &str = "Un autre programme tient le fichier des pages : elles ne se changent pas encore. Réessayez dans un instant.";
/// Ce qu'ajoute un geste qui a lieu, sur des pages dont le fichier ne se réécrit pas.
pub const NON_RETENU: &str = "Le fichier des pages ne peut pas être réécrit (un Récif plus récent, ou un fichier abîmé) : ce qui y change se perdra à la fermeture.";
/// Le fichier se réécrit d'ordinaire, mais pas en ce moment.
const EN_PANNE: &str = "Les pages n'ont pas pu être enregistrées : un autre programme tient leur fichier, ou le disque refuse. Récif réessaiera au prochain changement.";

struct Tenues {
    pages: Pages,
    fichier: Fichier,
    /// Le fichier ne se réécrit pas, et aucun geste ne l'a encore dit.
    a_prevenir: bool,
}

enum Fichier {
    /// Lu : ce qui change s'y écrit, si son écrivain écrit.
    Lu(Ecrivain<Pages>),
    /// Il ne s'est pas encore laissé lire : les pages sont vides, et ne se changent pas.
    Attendu(Attente<Lues, Bouge>),
}

/// Des éléments ont bougé.
enum Bouge {
    /// Déplacés par Récif (voir [`Pages::suivre`]).
    Recif(Rc<Deplacements<'static>>),
    /// Vus par la surveillance (voir [`Pages::suivre_de_vue`]).
    Vu {
        deplacements: Vec<(PathBuf, PathBuf)>,
        crees: Vec<PathBuf>,
    },
}

impl Bouge {
    fn suivre(&self, pages: &mut Pages) {
        match self {
            Self::Recif(suivis) => pages.suivre(suivis),
            Self::Vu {
                deplacements,
                crees,
            } => pages.suivre_de_vue(deplacements, crees),
        };
    }

    fn nombre(&self) -> usize {
        match self {
            Self::Recif(suivis) => suivis.nombre(),
            Self::Vu { deplacements, .. } => deplacements.len(),
        }
    }
}

thread_local! {
    static TENUES: RefCell<Tenues> = RefCell::new(Tenues::vides());
}

#[cfg(test)]
thread_local! {
    /// Combien de fois les pages sont parties à l'écrivain.
    static ENVOIS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Tenues {
    fn vides() -> Self {
        Self {
            pages: Pages::default(),
            fichier: Fichier::Lu(Ecrivain::aucun()),
            a_prevenir: false,
        }
    }

    fn attendues(attente: Attente<Lues, Bouge>) -> Self {
        Self {
            fichier: Fichier::Attendu(attente),
            ..Self::vides()
        }
    }

    /// Fait `f` sur les pages ; si elles changent, elles s'écrivent. Rend si elles ont changé.
    fn changer<R>(&mut self, f: impl FnOnce(&mut Pages) -> R) -> (R, bool) {
        let avant = self.pages.clone();
        let rendu = f(&mut self.pages);
        let change = self.pages != avant;
        if change {
            self.envoyer();
        }
        (rendu, change)
    }

    /// [`Self::changer`], pour des pages qui viennent d'être lues.
    fn apres(mut self, f: impl FnOnce(&mut Pages)) -> Self {
        self.changer(f);
        self
    }

    fn envoyer(&self) {
        if let Fichier::Lu(ecrivain) = &self.fichier {
            #[cfg(test)]
            ENVOIS.set(ENVOIS.get() + 1);
            ecrivain.ecrire(&self.pages);
        }
    }

    /// Récif va s'arrêter : si quelque chose a bougé sans que le fichier se laisse lire, une dernière lecture
    /// l'attend, au plus `limite`.
    fn lire_avant_l_arret(&mut self, limite: Duration) {
        let _ = self.accueillir(|attente| {
            if attente.a_retenir() {
                attente.derniere_lecture(limite)
            } else {
                attente.recues()
            }
        });
    }

    /// Prend les pages que l'attente a fini par lire ; vrai si elle l'a fait.
    fn accueillir(&mut self, lues: impl FnOnce(&Attente<Lues, Bouge>) -> Option<Lues>) -> bool {
        if let Fichier::Attendu(attente) = &mut self.fichier
            && let Some(lues) = lues(attente)
        {
            let tenues = lues.tenir(attente.chemin());
            let gardes = attente.finir();
            *self = tenues.apres(|pages| gardes.iter().for_each(|bouge| bouge.suivre(pages)));
            return true;
        }
        false
    }
}

/// Ce qu'une lecture du fichier a donné.
struct Lues {
    pages: Pages,
    ecriture: Ecriture,
}

impl Lues {
    fn tenir(self, chemin: &Path) -> Tenues {
        let ecrivain = match self.ecriture {
            Ecriture::Permise => {
                let (chemin, lues) = (chemin.to_path_buf(), self.pages.clone());
                Ecrivain::demarrer("les pages", chemin, lues, dire_la_panne)
            }
            Ecriture::Impossible | Ecriture::Aucune => Ecrivain::aucun(),
        };
        Tenues {
            pages: self.pages,
            fichier: Fichier::Lu(ecrivain),
            a_prevenir: matches!(self.ecriture, Ecriture::Impossible),
        }
    }
}

/// L'écrivain renonce, de son fil : aucun geste n'attend sa réponse, l'avis va à la fenêtre où l'on est.
fn dire_la_panne() {
    sur_la_boucle(|| "l'avis des pages", || relais::dire(EN_PANNE));
}

/// Lit les pages dans `chemin` et démarre leur écrivain, si `ecrire`. Tenu par un autre programme, le fichier
/// se relira. À lire avant la boucle de Slint, puis à [`lacher`] après elle.
pub fn charger(chemin: Option<PathBuf>, ecrire: bool) {
    let Some(chemin) = chemin else {
        return;
    };
    TENUES.set(match lire_le_fichier(&chemin, ecrire) {
        Ok(lues) => lues.tenir(&chemin),
        Err(e) => {
            journal::avertissement(format_args!(
                "Les pages n'ont pas pu être lues dans {} : {e} ; elles sont vides jusqu'à ce qu'il se \
                 laisse lire, et rien ne s'y écrit d'ici là",
                chemin.display()
            ));
            let attente = Attente::demarrer("les pages", chemin, ecrire, lire_le_fichier, accueillir);
            Tenues::attendues(attente)
        }
    });
}

/// L'ouvrier de l'attente a lu les pages.
fn accueillir() {
    if TENUES.with_borrow_mut(|tenues| tenues.accueillir(|attente| attente.recues())) {
        relais::pages_changees();
    }
}

/// Lit `chemin`, mis de côté s'il est abîmé (voir [`ecriture`]). En erreur, Windows ne le laisse pas lire.
fn lire_le_fichier(chemin: &Path, ecrire: bool) -> io::Result<Lues> {
    let Lecture { pages, constat } = lire(chemin);
    if let Some(texte) = a_dire(&constat, chemin) {
        journal::avertissement(texte);
    }
    let ecriture = ecriture(constat, chemin, ecrire)?;
    Ok(Lues { pages, ecriture })
}

/// Ce que le journal dit d'un fichier lu : jamais ce qu'il contient, des chemins de l'utilisateur.
fn a_dire(constat: &Constat, chemin: &Path) -> Option<String> {
    let fichier = chemin.display();
    Some(match constat {
        Constat::Bon | Constat::Illisible(_) => return None,
        Constat::Pertes(nombre) => {
            format!(
                "Valeurs illisibles dans {fichier}, écartées : {nombre} ; le reste des pages est gardé"
            )
        }
        Constat::Abime => format!("{fichier} est abîmé : les pages repartent vides"),
        Constat::PlusRecent(version) => format!(
            "{fichier} vient d'un Récif plus récent (version {version}) : les pages se montrent, mais ce \
             qui y change ne sera pas retenu"
        ),
    })
}

/// Le fichier des pages ne s'est pas encore laissé lire : elles semblent vides, et ne se changent pas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PasEncoreLues;

/// Lit les pages, telles qu'elles se montrent ; en erreur tant que leur fichier ne s'est pas laissé lire.
pub fn avec<R>(f: impl FnOnce(&Pages) -> R) -> Result<R, PasEncoreLues> {
    TENUES.with_borrow(|tenues| match tenues.fichier {
        Fichier::Lu(_) => Ok(f(&tenues.pages)),
        Fichier::Attendu(_) => Err(PasEncoreLues),
    })
}

/// Fait `f` sur les pages ; ce qui a changé s'écrit, et chaque fenêtre le montre. En erreur, sans rien faire,
/// tant que leur fichier ne s'est pas laissé lire : à dire à l'utilisateur.
pub fn changer<R>(f: impl FnOnce(&mut Pages) -> R) -> Result<R, PasEncoreLues> {
    let (rendu, change) = TENUES.with_borrow_mut(|tenues| match tenues.fichier {
        Fichier::Lu(_) => Ok(tenues.changer(f)),
        Fichier::Attendu(_) => Err(PasEncoreLues),
    })?;
    if change {
        relais::pages_changees();
    }
    Ok(rendu)
}

/// Pourquoi le geste qui vient de se faire ne durera pas ([`NON_RETENU`]) : une seule fois par fichier lu, pas à
/// chaque geste. Celui qui n'a pas lieu dit [`PAS_ENCORE_LUES`] à chaque fois.
pub fn non_retenu() -> Option<&'static str> {
    TENUES.with_borrow_mut(|tenues| mem::take(&mut tenues.a_prevenir).then_some(NON_RETENU))
}

fn suivre(bouge: Bouge) {
    if changer(|pages| bouge.suivre(pages)).is_err() {
        TENUES.with_borrow_mut(|tenues| {
            if let Fichier::Attendu(attente) = &mut tenues.fichier {
                let nombre = bouge.nombre();
                attente.garder(bouge, nombre);
            }
        });
    }
}

/// Récif a renommé ou déplacé des éléments : ceux des pages suivent. Ce qui part à la corbeille n'en est
/// pas : l'élément garde son chemin, et l'annulation l'y ramène (R1214).
pub fn chemins_deplaces(suivis: &Rc<Deplacements<'static>>) {
    suivre(Bouge::Recif(Rc::clone(suivis)));
}

/// Une salve de la surveillance a vu ces éléments, chaque `(ancien, nouveau)` dans l'ordre, renommés ou
/// déplacés par n'importe quel programme, et ceux-ci créés à la place d'un parti (voir
/// [`Pages::suivre_de_vue`]).
pub fn chemins_vus_bouger(deplacements: Vec<(PathBuf, PathBuf)>, crees: Vec<PathBuf>) {
    suivre(Bouge::Vu {
        deplacements,
        crees,
    });
}

/// Attend au plus `limite` que les pages soient écrites, et d'abord lues si quelque chose a bougé sans
/// elles ; faux si ce qui a changé n'est pas dans le fichier.
pub fn vider(limite: Duration) -> bool {
    let debut = Instant::now();
    TENUES.with_borrow_mut(|tenues| {
        tenues.lire_avant_l_arret(limite);
        match &tenues.fichier {
            Fichier::Lu(ecrivain) => ecrivain.vider(limite.saturating_sub(debut.elapsed())),
            Fichier::Attendu(attente) => !attente.a_retenir(),
        }
    })
}

/// Récif s'arrête : attend la dernière écriture, retentée si le fichier était tenu. Avant la fin du fil, qui
/// ne pourrait pas attendre celui de l'écrivain.
pub fn lacher() {
    lacher_apres(DERNIERE_LECTURE);
}

/// [`lacher`], qui attend au plus `limite` qu'un fichier tenu par un autre programme se laisse lire.
fn lacher_apres(limite: Duration) {
    let mut tenues = TENUES.replace(Tenues::vides());
    tenues.lire_avant_l_arret(limite);
    match &tenues.fichier {
        Fichier::Attendu(attente) => attente.renoncer(),
        // Ce qui n'a pas pu s'écrire se retente.
        Fichier::Lu(_) => tenues.envoyer(),
    }
}

/// Le fichier des pages ne se laisse pas lire, jusqu'à [`lues`].
#[cfg(test)]
pub fn tenues_par_un_autre() {
    TENUES.set(Tenues::attendues(Attente::sans_ouvrier()));
}

/// Les pages viennent de se lire. Personne n'en est prévenu.
#[cfg(test)]
pub fn lues(pages: Pages) {
    TENUES.set(Tenues {
        pages,
        ..Tenues::vides()
    });
}

#[cfg(test)]
mod tests;
