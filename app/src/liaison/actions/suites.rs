//! Les suites du chantier, remises aux fenêtres et à l'appli.

use std::path::PathBuf;
use std::rc::Rc;

use recif_core::noms_suivis::Deplacements;

use super::page;
use super::tours::{self, Sort};
use crate::actions::chantier::{Suite, avec_chantier};
use crate::ailleurs::noter_les_occupes;
use crate::ailleurs::ouverts::suivre_les_renommages;
use crate::incidents::sur_la_boucle;
use crate::liaison::ailleurs::ouvrir;
use crate::liaison::avis::gardes::{garder, suivre_les_partis};
use crate::liaison::avis::{dire_a, dire_l_arrivee, promettre};
use crate::liaison::resultats::perdre_partout;
use crate::liaison::{Liaison, a_chaque_fenetre, agir, mise_a_jour, outils, reprendre_apres};
use crate::panneau::{deja_suivis, noter_une_operation};
use crate::{etiquettes, onglets_fermes, pages, recents, reglages, vie, vues};

/// Remet chaque suite à sa fenêtre (avis, choix, progression), à toutes (déplacements, coupés)
/// ou à l'appli (occupation). Les déplacements qui se suivent sont ceux d'une même opération : ils vont
/// ensemble à chaque fenêtre, d'un bloc, avant la suite qui vient après eux : deux éléments peuvent y
/// échanger leurs noms, et chaque onglet ne fait relire son chemin réel qu'une fois. L'avis d'une
/// fenêtre fermée entre-temps va à une autre fenêtre montrée, sinon au journal. Puis les actions
/// possibles de chaque fenêtre se remettent à jour : le chantier a pu changer ce qui s'annule, ce qui
/// est en cours ou le presse-papiers. Un gros lot se partage entre plusieurs tours de la boucle
/// ([`tours`]).
pub(crate) fn appliquer(suites: Vec<Suite>) {
    if suites.is_empty() {
        return;
    }
    match tours::recevoir(suites) {
        Sort::Maintenant(suites) => appliquer_ensemble(suites),
        Sort::DemanderUnTour => demander_un_tour(),
        Sort::Garde => {}
    }
}

fn demander_un_tour() {
    sur_la_boucle(
        || "la suite d'un gros lot",
        || {
            let (suites, encore) = tours::prendre_un_tour();
            // Demandé d'abord : ce que ces suites font naître passe derrière.
            if encore {
                demander_un_tour();
            }
            appliquer_ensemble(suites);
        },
    );
}

/// Vrai si des suites attendent leur tour.
pub(crate) fn suites_en_attente() -> bool {
    tours::en_attente()
}

/// Applique tout ce qui attend son tour, d'un bloc : l'appli s'arrête, et ce qu'elle retient doit suivre les
/// déplacements déjà faits. À appeler sans rien tenir de la vie de l'appli, qui les suit aussi.
pub(crate) fn appliquer_ce_qui_attend() {
    let suites = tours::tout_prendre();
    if !suites.is_empty() {
        appliquer_ensemble(suites);
    }
}

