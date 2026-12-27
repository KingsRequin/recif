//! Les étiquettes de couleur (R1718 à R1722) : un seul exemplaire pour toutes les fenêtres, sur le fil de l'interface,
//! comme les pages (`pages.rs`). Sans [`charger`] (un essai, le rendu hors écran), elles ne vivent que le temps du
//! processus.
//!
//! Le disque ne se lit que sur un ouvrier, et seulement pour un dossier que Récif vient de lire : [`chercher`] dit s'il
//! le faut, [`Recherche::lire`] lit, [`rapprocher`] rend les couleurs. Aucun chemin d'ici ne va au journal.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::OsString;
use std::io;
use std::mem;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use recif_core::etiquettes::{Cible, Couleur, Etiquettes, Lecture, Retrait, lire};
use recif_core::noms_suivis::Deplacements;
use recif_core::pages::Constat;

use crate::ecrivain::Ecrivain;
use crate::ecrivain::attente::Attente;
use crate::ecrivain::lu::{Ecriture, ecriture};
use crate::incidents::sur_la_boucle;
use crate::journal;
use crate::recents::heure;
use crate::vie::relais;

mod recherche;

#[cfg(test)]
pub use recherche::essais;
pub use recherche::{Perimee, Recherche, Releve};

/// L'attente d'une dernière lecture quand Récif s'arrête, celle qu'un écrivain donne à un fichier tenu.
const DERNIERE_LECTURE: Duration = Duration::from_secs(2);

/// Ce que dit un geste que rien ne peut faire encore.
pub const PAS_ENCORE_LUES: &str = "Un autre programme tient le fichier des étiquettes : elles ne se changent pas encore. Réessayez dans un instant.";
/// Ce qu'ajoute un geste qui a lieu, sur des étiquettes dont le fichier ne se réécrit pas.
pub const NON_RETENU: &str = "Le fichier des étiquettes ne peut pas être réécrit (un Récif plus récent, ou un fichier abîmé) : ce qui y change se perdra à la fermeture.";
/// Le fichier se réécrit d'ordinaire, mais pas en ce moment.
const EN_PANNE: &str = "Les étiquettes n'ont pas pu être enregistrées : un autre programme tient leur fichier, ou le disque refuse. Récif réessaiera au prochain changement.";

type EnAttente = Attente<Lues, Rc<Deplacements<'static>>>;

struct Tenues {
    etiquettes: Etiquettes,
    fichier: Fichier,
    /// Le fichier ne se réécrit pas, et aucun geste ne l'a encore dit.
    a_prevenir: bool,
}

enum Fichier {
    /// Lu : ce qui change s'y écrit, si son écrivain écrit.
    Lu(Ecrivain<Etiquettes>),
    /// Il ne s'est pas encore laissé lire : aucune étiquette, et aucune ne se pose.
    Attendu(EnAttente),
}

thread_local! {
    static TENUES: RefCell<Tenues> = RefCell::new(Tenues::vides());
    /// Voir [`prevenir_par`].
    static PREVENIR: Cell<Option<fn()>> = const { Cell::new(None) };
    /// Combien de fois les étiquettes ont changé, ou leurs fichiers bougé : ce qui s'est lu avant ne vaut plus.
    static REVISION: Cell<u64> = const { Cell::new(0) };
}

#[cfg(test)]
thread_local! {
    /// Combien de fois les étiquettes sont parties à l'écrivain.
    static ENVOIS: Cell<usize> = const { Cell::new(0) };
}

/// Le fichier des étiquettes ne s'est pas encore laissé lire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PasEncoreLues;

impl Tenues {
    fn vides() -> Self {
        Self {
            etiquettes: Etiquettes::default(),
            fichier: Fichier::Lu(Ecrivain::aucun()),
            a_prevenir: false,
        }
    }

    fn attendues(attente: EnAttente) -> Self {
        Self {
            fichier: Fichier::Attendu(attente),
            ..Self::vides()
        }
    }

    fn envoyer(&self) {
        if let Fichier::Lu(ecrivain) = &self.fichier {
            #[cfg(test)]
            ENVOIS.set(ENVOIS.get() + 1);
            ecrivain.ecrire(&self.etiquettes);
        }
    }

    fn suivre(&mut self, suivis: &Deplacements) -> bool {
        let change = self.etiquettes.suivre(suivis, heure());
        if change {
            self.envoyer();
        }
        change
    }

    /// Prend les étiquettes que l'attente a fini par lire ; vrai si elle l'a fait.
    fn accueillir(&mut self, lues: impl FnOnce(&EnAttente) -> Option<Lues>) -> bool {
        if let Fichier::Attendu(attente) = &mut self.fichier
            && let Some(lues) = lues(attente)
        {
            let mut tenues = lues.tenir(attente.chemin());
            for suivis in attente.finir() {
                tenues.suivre(&suivis);
            }
            *self = tenues;
            return true;
        }
        false
    }

