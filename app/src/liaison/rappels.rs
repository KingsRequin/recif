//! Les rappels de Slint, branchés sur la navigation de leur fenêtre.

mod ailleurs;
mod docker;
mod pages;
mod raccourcis;

use recif_core::assistants::Assistant;
use recif_core::disposition::Cote;
use recif_core::requete::Portee;
use recif_core::selection::Modificateurs;
use recif_core::vues::{MINI_MAX, MINI_MIN};
use recif_sys::clavier::touche_du_signe;
use recif_ui::{Boites, CoteUi, FenetrePrincipale, Panneaux, Rect};
use slint::ComponentHandle;

use super::actions::depuis_ui;
use super::avis::gardes;
use super::boites::{conflit, details, licences};
use super::depot::Zone;
use super::onglets::rouvrir_un_onglet;
use super::reglages::{self, assistant_de};
use super::vues::colonne_de;
use super::{FENETRES, Liaison, agir, cote_de, mise_a_jour, outils};
use crate::actions::Action;
use crate::clavier::{self, Touche};
use crate::exterieur::{self, Exterieur, Programme};
use crate::fenetre::appuis;
use crate::liste::{famille_filtree, genre_de};
use crate::raccourcis::{Frappe, en_cours};

/// Fait `action`, un geste dans le panneau `cote` de la fenêtre `numero`, si ce panneau est là : il
/// devient d'abord l'actif (R607). Rien si le nom en cours en face est refusé (R609).
fn agir_dans(numero: u64, cote: CoteUi, action: impl FnOnce(&mut Liaison) + 'static) {
    noter_de(numero, cote, |liaison, cote| {
        if liaison.activer_cote(cote) {
            action(liaison);
        }
    });
}

/// Fait `action` de ce que le panneau `cote` annonce de lui-même (ses mesures, ses zones, son
/// défilement), avec son côté : il peut ne pas être l'actif. Rien s'il n'est pas là : le composant
/// du second existe toujours, caché (R601), et annonce quand même.
fn noter_de(numero: u64, cote: CoteUi, action: impl FnOnce(&mut Liaison, Cote) + 'static) {
    let cote = cote_de(cote);
    agir(numero, move |liaison| {
        if liaison.nav.rangee(cote).is_some() {
            action(liaison, cote);
        }
    });
}

/// Branche les rappels de la fenêtre sur sa navigation.
pub(super) fn brancher_rappels(ui: &FenetrePrincipale, numero: u64) {
    brancher_la_fenetre(ui, numero);
    pages::brancher(ui, numero);
    ailleurs::brancher(ui, numero);
    docker::brancher(ui, numero);
    outils::brancher(ui, numero);
    brancher_les_panneaux(&ui.global::<Panneaux>(), numero);
    ui.invoke_annoncer_depots();
}

/// Ce que dit `lire` de la fenêtre `numero` telle qu'elle est ; `None` si elle est partie ou qu'elle travaille.
fn lire<R>(numero: u64, lire: impl FnOnce(&Liaison) -> R) -> Option<R> {
    let partage = FENETRES.with(|r| r.borrow().trouver(numero))?;
    let liaison = partage.try_borrow().ok()?;
    Some(lire(&liaison))
}

/// Vrai si `touche` agit dans la fenêtre `numero` telle qu'elle est ; sinon elle reste à Slint : Tab sans
/// second panneau (le focus passe au suivant), Échap sans recherche ouverte ni question de Docker qui se prépare, Alt+Maj+flèche hors d'une page
/// (l'onglet navigue, comme sans Maj), et un caractère fait avec
/// AltGr (R837), que Slint 1.19.1 rend sans dire Ctrl ni Alt.
fn agit(numero: u64, touche: Touche) -> bool {
    let dans_la_fenetre = |test: fn(&Liaison) -> bool| lire(numero, test) == Some(true);
    match touche {
        Touche::AutrePanneau => dans_la_fenetre(|l| l.nav.double()),
        Touche::FermerRecherche => {
            dans_la_fenetre(|l| l.nav.panneau().recherche().is_some() || l.prepare_une_question())
        }
        Touche::Ranger { .. } => dans_la_fenetre(|l| l.nav.panneau().page_de_la_liste().is_some()),
        Touche::Ecrire(_) => !exterieur::avec(Exterieur::alt_tenu),
        _ => true,
    }
}

