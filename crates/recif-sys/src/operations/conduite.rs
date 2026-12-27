//! La conduite d'une opération sur son fil : l'opération de Windows, ou plusieurs qui se suivent (`vagues.rs`), puis ce
//! que Récif range derrière elles.

use std::ffi::c_void;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;

use recif_core::annulation::Faite;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::UI::Shell::{
    FILEOPERATION_FLAGS, FileOperation, IFileOperation, IFileOperationProgressSink,
};
use windows_core::ComObject;

use super::bilan::{dossier_non_vide, erreur_interne, nom_change_contenu};
use super::mise_en_file::{MiseEnFile, Suivi, element_du_shell};
use super::puits::{Puits, chemin_de, est_un_arret};
use super::rappel::Rappel;
use super::recolte::{Recolte, Sorte, Trace};
#[cfg(test)]
use super::reglages_d_essai;
use super::vagues::Vagues;
use super::{Annulation, Bilan, Demande, Options, corbeille, lot, trace};
use crate::corbeille::sans_corbeille;
use crate::disques::genre_du_lecteur;
use crate::erreurs::message_de_windows;
use crate::incidents;
use crate::liste::{chemin_etendu, nom_change_dans};

/// Mène l'opération sur ce fil (COM en STA) et rend son bilan. Si elle n'a pas tout fait, le disque dit
/// ce qui n'est pas parti : les événements de Windows annoncent un dossier avant son contenu.
pub(super) fn executer(
    demande: &Demande,
    options: &Options,
    drapeaux: FILEOPERATION_FLAGS,
    annulation: Annulation,
    rappel: Rc<Rappel>,
) -> Bilan {
    if let Some(bilan) = lot::mener_un_lot(demande, options, drapeaux, &annulation, &rappel) {
        return bilan;
    }
    let mut bilan = operer(demande, options, drapeaux, annulation, rappel);
    let tout_fait = !bilan.annulee && bilan.erreurs.is_empty() && bilan.sautes + bilan.tus == 0;
    if !tout_fait {
        bilan.restes = trace::restes(demande, bilan.faite.as_ref());
    }
    bilan.repris = trace::repris(demande, &bilan, tout_fait);
    if let Some(Faite::Restauration { paires }) = &bilan.faite {
        let mut arrivees = paires.iter().map(|(_, arrivee)| arrivee);
        bilan.sans_retour = arrivees.any(|a| sans_corbeille(a, genre_du_lecteur));
    }
    bilan
}

/// Le bilan de l'opération, d'après les seuls événements de Windows.
fn operer(
    demande: &Demande,
    options: &Options,
    drapeaux: FILEOPERATION_FLAGS,
    annulation: Annulation,
    rappel: Rc<Rappel>,
) -> Bilan {
    let puits = Puits::new(Recolte::new(Sorte::de(demande)), annulation, rappel);
    let puits = puits
        .corbeille_ou_rien(options.corbeille_ou_rien)
        .garants(options.garants.clone());
    let puits = ComObject::new(puits);
    let vagues = Vagues::de(demande, |c| trace::trace(c) == Some(Trace::Dossier));
    let mut suivi = Suivi::default();
    // Chaque étage voit sur le disque ce que le précédent a fait.
    let nombre = vagues.etages.len();
    for (rang, etage) in vagues.etages.iter().enumerate() {
        puits.a_l_etage(rang, nombre);
        let mise = |file: &mut MiseEnFile| file.remplir(demande, etage, &vagues);
        if !mener(options, drapeaux, &puits, &mut suivi, mise) {
            break;
        }
    }
    let Suivi { jetes, liens, .. } = suivi;

    // Les dossiers recréés pour un déplacement qui n'a pas eu lieu (opération arrêtée ou en
    // échec) sont restés vides : Récif les retire, du plus profond au moins profond. Un
    // dossier où quelque chose est arrivé n'est pas vide, `remove_dir` le laisse (R249).
    for dossier in puits.refaits().iter().rev() {
        // Non vide : un élément y est arrivé, il reste, sans rien dire. Un refus ou un partage
        // qui hoquette laisse un dossier vide : une ligne au journal.
        if let Err(e) = fs::remove_dir(chemin_etendu(dossier))
            && !dossier_non_vide(&e)
        {
            // Sans son nom : il vient le plus souvent de la corbeille.
            incidents::signaler(format_args!(
                "Un dossier recréé n'a pas pu être retiré : {e}"
            ));
        }
    }

    // Restauré, déplacé ou effacé, un contenu `$R…` laisse sa fiche `$I…` dans la corbeille : Récif
    // l'efface, une fois le contenu parti (voir `trace::disparu`). Une fiche seule ne montre rien : ce qui a
    // été fait l'est, et le bilan ne change pas.
    for inscription in jetes {
        if trace::disparu(&inscription.contenu)
            && let Err(e) = corbeille::effacer_la_fiche(&inscription.fiche)
        {
            incidents::signaler(format_args!(
                "La fiche d'un élément sorti de la corbeille n'a pas pu être effacée : {e}"
            ));
        }
    }
    if let Demande::Copier { .. } = demande {
        // Arrêtée, elle ne dit pas ce qui manque.
        if !puits.recolte().est_annulee() {
            // Déjà à l'arrivée, un lien a sa propre erreur.
            let manquants = liens.iter().filter(|lien| !puits.a_rate(lien)).count();
            puits.recolte().liens_non_copies(manquants);
        }
    } else {
        let perdus = liens.iter().filter(|lien| trace::disparu(lien)).count();
        puits.recolte().liens_perdus(perdus);
    }
    if let Demande::Supprimer { cibles } = demande
        && !puits.a_arrete()
        && !puits.recolte().est_annulee()
    {
        dire_les_noms_restes(&puits, cibles);
    }
    puits.prendre().bilan()
}