    /// Récif va s'arrêter : si quelque chose a bougé sans que le fichier se laisse lire, une dernière lecture
    /// l'attend, au plus `limite`.
    fn lire_avant_l_arret(&mut self, limite: Duration) {
        self.accueillir(|attente| {
            if attente.a_retenir() {
                attente.derniere_lecture(limite)
            } else {
                attente.recues()
            }
        });
    }
}

/// Ce qu'une lecture du fichier a donné.
struct Lues {
    etiquettes: Etiquettes,
    ecriture: Ecriture,
}

impl Lues {
    fn tenir(self, chemin: &Path) -> Tenues {
        let ecrivain = match self.ecriture {
            Ecriture::Permise => {
                let (chemin, lues) = (chemin.to_path_buf(), self.etiquettes.clone());
                Ecrivain::demarrer("les étiquettes", chemin, lues, dire_la_panne)
            }
            Ecriture::Impossible | Ecriture::Aucune => Ecrivain::aucun(),
        };
        Tenues {
            etiquettes: self.etiquettes,
            fichier: Fichier::Lu(ecrivain),
            a_prevenir: matches!(self.ecriture, Ecriture::Impossible),
        }
    }
}

/// L'écrivain renonce, de son fil : aucun geste n'attend sa réponse, l'avis va à la fenêtre où l'on est.
fn dire_la_panne() {
    sur_la_boucle(|| "l'avis des étiquettes", || relais::dire(EN_PANNE));
}

/// Lit les étiquettes dans `chemin` et démarre leur écrivain, si `ecrire`. À lire avant la boucle de Slint, puis à
/// [`lacher`] après elle.
pub fn charger(chemin: Option<PathBuf>, ecrire: bool) {
    let Some(chemin) = chemin else {
        return;
    };
    TENUES.set(match lire_le_fichier(&chemin, ecrire) {
        Ok(lues) => lues.tenir(&chemin),
        Err(e) => {
            journal::avertissement(format_args!(
                "Les étiquettes n'ont pas pu être lues dans {} : {e} ; aucune ne se montre jusqu'à ce qu'il se \
                 laisse lire, et rien ne s'y écrit d'ici là",
                chemin.display()
            ));
            let quoi = "les étiquettes";
            Tenues::attendues(Attente::demarrer(quoi, chemin, ecrire, lire_le_fichier, relues))
        }
    });
}

/// L'ouvrier de l'attente a lu les étiquettes.
fn relues() {
    if TENUES.with_borrow_mut(|tenues| tenues.accueillir(|attente| attente.recues())) {
        ont_change();
    }
}

/// Lit `chemin`, mis de côté s'il est abîmé (voir [`ecriture`]). En erreur, Windows ne le laisse pas lire.
fn lire_le_fichier(chemin: &Path, ecrire: bool) -> io::Result<Lues> {
    let Lecture {
        etiquettes,
        constat,
    } = lire(chemin);
    if let Some(texte) = a_dire(&constat, chemin) {
        journal::avertissement(texte);
    }
    let ecriture = ecriture(constat, chemin, ecrire)?;
    Ok(Lues {
        etiquettes,
        ecriture,
    })
}

/// Ce que le journal dit d'un fichier lu : jamais ce qu'il contient, des chemins de l'utilisateur.
fn a_dire(constat: &Constat, chemin: &Path) -> Option<String> {
    let fichier = chemin.display();
    Some(match constat {
        Constat::Bon | Constat::Illisible(_) => return None,
        Constat::Pertes(nombre) => format!(
            "Étiquettes illisibles dans {fichier}, écartées : {nombre} ; les autres sont gardées"
        ),
        Constat::Abime => format!("{fichier} est abîmé : il n'y a plus d'étiquette"),
        Constat::PlusRecent(version) => format!(
            "{fichier} vient d'un Récif plus récent (version {version}) : les étiquettes se montrent, mais ce \
             qui y change ne sera pas retenu"
        ),
    })
}

/// `prevenir` s'exécute sur ce fil à chaque fois que les couleurs à montrer ont pu changer, sauf par [`rapprocher`],
/// qui les rend. Une fenêtre travaille peut-être encore.
pub fn prevenir_par(prevenir: fn()) {
    PREVENIR.set(Some(prevenir));
}

/// Les couleurs ont changé, ou leurs fichiers ont changé de place.
fn ont_change() {
    REVISION.set(REVISION.get() + 1);
    if let Some(prevenir) = PREVENIR.get() {
        prevenir();
    }
}

/// Fait `f` sur les étiquettes, qui s'écrivent si `change` le dit. En erreur, sans rien faire, tant que leur fichier
/// ne s'est pas laissé lire : à dire à l'utilisateur.
fn changer<R>(
    f: impl FnOnce(&mut Etiquettes) -> R,
    change: impl FnOnce(&R) -> bool,
) -> Result<R, PasEncoreLues> {
    TENUES.with_borrow_mut(|tenues| match tenues.fichier {
        Fichier::Lu(_) => {
            let rendu = f(&mut tenues.etiquettes);
            if change(&rendu) {
                tenues.envoyer();
            }
            Ok(rendu)
        }
        Fichier::Attendu(_) => Err(PasEncoreLues),
    })
}