/// Un rang venu de Slint ; `None` s'il est négatif (aucun).
fn rang(i: i32) -> Option<usize> {
    usize::try_from(i).ok()
}

/// Ce qui n'existe qu'une fois dans la fenêtre : le clavier de la liste, les menus, les actions,
/// la confirmation, la barre latérale.
fn brancher_la_fenetre(ui: &FenetrePrincipale, numero: u64) {
    // Les boutons des assistants de la barre du haut : l'action, avec sa règle de cible (R176).
    ui.on_ouvrir_l_assistant(move |assistant| {
        let action = Action::d_un_assistant(assistant_de(assistant));
        agir(numero, move |l| l.action(action));
    });
    reglages::brancher(ui, numero);
    raccourcis::brancher(ui, numero);

    // Une touche se décide tout de suite (Slint attend la réponse), puis s'applique quand la
    // fenêtre est libre.
    ui.on_touche_liste(move |texte, ctrl, maj, alt, champ, repetee| {
        let frappe = Frappe {
            texte: &texte,
            ctrl,
            maj,
            alt,
        };
        let Some(touche) = clavier::touche(frappe, champ, &en_cours(), touche_du_signe) else {
            return false;
        };
        if !agit(numero, touche) {
            return false;
        }
        // Tenue, seuls un déplacement et un caractère agissent encore ; les autres restent prises, sans
        // effet.
        if !repetee || touche.se_repete() {
            agir(numero, move |l| l.touche(touche.repetee(repetee)));
        }
        true
    });

    // La boîte ouverte.
    let boites = ui.global::<Boites>();
    boites.on_confirmer(move || agir(numero, |l| l.confirmer()));
    boites.on_renoncer(move || agir(numero, |l| l.renoncer()));
    conflit::brancher(ui, numero);
    details::brancher(ui, numero);
    licences::brancher(ui, numero);
    mise_a_jour::brancher(ui, numero);
    boites.on_choisir(move |i| agir(numero, move |l| l.choisir_dans_la_boite(i as usize)));

    // Les actions : un bouton de la barre du bas ou une ligne du menu d'actions.
    ui.on_choisir_action(move |action| agir(numero, move |l| l.choisir_action(action)));
    ui.on_choisir_option(move |i| {
        if let Some(i) = rang(i) {
            agir(numero, move |l| l.choisir_une_option(i));
        }
    });
    ui.on_ouvrir_plus(move |x, y| agir(numero, move |l| l.ouvrir_plus(x, y)));
    ui.on_fermer_menu_actions(move || agir(numero, |l| l.fermer_menu_actions()));
    ui.on_deplacer_menu_actions(move |depart, sens| {
        agir(numero, move |l| l.deplacer_menu_actions(depart, sens));
    });
    ui.on_arreter_operation(move || agir(numero, |l| l.arreter_operation()));

    // Le menu du chemin.
    ui.on_choisir_menu(move |i| {
        if let Some(i) = rang(i) {
            agir(numero, move |l| l.faire(|n| n.choisir_menu(i)));
        }
    });
    ui.on_fermer_menu(move || agir(numero, |l| l.faire(|n| n.fermer_menu())));

    // La barre latérale : la replier, ses éléments, et leurs zones de dépôt.
    ui.on_basculer_barre(move || agir(numero, Liaison::basculer_la_barre));
    ui.on_ouvrir_favori(move |i, nouvel| {
        if let Some(i) = rang(i) {
            agir(numero, move |l| {
                let chemin = l.barre.chemin_du_favori(i).map(str::to_owned);
                l.ouvrir(chemin, nouvel);
            });
        }
    });
    ui.on_ouvrir_disque(move |i, nouvel| {
        if let Some(i) = rang(i) {
            agir(numero, move |l| {
                let chemin = l.barre.chemin_du_disque(i);
                l.ouvrir(chemin, nouvel);
            });
        }
    });
    let zone_rangee = |genre: fn(usize) -> Zone| {
        move |i: i32, r| {
            if let Some(i) = rang(i) {
                agir(numero, move |l| l.poser_zone_de_depot(genre(i), r));
            }
        }
    };
    ui.on_zone_favori(zone_rangee(Zone::Favori));
    ui.on_zone_disque(zone_rangee(Zone::Disque));
}

