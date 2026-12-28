//! L'extérieur fictif d'un rendu, et ce que le scénario en règle.

use std::path::Path;
use std::rc::Rc;

use recif_core::assistants::Assistants;
use recif_core::entree::Entree;
use recif_core::requete::{Endroit, est_technique};
use recif_lien::pose::Etat as EtatDuLien;
use recif_lien::reglages::Lus;
use recif_sys::etiquettes::cible_de;
use recif_sys::operations::GARDE_DES_ESSAIS;
use recif_sys::temps::date_locale;

use super::essai::{DATE_FIXE, JOUR};
use super::reglages_communs;
use super::scenario::{self, Element, OperationsDuRendu, Scenario, Theme, dans};
use crate::actions::chantier::avec_chantier;
use crate::caches;
use crate::choix;
use crate::etiquettes;
use crate::exterieur::{self, Exterieur, Fictif, Muet, Operations};
use crate::jour;
use crate::maj;
use crate::navigation::dossier_de_depart;
use crate::ouvriers::abaisser_la_limite_a_plat;
use crate::ouvriers::recherche::Sans;
use crate::pages;
use crate::raccourcis;
use crate::reglages;

/// En secondes : les dates de Windows partent de 1601.
const DE_1601_A_1970: u64 = 11_644_473_600;

/// Les éléments du scénario, comme Everything les connaîtrait. Le dossier d'essai lui-même, sous
/// « AppData », n'en fait pas des éléments techniques.
fn indexes(lu: &Scenario, dossier: &Path) -> Result<Vec<Entree>, String> {
    let entree = |element: Element| {
        let secondes = DE_1601_A_1970 + DATE_FIXE.as_secs();
        let filetime = secondes.saturating_add_signed(element.decalage) * 10_000_000;
        let (modifie_ms, modifie) = date_locale(filetime);
        Entree {
            nom: dans(dossier, &element.chemin).into(),
            est_dossier: element.taille.is_none(),
            taille: element.taille.or(element.mesure).unwrap_or_default(),
            modifie_ms,
            modifie,
            attributs: element.attributs,
            endroit: if est_technique(&element.chemin) {
                Endroit::Technique
            } else {
                Endroit::default()
            },
            jete: None,
            recent: None,
            ailleurs: None,
        }
    };
    Ok(lu.elements()?.into_iter().map(entree).collect())
}

pub(super) fn fictif() -> Result<Rc<Fictif>, String> {
    exterieur::avec(Exterieur::fictif).ok_or_else(|| "l'extérieur du rendu n'est pas fictif".into())
}

/// Vrai tant qu'une vraie opération n'a pas fini : le geste suivant l'attend. Une opération simulée,
/// elle, n'est attendue par rien : un scénario peut la laisser en suspens.
pub(super) fn operation_reelle_en_cours() -> Result<bool, String> {
    let reelles = *fictif()?.operations.borrow() != Operations::Simulees;
    Ok(reelles && avec_chantier(|c| c.occupe()).unwrap_or(true))
}