/// Chaque dossier de `cibles` que Windows n'a pas su effacer à cause d'un nom qu'il change : le bilan le dit, au lieu
/// de « a » introuvable.
fn dire_les_noms_restes(puits: &Puits, cibles: &[PathBuf]) {
    for cible in cibles {
        // Un lien ne contient rien.
        let dossier = fs::symlink_metadata(chemin_etendu(cible)).is_ok_and(|vu| vu.is_dir());
        if !dossier {
            continue;
        }
        let Some(element) = element_du_shell(cible).and_then(|element| chemin_de(&element)) else {
            continue;
        };
        // Refusé à la mise en file, il a déjà son erreur.
        if !puits.est_sommet(Some(&element)) {
            continue;
        }
        if let Some(nom) = nom_change_dans(cible, &|| !puits.arret_demande(), &mut |_| {}) {
            let erreur = nom_change_contenu(&puits.nom_a_dire(cible), "contient encore", &nom);
            puits.recolte().dire_a_la_place(&element, erreur);
        }
    }
}

/// Mène une opération de Windows, que `mise` remplit. Faux si rien ne doit la suivre : elle a été arrêtée, ou n'a pas
/// pu commencer.
pub(super) fn mener(
    options: &Options,
    drapeaux: FILEOPERATION_FLAGS,
    puits: &ComObject<Puits>,
    suivi: &mut Suivi,
    mise: impl FnOnce(&mut MiseEnFile),
) -> bool {
    let operation = match preparer(options, drapeaux) {
        Ok(operation) => operation,
        Err(e) => {
            puits.recolte().erreur(format!(
                "Windows n'a pas pu préparer l'opération : {}",
                message_de_windows(e.code())
            ));
            return false;
        }
    };
    let interface: IFileOperationProgressSink = puits.to_interface();
    // SAFETY: `operation` et `interface` sont valides ; le puits vit au moins jusqu'à
    // `Unadvise` (la `ComObject` le garde).
    let abonnement = match unsafe { operation.Advise(&interface) } {
        Ok(abonnement) => abonnement,
        Err(e) => {
            puits.recolte().erreur(format!(
                "Windows n'a pas pu suivre l'opération : {}",
                message_de_windows(e.code())
            ));
            return false;
        }
    };

    // Celles des étages d'avant ne disent rien de celui-ci.
    let erreurs_d_avant = puits.recolte().nombre_d_erreurs();
    let mut file = MiseEnFile {
        operation: &operation,
        puits,
        racine: options.racine.as_deref(),
        en_deux: &options.en_deux,
        nombre: 0,
        suivi,
    };
    mise(&mut file);
    let nombre = file.nombre;
    // Arrêtée pendant la mise en file, rien ne commence.
    let mut continuer = !puits.recolte().est_annulee();

    if nombre > 0 && continuer {
        puits.debuter(nombre);
        #[cfg(test)]
        reglages_d_essai::paniquer_si(reglages_d_essai::Endroit::AvantLOperation);
        // SAFETY: l'opération est préparée sur ce fil STA, qui pompe ses messages pendant
        // l'appel (le puits n'est appelé que sur ce fil).
        let fin = unsafe { operation.PerformOperations() };
        let panique = puits.panique();
        let arretee = puits.a_arrete();
        let mut recolte = puits.recolte();
        // Une panique dans un événement a arrêté l'opération : ce qui est fait reste dans le
        // bilan, et l'erreur interne y est dite. Ce n'est pas un arrêt voulu : `annulee` reste
        // faux, l'appli dit l'erreur et non « arrêtée ». De même après un refus du puits.
        let arret_sur_erreur = panique.is_some() || puits.a_refuse();
        if let Some(message) = panique {
            recolte.erreur(erreur_interne(&message));
        }
        // Un arrêt (par le puits, ou par « Annuler » dans une boîte de Windows) rend
        // ERROR_CANCELLED ou COPYENGINE_E_USER_CANCELLED, sauf avant le premier élément : le puits
        // s'en souvient. `GetAnyOperationsAborted` n'en dit rien de sûr : un arrêt par le puits ne
        // le lève pas, un simple échec le lève (`FOF_NOERRORUI`).
        match fin {
            Ok(()) if arretee && !arret_sur_erreur => recolte.annuler(),
            Err(e) if est_un_arret(e.code()) && !arret_sur_erreur => recolte.annuler(),
            Err(e) if recolte.nombre_d_erreurs() == erreurs_d_avant => recolte.erreur(format!(
                "L'opération a échoué : {}",
                message_de_windows(e.code())
            )),
            _ => {}
        }
        continuer = !recolte.est_annulee() && !arretee && !arret_sur_erreur;
    }
    // SAFETY: désabonne le puits abonné plus haut.
    let _ = unsafe { operation.Unadvise(abonnement) };
    continuer
}

/// L'opération de Windows, ses drapeaux posés, et sa fenêtre propriétaire s'il y en a une.
pub(super) fn preparer(
    options: &Options,
    drapeaux: FILEOPERATION_FLAGS,
) -> windows_core::Result<IFileOperation> {
    // SAFETY: COM est initialisé en STA sur ce fil ; la fenêtre propriétaire est donnée par
    // l'appelant, et Windows ne s'en sert que pour ses boîtes.
    unsafe {
        let operation: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        operation.SetOperationFlags(drapeaux)?;
        if let Some(fenetre) = options.proprietaire {
            operation.SetOwnerWindow(HWND(fenetre as *mut c_void))?;
        }
        Ok(operation)
    }
}