/// Donne `couleur` à ces éléments, lus à l'instant sur un ouvrier (`recif_sys::etiquettes::cible_de`) ; `None` ôte la
/// leur. Ce qui est rendu va au journal d'annulation, s'il n'est pas vide.
pub fn poser(cibles: &[Cible], couleur: Option<Couleur>) -> Result<Retrait, PasEncoreLues> {
    let pose = |etiquettes: &mut Etiquettes| etiquettes.poser(cibles, couleur, heure());
    let retrait = changer(pose, Retrait::a_ecrire)?;
    if retrait.combien() > 0 {
        ont_change();
    }
    Ok(retrait)
}

/// Rend les couleurs d'avant un geste ; faux s'il n'y a plus rien à rendre.
pub fn rendre(retrait: &Retrait) -> Result<bool, PasEncoreLues> {
    let rendu = changer(
        |etiquettes| etiquettes.rendre(retrait, heure()),
        |&rendu| rendu,
    )?;
    if rendu {
        ont_change();
    }
    Ok(rendu)
}

/// Pourquoi le geste qui vient de se faire ne durera pas ([`NON_RETENU`]) : une seule fois par fichier lu. Celui qui
/// n'a pas lieu dit [`PAS_ENCORE_LUES`] à chaque fois.
pub fn non_retenu() -> Option<&'static str> {
    TENUES.with_borrow_mut(|tenues| mem::take(&mut tenues.a_prevenir).then_some(NON_RETENU))
}

/// Ce qu'il faut lire, sur un ouvrier, pour montrer les étiquettes de `dossier`, dont la liste vient de se lire ;
/// `None` s'il n'y a rien à lire ni à montrer.
pub fn chercher(dossier: &Path) -> Option<Recherche> {
    TENUES.with_borrow(|tenues| {
        let a_chercher = tenues.etiquettes.a_chercher(dossier)?;
        Some(Recherche::du_dossier(
            REVISION.get(),
            dossier.to_path_buf(),
            a_chercher,
        ))
    })
}

/// De même pour les éléments d'une page, des Récents, d'une recherche ou d'une vue à plat, par leur chemin entier.
/// Seuls ceux dont une étiquette connaît le chemin se lisent, un à un ; d'un disque qui dort ou d'un partage, la
/// dernière couleur connue se montre sans rien lire. `None` s'il n'y a aucune étiquette nulle part.
pub fn chercher_parmi(chemins: Vec<PathBuf>) -> Option<Recherche> {
    TENUES.with_borrow(|tenues| {
        let connus = tenues.etiquettes.chemins_connus()?;
        Some(Recherche::des_elements(REVISION.get(), chemins, connus))
    })
}

/// Les couleurs de ce qui vient de se lire. Elles se nomment comme les entrées de la liste : par leur nom dans un
/// dossier ([`chercher`]), ailleurs ([`chercher_parmi`]) par leur chemin entier, ou depuis un dossier
/// ([`Recherche::nommer_depuis`]). Périmé, il faut chercher de nouveau : des fichiers ont bougé pendant la lecture, ou
/// un geste a changé des étiquettes.
pub fn rapprocher(releve: &Releve) -> Result<HashMap<OsString, Couleur>, Perimee> {
    Ok(rapprocher_et_dire(releve)?.0)
}

/// [`rapprocher`] avant un geste sur ces éléments : un fichier qui vient d'en remplacer un autre a sa couleur, et les
/// listes ne le savent peut-être pas encore. Périmée, cette lecture ne manque qu'à lui.
pub fn rattacher(releve: &Releve) {
    if let Ok((_, true)) = rapprocher_et_dire(releve) {
        ont_change();
    }
}

/// Voir [`rapprocher`] ; et vrai si les étiquettes en savent plus qu'avant.
fn rapprocher_et_dire(releve: &Releve) -> Result<(HashMap<OsString, Couleur>, bool), Perimee> {
    if releve.revision() != REVISION.get() {
        return Err(Perimee);
    }
    let fait = |etiquettes: &mut Etiquettes| releve.rapprocher(etiquettes, heure());
    changer(fait, |&(_, change)| change).map_err(|PasEncoreLues| Perimee)
}

/// Récif a renommé ou déplacé des éléments : leurs étiquettes suivent. Ce qui part à la corbeille n'en est pas :
/// l'étiquette attend une restauration.
pub fn chemins_deplaces(suivis: &Rc<Deplacements<'static>>) {
    let change = TENUES.with_borrow_mut(|tenues| {
        if let Fichier::Attendu(attente) = &mut tenues.fichier {
            attente.garder(Rc::clone(suivis), suivis.nombre());
            return false;
        }
        tenues.suivre(suivis)
    });
    if change {
        ont_change();
    }
}

/// Attend au plus `limite` que les étiquettes soient écrites ; faux si ce qui a changé n'est pas dans le fichier.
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

/// Récif s'arrête : attend la dernière écriture.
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

#[cfg(test)]
mod tests;
