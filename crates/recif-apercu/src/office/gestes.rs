//! Ce que Récif a le droit de faire à un programme d'Office né de l'aperçu. Word n'a qu'une instance : le
//! document que l'utilisateur ouvre arrive dans celui-là, et ses boîtes de dialogue avec (R481).

use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use recif_core::apercu::{Genre, genre_de};

/// Après une ouverture demandée à Récif : Word peut mettre plus de dix secondes à montrer sa fenêtre.
pub(super) const REPIT: Duration = Duration::from_secs(30);

static OUVERTURE: Mutex<Option<Instant>> = Mutex::new(None);

/// Récif fait ouvrir `fichier` par son appli. Si c'est Office, aucun programme d'Office né de l'aperçu
/// n'est fermé ni arrêté pendant 30 s : il est peut-être en train de l'ouvrir.
pub fn un_fichier_s_ouvre(fichier: &Path) {
    if !est_pour_office(fichier) {
        return;
    }
    *OUVERTURE.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
}

/// Vrai si Office ouvre `fichier` : ce qu'il sait montrer, et les CSV, qu'Excel ouvre.
pub(super) fn est_pour_office(fichier: &Path) -> bool {
    let csv = fichier
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("csv"));
    csv || fichier
        .file_name()
        .is_some_and(|nom| genre_de(nom) == Genre::Office)
}

/// Le temps qui reste avant de pouvoir toucher à ces programmes.
pub(super) fn repit() -> Option<Duration> {
    let ouverture = *OUVERTURE.lock().unwrap_or_else(PoisonError::into_inner);
    reste(ouverture?.elapsed())
}

pub(super) fn reste(ecoule: Duration) -> Option<Duration> {
    REPIT.checked_sub(ecoule).filter(|r| !r.is_zero())
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Geste {
    /// Refermer une boîte de dialogue, comme sa croix.
    FermerUneBoite,
    /// Arrêter le programme.
    Arreter,
    /// Lui demander de finir.
    Congedier,
    /// Refermer la fenêtre vide qu'il montre de lui-même (R932).
    Refermer,
}

/// Une fenêtre de premier rang d'un programme.
#[derive(Debug, Clone, Copy)]
pub(super) struct Vue {
    pub visible: bool,
    /// Elle dépend d'une autre : une boîte de dialogue.
    pub a_un_maitre: bool,
    /// Excel sans classeur : il se montre ainsi, vide, pour demander le mot de passe d'un aperçu.
    pub sans_document: bool,
    /// Word sans document, et qui n'en a jamais montré un à l'utilisateur.
    pub laissee_vide: bool,
}

/// Vrai si `geste` est permis sur un programme qui a ces `fenetres`. Rien ne l'est s'il montre une fenêtre
/// principale, sauf un Excel sans classeur ; et seules ses boîtes se ferment s'il montre quoi que ce soit.
/// Une fenêtre vide ne se referme que si elle est la seule à se voir.
pub(super) fn permis(geste: Geste, fenetres: &[Vue], repit: bool) -> bool {
    if geste == Geste::Refermer {
        let mut visibles = fenetres.iter().filter(|f| f.visible);
        let seule = visibles.next().filter(|_| visibles.next().is_none());
        return !repit && seule.is_some_and(|f| f.laissee_vide);
    }
    let principale = fenetres
        .iter()
        .any(|f| f.visible && !f.a_un_maitre && !f.sans_document);
    let muet = !fenetres.iter().any(|f| f.visible);
    !repit && !principale && (muet || geste == Geste::FermerUneBoite)
}