/// Ce qui vient d'un des panneaux, son côté en premier.
fn brancher_les_panneaux(p: &Panneaux, numero: u64) {
    // Un rappel sans argument : `$methode` sur la navigation, puis l'état est montré.
    macro_rules! sur {
        ($on:ident, $methode:ident) => {
            p.$on(move |cote| agir_dans(numero, cote, |l| l.faire(|n| n.$methode())));
        };
    }
    sur!(on_nouvel_onglet, nouvel_onglet);
    sur!(on_onglet_suivant, onglet_suivant);
    sur!(on_onglet_precedent, onglet_precedent);
    sur!(on_precedent, precedent);
    sur!(on_suivant, suivant);
    sur!(on_parent, parent);
    sur!(on_saisir, saisir);

    // La bascule du coin.
    p.on_basculer_double(move || agir(numero, |l| l.touche(Touche::Double)));

    // Le pont ; ses envois sont des actions.
    p.on_echanger(move || agir(numero, Liaison::echanger));
    p.on_comparer(move || agir(numero, Liaison::basculer_la_comparaison));

    // Un appui là où rien d'autre ne le prend.
    p.on_prendre(move |cote| agir_dans(numero, cote, |_| {}));

    // Les onglets.
    p.on_activer_onglet(move |cote, i| {
        if let Some(i) = rang(i) {
            agir_dans(numero, cote, move |l| l.faire(|n| n.activer_onglet(i)));
        }
    });
    // Son côté est celui d'où il vient.
    p.on_rouvrir_onglet(move || rouvrir_un_onglet(numero));
    p.on_fermer_onglet(move |cote, i| {
        if let Some(i) = rang(i) {
            agir_dans(numero, cote, move |l| l.fermer_onglet(i));
        }
    });
    // Un onglet qu'on glisse n'active son panneau qu'une fois lâché.
    p.on_glisser_onglet(move |cote, i, x, y| {
        if let Some(i) = rang(i) {
            noter_de(numero, cote, move |l, cote| {
                l.glisser_l_onglet(cote, i, x, y);
            });
        }
    });
    p.on_lacher_onglet(move |x, y| agir(numero, move |l| l.lacher_l_onglet(x, y)));
    // Échap, pendant qu'un onglet se glisse ou qu'un rectangle se tire.
    p.on_annuler_geste(move || agir(numero, Liaison::annuler_le_geste));
    p.on_recouvrir(move |oui| agir(numero, move |l| l.recouvrir_les_listes(oui)));

    // La barre d'adresse.
    p.on_aller_segment(move |cote, i| {
        if let Some(i) = rang(i) {
            agir_dans(numero, cote, move |l| l.faire(|n| n.aller_segment(i)));
        }
    });
    p.on_derouler(move |cote, i, x| {
        if let Some(i) = rang(i) {
            agir_dans(numero, cote, move |l| l.faire(|n| n.derouler(i, x)));
        }
    });
    p.on_derouler_plis(move |cote, x| {
        agir_dans(numero, cote, move |l| l.faire(|n| n.derouler_plis(x)));
    });
    p.on_valider_saisie(move |cote, texte| {
        agir_dans(numero, cote, move |l| l.faire(|n| n.valider_saisie(&texte)));
    });
    // Aussi quand le focus quitte la saisie, pour un champ d'en face peut-être : elle n'active pas
    // son panneau. Quitté, il l'a déjà fermée.
    p.on_annuler_saisie(move |cote| {
        noter_de(numero, cote, |l, cote| {
            if cote == l.nav.actif() {
                l.faire(|n| n.annuler_saisie());
            }
        });
    });
    p.on_filtrer(move |cote, texte| {
        noter_de(numero, cote, move |l, cote| l.filtrer(cote, &texte));
    });
    p.on_chercher(move |cote, partout| agir_dans(numero, cote, move |l| l.chercher(partout)));
    p.on_changer_portee(move |cote, partout| {
        let portee = if partout {
            Portee::Partout
        } else {
            Portee::Ici
        };
        agir_dans(numero, cote, move |l| {
            l.affiner_la_recherche(|p| p.porter_la_recherche(portee));
        });
    });
    p.on_basculer_filtre(move |cote, famille| {
        if let Some(famille) = famille_filtree(famille) {
            agir_dans(numero, cote, move |l| {
                l.affiner_la_recherche(|p| p.basculer_le_filtre(famille));
            });
        }
    });
    p.on_lancer_everything(move |cote| agir_dans(numero, cote, Liaison::lancer_everything));
    p.on_fermer_recherche(move |cote| agir_dans(numero, cote, Liaison::fermer_la_recherche));
    p.on_recherche_descend(move |cote, ouvrir| {
        agir_dans(numero, cote, move |l| {
            l.descendre_dans_les_resultats(ouvrir)
        });
    });
    // Le focus arrivé dans la recherche ou la saisie d'un chemin : le nom se valide d'abord.
    p.on_saisie_prise(move |cote| noter_de(numero, cote, Liaison::prendre_par_le_champ));
    p.on_mesure_segment(move |cote, i, largeur| {
        if let Some(i) = rang(i) {
            noter_de(numero, cote, move |l, cote| {
                let changee = l.nav.mesure_segment(cote, i, largeur);
                l.mesure(changee);
            });
        }
    });
    p.on_mesure_chemin(move |cote, place| {
        noter_de(numero, cote, move |l, cote| {
            let changee = l.nav.mesure_chemin(cote, place);
            l.mesure(changee);
        });
    });

    // La liste.
    p.on_vue_changee(move |cote| noter_de(numero, cote, Liaison::vue_changee));
    p.on_pointeur_bouge(move |cote| noter_de(numero, cote, Liaison::pointeur_bouge));
    p.on_revoir(move |cote| noter_de(numero, cote, Liaison::revoir_la_ligne));
    p.on_tenir(move |cote, i| noter_de(numero, cote, move |l, cote| l.tenir(cote, i)));
    p.on_tirer(move |cote, tirage| {
        noter_de(numero, cote, move |l, cote| l.tirer(cote, &tirage));
    });
    p.on_changer_vue(move |cote, vue| {
        agir_dans(numero, cote, move |l| {
            l.changer_de_vue(l.nav.actif(), genre_de(vue));
        });
    });
    p.set_mini_min(i32::from(MINI_MIN));
    p.set_mini_max(i32::from(MINI_MAX));
    // La molette est un geste, pas une mesure : chacun de ses pas compte, même remis à plus tard. Elle
    // agit sous le pointeur, sans prendre le panneau, comme quand elle fait défiler.
    p.on_molette_taille(move |cote, delta| {
        noter_de(numero, cote, move |l, cote| {
            l.tourner_la_molette(cote, delta)
        });
    });
    p.on_regler_taille(move |cote, mini| {
        if let Ok(mini) = u16::try_from(mini) {
            agir_dans(numero, cote, move |l| {
                l.changer_de_taille(l.nav.actif(), mini)
            });
        }
    });
    p.on_trier(move |cote, colonne| {
        if let Some(colonne) = rang(colonne).and_then(colonne_de) {
            agir_dans(numero, cote, move |l| l.trier(l.nav.actif(), colonne));
        }
    });
    p.on_ouvrir_options(move |cote, droite, haut| {
        agir_dans(numero, cote, move |l| l.ouvrir_les_options(droite, haut));
    });
    p.on_ouvrir_tri(move |cote| agir_dans(numero, cote, Liaison::ouvrir_le_tri));
    p.on_cliquer_ligne(move |cote, i, ctrl, maj| {
        if let Some(i) = rang(i) {
            let m = Modificateurs { ctrl, maj };
            noter_de(numero, cote, move |l, cote| l.cliquer_la_ligne(cote, i, m));
        }
    });
    p.on_ouvrir_ligne(move |cote, i| {
        if let Some(i) = rang(i) {
            noter_de(numero, cote, move |l, cote| l.ouvrir_la_ligne(cote, i));
        }
    });
    // Le bouton d'une fiche : son dossier se lit tout de suite, avant que prendre le panneau ne valide un nom
    // et ne change la page.
    p.on_ouvrir_l_assistant_de_la_fiche(move |cote, i, assistant| {
        let dossier = rang(i)
            .and_then(|i| lire(numero, |l| l.dossier_de_la_fiche(cote_de(cote), i)).flatten());
        if let Some(dossier) = dossier {
            agir_dans(numero, cote, move |l| {
                l.lancer_programme(match assistant_de(assistant) {
                    Assistant::ClaudeCode => Programme::ClaudeCode(dossier),
                    Assistant::Codex => Programme::Codex(dossier),
                });
            });
        }
    });
    // De même, le bouton d'un jeu vise celui que l'on voyait.
    p.on_bouton_de_jeu(move |cote, i, bouton| {
        let jeu =
            rang(i).and_then(|i| lire(numero, |l| l.jeu_de_la_fiche(cote_de(cote), i)).flatten());
        if let Some(jeu) = jeu {
            agir_dans(numero, cote, move |l| l.bouton_de_jeu(&jeu, bouton));
        }
    });
    p.on_action_de_l_entete(move |cote, action| {
        if let Some(action) = depuis_ui(action) {
            agir_dans(numero, cote, move |l| l.action(action));
        }
    });
    // Le clic droit, au point de la fenêtre ; Maj tenue, le menu de Windows étendu.
    p.on_menu_ligne(move |cote, i, x, y, maj| {
        if let Some(i) = rang(i) {
            noter_de(numero, cote, move |l, cote| {
                l.menu_ligne(cote, i, x, y, maj)
            });
        }
    });
    p.on_menu_fond(move |cote, x, y, maj| {
        agir_dans(numero, cote, move |l| l.menu_fond(x, y, maj));
    });
    p.on_agir_sur_l_avis(move || agir(numero, Liaison::agir_sur_l_avis));
    p.on_fermer_l_avis(gardes::fermer);
    p.on_agir_sur_l_avis_garde(move |rang| {
        agir(numero, move |liaison| liaison.agir_sur_l_avis_garde(rang));
    });
    p.on_montrer_les_details(move || agir(numero, Liaison::montrer_les_details));
    // Le glisser sortant, parti d'une ligne au-delà du seuil (bouton gauche, ou droit).
    p.on_glisser_ligne(move |cote, i, droit| {
        let appui = appuis::numero();
        if let Some(i) = rang(i) {
            noter_de(numero, cote, move |l, cote| {
                l.glisser_ligne(cote, i, droit, appui);
            });
        }
    });
    // Le renommage sur place : Entrée et Échap dans son champ.
    p.on_valider_nom(move |cote, texte| {
        agir_dans(numero, cote, move |l| {
            l.valider_nom(&texte);
        });
    });
    p.on_abandonner_nom(move |cote| agir_dans(numero, cote, |l| l.abandonner_nom()));

    // Les zones de dépôt, annoncées par Slint quand elles changent. Celles de la liste existent
    // déjà : elles s'annoncent une fois ces rappels branchés.
    p.on_zone_lignes(move |cote, r| {
        noter_de(numero, cote, move |l, cote| {
            l.poser_zone_de_depot(Zone::Lignes(cote), r);
        });
    });
    p.on_zone_entete(move |cote, r| {
        noter_de(numero, cote, move |l, cote| {
            l.poser_zone_de_depot(Zone::Entete(cote), r);
        });
    });
    let zone_rangee = |genre: fn(Cote, usize) -> Zone| {
        move |cote, i, r: Rect| {
            if let Some(i) = rang(i) {
                noter_de(numero, cote, move |l, cote| {
                    l.poser_zone_de_depot(genre(cote, i), r);
                });
            }
        }
    };
    p.on_zone_onglet(zone_rangee(Zone::Onglet));
    p.on_zone_segment(zone_rangee(Zone::Segment));
}
