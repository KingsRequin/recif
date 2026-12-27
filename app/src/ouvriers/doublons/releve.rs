//! Le parcours : les fichiers à comparer, sans rien ouvrir.

use std::cell::{Cell, RefCell};
use std::ffi::OsStr;
use std::ops::ControlFlow;
use std::path::Path;

use recif_core::entree::{Entree, attr};
use recif_core::requete::{est_a_jamais_exclu, est_technique};
use recif_sys::liste::{Entrer, ErreurListe, fouiller};

use super::envoi::Envoi;
use super::{DemandeDeDoublons, DesDoublons, Sautes};

/// Un fichier à comparer aux autres de sa taille.
#[derive(Debug)]
pub(super) struct Candidat {
    /// Son chemin depuis le dossier de la recherche.
    pub(super) nom: Box<OsStr>,
    pub(super) taille: u64,
}

/// Ce qu'a donné le parcours.
#[derive(Debug, Default)]
pub(super) struct Releve {
    pub(super) candidats: Vec<Candidat>,
    /// Tous les fichiers vus.
    pub(super) fichiers: usize,
    pub(super) sautes: Sautes,
    pub(super) incomplet: bool,
}

/// Ce qu'un nom retenu prend de mémoire, à peu près : sa place, celle que la liste réserve d'avance, le nom, et sa
/// part de la table des tailles ([`par_taille`]), une ligne pour deux noms au moins, qui double aussi sa réserve.
pub(super) fn cout(nom: &OsStr) -> usize {
    2 * size_of::<Candidat>() + nom.len() + 16 + size_of::<&[Candidat]>()
}

/// Les fichiers de même taille qu'un autre, taille par taille.
pub(super) fn par_taille(candidats: &mut [Candidat]) -> Vec<&[Candidat]> {
    // Stable : à taille égale, l'ordre du parcours reste.
    candidats.sort_by_key(|candidat| candidat.taille);
    let pareils = candidats.chunk_by(|a, b| a.taille == b.taille);
    pareils.filter(|pareils| pareils.len() > 1).collect()
}

/// Parcourt le dossier de `demande`, dont le vrai chemin est `reel` ; un dossier technique choisi lui-même se
/// parcourt. Ce qui n'est pas à comparer se compte ; les fichiers vides s'oublient. S'arrête quand les noms prennent
/// plus de `memoire`, ou quand la demande se périme.
pub(super) fn relever(
    demande: &DemandeDeDoublons,
    reel: &Path,
    memoire: usize,
    envoi: &mut Envoi,
) -> Result<Releve, ErreurListe> {
    let deja_technique = est_technique(reel);
    let technique = |dossier: &Entree| {
        est_a_jamais_exclu(&dossier.nom_affiche())
            || !deja_technique && est_technique(&reel.join(&dossier.nom))
    };
    let ne_se_montre_pas =
        |entree: &Entree| !attr::est_montre(entree.attributs, demande.voir_caches);

    let envoi = RefCell::new(envoi);
    let vus = Cell::new(0);
    let (techniques, caches) = (Cell::new(0), Cell::new(0));
    let compter = |compte: &Cell<usize>| compte.set(compte.get() + 1);
    let suite = || {
        let mut envoi = envoi.borrow_mut();
        envoi.parcours(vus.get());
        !envoi.perime()
    };
    let entrer = |dossier: &Entree| {
        if technique(dossier) {
            compter(&techniques);
            Entrer::Non
        } else if ne_se_montre_pas(dossier) {
            compter(&caches);
            Entrer::Non
        } else {
            Entrer::Maintenant
        }
    };
    let mut releve = Releve::default();
    let mut pris = 0;
    let mut rappel = |entree: Entree| {
        if !entree.est_dossier {
            compter(&vus);
            if entree.taille == 0 {
                return ControlFlow::Continue(());
            }
            if ne_se_montre_pas(&entree) {
                compter(&caches);
                return ControlFlow::Continue(());
            }
            if attr::dans_le_nuage(entree.attributs) {
                releve.sautes.nuage += 1;
                return ControlFlow::Continue(());
            }
        }
        // Le nom d'un dossier attend aussi, jusqu'à ce qu'il se lise.
        pris += cout(&entree.nom);
        if pris > memoire {
            releve.incomplet = true;
            return ControlFlow::Break(());
        }
        if !entree.est_dossier {
            releve.candidats.push(Candidat {
                taille: entree.taille,
                nom: entree.nom.into_boxed_os_str(),
            });
        }
        ControlFlow::Continue(())
    };
    let bilan = fouiller(&demande.dossier, usize::MAX, &suite, &entrer, &mut rappel)?;
    releve.fichiers = vus.get();
    releve.sautes.dossiers_illisibles = bilan.illisibles;
    releve.sautes.proteges = bilan.proteges;
    releve.sautes.dossiers_techniques = techniques.get();
    releve.sautes.caches = caches.get();
    let fichiers = releve.fichiers;
    envoi.borrow().dire(DesDoublons::Parcours { fichiers });
    Ok(releve)
}