/// Règle l'extérieur comme le veut `lu` ; ses vraies opérations ne sortent pas de `dossier`.
pub(super) fn regler_le_fictif(lu: &Scenario, dossier: &Path) -> Result<(), String> {
    if let Some(limite) = lu.limite_a_plat {
        abaisser_la_limite_a_plat(limite);
    }
    jour::fixer(JOUR);
    let texte = lu.reglages.as_deref().unwrap_or_default();
    match lu.origine {
        true => reglages::lire_un_texte(texte),
        false => reglages::lire_un_texte(&reglages_communs::completes(texte)),
    }
    raccourcis::dire_les_faux();
    caches::montrer(reglages::avec(|r| r.voir_caches));
    let fictif = fictif()?;
    fictif.animations.set(lu.animations);
    fictif.applis_en_clair.set(lu.theme == Theme::Clair);
    if let Some(nombre) = lu.disques {
        fictif.avoir_des_disques(nombre);
    }
    fictif.lieux.avec_adb(!lu.sans_adb);
    if lu.everything {
        fictif.indexes.replace(indexes(lu, dossier)?);
        fictif.trouves_au_plus.set(lu.trouves_au_plus);
    }
    (fictif.sans_everything).set(lu.sans_everything.map(Sans::from));
    fictif.lien.set(lu.lien.map(EtatDuLien::from));
    fictif.lien_en_panne.set(lu.lien_en_panne);
    fictif.reglages.en_panne.set(lu.lien_en_panne);
    let installes = scenario::assistants(lu.installes.as_deref());
    fictif.reglages.sur_ce_pc.set(installes);
    let lus = Lus {
        voulus: scenario::assistants(lu.assistants.as_deref()),
        installes,
        au_clic_droit: Assistants::TOUS,
        ..Lus::default()
    };
    fictif.reglages.ecrits.set(lus);
    choix::poser(lus);
    fictif.reglages.soundboard.set(lu.soundboard);
    choix::poser_soundboard(lu.soundboard);
    fictif.reglages.vscode.set(!lu.sans_vscode);
    choix::poser_vscode(!lu.sans_vscode);
    fictif.reglages.terminal.set(!lu.sans_terminal);
    choix::poser_terminal(!lu.sans_terminal);
    if let Some(mise_a_jour) = &lu.mise_a_jour {
        maj::poser(mise_a_jour.into());
    }
    // Un seul rendu par processus : le texte peut rester.
    let licences = lu.licences.clone().map(|texte| &*texte.leak());
    fictif.licences.set(licences);
    (fictif.retenir_les_recherches).set(lu.recherches_retenues);
    (fictif.retenir_les_relectures).set(lu.relectures_retenues);
    pages::changer(|pages| lu.remplir_les_pages(dossier, pages))
        .map_err(|_| "les pages ne sont pas lues")??;
    fictif
        .partages
        .replace(lu.partages.iter().map(Into::into).collect());
    lu.poser_les_hotes(&fictif.lieux, dossier)?;
    let montre = lu.montre.clone();
    (fictif.montre).replace(montre.map(|invente| (dossier.to_path_buf(), invente)));
    let fichier = lu.fichier_des_serveurs.as_ref();
    (fictif.fichier_des_serveurs).replace(fichier.map(|nom| dossier.join(nom)));
    if lu.a_des_contenus() {
        fictif.local.replace(Some(dossier.join("local")));
    }
    fictif.lieux.jamais_sur_ce_fil();
    lu.remplir_la_corbeille(dossier, &fictif.fausse_corbeille)?;
    fictif.presents.borrow_mut().extend(lu.poser_les_recents());
    if !lu.depart_absent {
        let depart = dossier_de_depart(None);
        let dossier = Entree {
            nom: depart.file_name().unwrap_or_default().into(),
            est_dossier: true,
            ..Entree::default()
        };
        fictif.presents.borrow_mut().insert(depart, dossier);
    }
    fictif.jeux.resultat.borrow_mut().trouvaille = lu.trouvaille(dossier)?;
    fictif.jeux.retenir.set(lu.recherche_de_jeux_retenue);
    for (chemin, couleur) in lu.etiquetes()? {
        let cible = cible_de(&dossier.join(&chemin))
            .map_err(|e| format!("étiquette de « {} » : {e}", chemin.display()))?;
        etiquettes::poser(&[cible], Some(couleur))
            .map_err(|_| "les étiquettes ne sont pas lues")?;
    }
    let muet = lu
        .muet
        .as_ref()
        .map(|nom| Muet::nouveau(dans(dossier, nom)));
    fictif.muet.replace(muet);
    (fictif.retenir).set(lu.operations == OperationsDuRendu::Retenues);
    if lu.operations == OperationsDuRendu::Reelles {
        if !GARDE_DES_ESSAIS {
            return Err("operations = \"reelles\" : sous cargo test seulement".into());
        }
        let racine = dossier.to_path_buf();
        fictif.operations.replace(Operations::Reelles { racine });
    }
    Ok(())
}