fn appliquer_ensemble(suites: Vec<Suite>) {
    let mut deplacements = Vec::new();
    for suite in suites {
        if !matches!(suite, Suite::Deplace { .. }) {
            suivre_les_deplacements(&mut deplacements);
        }
        match suite {
            Suite::Avis { fenetre, texte } => dire_a(fenetre, texte),
            Suite::Arrivee {
                fenetre,
                avis,
                annulable,
            } => dire_l_arrivee(fenetre, avis, annulable),
            Suite::Manque { fenetre, manque } => garder(fenetre, manque),
            Suite::Promesse {
                fenetre,
                promesse,
                sinon,
            } => promettre(fenetre, promesse, sinon),
            Suite::Progression { fenetre } => agir(fenetre, Liaison::montrer_operation),
            Suite::Choisir {
                fenetre,
                chemins,
                renommer,
                lancee,
            } => agir(fenetre, move |liaison| {
                liaison.choisir_a_l_arrivee(&chemins, renommer, lancee);
            }),
            Suite::Copie {
                fenetre,
                numero,
                fin,
            } => ouvrir::finir(fenetre, numero, *fin),
            Suite::HoteChange(change) => {
                suivre_les_partis(change.effaces());
                suivre_les_renommages(change.renommes());
                a_chaque_fenetre(move |liaison| {
                    if liaison.nav.relire_l_hote(&change) {
                        liaison.montrer_les_panneaux();
                    }
                });
            }
            Suite::ChoisirAilleurs {
                fenetre,
                lieux,
                renommer,
                lancee,
            } => agir(fenetre, move |liaison| {
                liaison.choisir_ailleurs(&lieux, renommer, lancee);
            }),
            Suite::Deplace { ancien, nouveau } => deplacements.push((ancien, nouveau)),
            Suite::Disparus { chemins } => perdre_partout(chemins),
            Suite::Touches { chemins } => {
                noter_une_operation();
                a_chaque_fenetre(move |liaison| {
                    liaison.nav.relire_ces_resultats(&chemins);
                    liaison.nav.mesurer_apres_une_operation();
                });
            }
            Suite::NomPris {
                fenetre,
                chemin,
                nom,
            } => agir(fenetre, move |liaison| {
                liaison.reprendre_un_nom(&chemin, &nom)
            }),
            Suite::DefaireSurLaPage {
                fenetre,
                rang,
                geste,
            } => page::defaire(fenetre, rang, geste),
            Suite::DefaireSurLesEtiquettes {
                fenetre,
                rang,
                retrait,
            } => outils::etiquettes::defaire(fenetre, rang, retrait),
            Suite::Question { fenetre, question } => outils::archives::demander(fenetre, question),
            Suite::QuestionRetiree { fenetre, operation } => {
                outils::archives::retirer(fenetre, operation);
            }
            Suite::Coupes => a_chaque_fenetre(|liaison| liaison.redessiner_les_listes()),
            Suite::Occupation => vie::suivre_le_chantier(),
            Suite::Reprise { operation } => reprendre_apres(operation),
            Suite::Doublons {
                fenetre,
                marque,
                quoi,
            } => agir(fenetre, move |liaison| {
                outils::doublons::suivre_les_jetes(liaison, marque, quoi);
            }),
            Suite::FinDeDepot { fin, effet } => fin.appeler(effet),
        }
    }
    suivre_les_deplacements(&mut deplacements);
    rafraichir_les_actions();
    suivre_les_hotes_occupes();
    mise_a_jour::regarder();
}

/// L'aperçu et les miniatures d'un téléphone attendent la fin de ce qui s'y copie, ou s'y prépare.
pub(crate) fn suivre_les_hotes_occupes() {
    let occupes = avec_chantier(|chantier| chantier.hotes_occupes());
    if occupes.is_some_and(noter_les_occupes) {
        a_chaque_fenetre(Liaison::suivre_les_hotes_occupes);
    }
}

/// Remet les déplacements amassés, d'un coup, aux affichages retenus, aux pages, aux favoris, aux étiquettes, à
/// l'historique, aux onglets fermés, aux fenêtres qui attendent de s'ouvrir et à chaque fenêtre, et vide l'amas.
fn suivre_les_deplacements(deplacements: &mut Vec<(PathBuf, PathBuf)>) {
    if deplacements.is_empty() {
        return;
    }
    let suivis = Rc::new(Deplacements::de(std::mem::take(deplacements)));
    vues::deplaces_ensemble(&suivis);
    deja_suivis(&suivis);
    pages::chemins_deplaces(&suivis);
    reglages::chemins_deplaces(&suivis);
    etiquettes::chemins_deplaces(&suivis);
    recents::chemins_deplaces(&suivis);
    onglets_fermes::chemins_deplaces(&suivis);
    vie::chemins_deplaces(Rc::clone(&suivis));
    a_chaque_fenetre(move |liaison| liaison.chemins_deplaces(&suivis));
}

/// Les actions possibles de chaque fenêtre (boutons, menu ouvert), et ce que son avis promet de Ctrl+Z : le
/// presse-papiers, le journal d'annulation et les opérations sont communs à toutes.
pub(in crate::liaison) fn rafraichir_les_actions() {
    a_chaque_fenetre(|liaison| {
        liaison.montrer_actions();
        liaison.corriger_l_avis();
        outils::doublons::corriger_la_promesse(liaison);
    });
}
