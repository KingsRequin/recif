//! La liaison d'une fenêtre avec Slint : elle montre l'état de sa [`Navigation`] dans les
//! modèles et propriétés de la fenêtre, et lui transmet les rappels de Slint.
//!
//! Chaque fenêtre a un numéro, pris dans le registre du fil de l'interface. Ce qui revient hors d'un rappel de
//! Slint (réponse d'un ouvrier, minuteur, bouton de la souris) porte ce numéro et ne retrouve que sa fenêtre.
//! Un rappel qui arrive pendant qu'elle travaille attend le tour suivant de la boucle (voir [`agir`]).
//!
//! Ce que la fenêtre montre est dans `montrer.rs` et, pour un panneau, `vue.rs` ; les deux
//! panneaux, leur place et l'actif dans `panneaux.rs`, le pont entre eux dans `pont.rs` et
//! `comparaison.rs`, leurs onglets dans `onglets.rs` et `onglet_glisse.rs`, le rectangle de sélection dans
//! `rectangle.rs`, l'élément que vise un geste dans `lignes.rs`, la corbeille dans `corbeille.rs`, la recherche
//! dans `recherche.rs` et `note.rs` ; les rappels de Slint dans `rappels.rs`, le dépôt dans `depot/`, l'aperçu
//! dans `apercu.rs` et `en_grand.rs` ; les volumes qui vont et viennent dans `volumes.rs` ; ce qu'elle attend
//! encore, dans `attentes.rs`, et ce qu'ils lui rapportent, dans `reception.rs` ; ce que la session en retient, dans
//! `session.rs`.

mod a_plat;
pub(crate) mod actions;
mod ailleurs;
mod apercu;
mod attentes;
mod avis;
mod boites;
mod comparaison;
mod corbeille;
pub(crate) mod depot;
mod docker;
mod en_grand;
#[cfg(test)]
pub(crate) mod essais;
mod lignes;
mod menus;
mod mise_a_jour;
mod montrer;
mod note;
mod onglet_glisse;
mod onglets;
pub(crate) mod outils;
pub(crate) mod pages;
mod panneaux;
mod pont;
mod rappels;
pub(crate) mod recents;
mod reception;
pub mod recherche;
mod rectangle;
mod regard;
pub(crate) mod reglages;
mod renommage;
mod resultats;
mod sejour;
mod session;
mod volumes;
mod vue;
mod vues;

use std::cell::{Cell, RefCell};
use std::panic::Location;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use recif_apercu::office::EvenementOffice;
use recif_apercu::video::EvenementLecteur;
use recif_core::disposition::Cote;
use recif_sys::chrome::Sens;
use recif_ui::{
    ApercuUi, Boites, FenetrePrincipale, LigneAction, LigneMenu, LigneOption, ReglagesUi,
};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::actions::Action;
use crate::actions::chantier::chantier_libre;
use crate::apercu::Apercu;
use crate::barre_laterale::BarreLaterale;
use crate::clavier::Touche;
use crate::essai::arrets;
use crate::exterieur::{self, Exterieur};
use crate::incidents;
use crate::navigation::decrit::Depart;
use crate::navigation::{Navigation, Poste};
use crate::onglets_fermes;
use crate::ouvriers::Retour;
use crate::registre::Registre;
use crate::vie::{self, relais};
pub use apercu::finir;
use apercu::{PanneauApercu, brancher_l_apercu};
pub(crate) use apercu::{lacher_avant, reprendre_apres};
pub(crate) use attentes::rang_du_chemin;
pub use attentes::{
    PageVue, au_repos, ce_qui_la_retient, course_de_la_liste, dossier_en_erreur, elements_places,
    images_en_attente, lignes_du_panneau_actif, page_vue, places_par_panneau,
};
use avis::AvisMontre;
pub use avis::gardes::{
    dire_les_restes, garder, proposer_le_renvoi, renvoyer_sans_clic, retirer_le_renvoi,
};
pub(crate) use avis::offrir_les_nouveautes;
pub use avis::{a_la_suite, dire, dire_a_la_suite, dire_ou_l_on_est};
use boites::Boite;
use comparaison::Comparaison;
use depot::ZonesDepot;
use docker::question::QuestionEnAttente;
use en_grand::brancher_la_vue_en_grand;
use menus::MenuOuvert;
pub(crate) use mise_a_jour::{mise_a_jour_changee, regarder as regarder_la_mise_a_jour};
use onglet_glisse::Glisse;
pub use onglets::{
    OngletMontre, choisir_d_ailleurs, onglet_montre, ouvrir_d_ailleurs, rendre_l_onglet,
};
pub use pages::ouvrir_une_page;
use panneaux::{Disposes, OngletsDuPanneau};
use rappels::brancher_rappels;
use reception::Message;
use recherche::AppelDuChamp;
use regard::Regard;
use sejour::Sejour;
pub use session::retenue;
use volumes::ecouter_les_volumes;
use vue::VuePanneau;
pub(crate) use vue::{cote_de, cote_ui};
pub use vues::{Reglage, regler_l_affichage, vue_montree};

thread_local! {
    /// Les fenêtres du fil de l'interface.
    static FENETRES: RefCell<Registre<Liaison>> = RefCell::new(Registre::default());
}

/// Un numéro neuf pour une fenêtre à créer : ses rappels le capturent avant sa naissance.
pub fn reserver() -> u64 {
    FENETRES.with(|r| r.borrow_mut().reserver())
}

/// Branche la navigation de la fenêtre `numero` (pris par [`reserver`]), avec un onglet sur le
/// dossier de `depart`, ou ceux qu'il décrit, l'aperçu ouvert ou fermé (R264). Le `Rc` rendu la
/// garde en vie : à garder tant que la fenêtre vit.
pub fn brancher(
    numero: u64,
    ui: &FenetrePrincipale,
    depart: &Depart,
    apercu_ouvert: bool,
) -> Rc<RefCell<Liaison>> {
    // Les ouvriers postent sans jamais attendre le fil de l'interface (R13).
    let poster: Retour<Message> = Arc::new(move |message| {
        incidents::sur_la_boucle(
            || format!("une nouvelle d'un ouvrier de la fenêtre {numero}"),
            move || agir(numero, move |liaison| liaison.recevoir(message)),
        );
    });
    let poste: Poste = {
        let poster = poster.clone();
        Arc::new(move |evenement| poster(Message::Navigation(evenement)))
    };
    let barre = {
        let poster = poster.clone();
        BarreLaterale::nouvelle(ui, Arc::new(move |rapport| poster(Message::Barre(rapport))))
    };
    let apercu = {
        let (poster, poster_images) = (poster.clone(), poster.clone());
        Apercu::nouveau(
            Arc::new(move |reponse| poster(Message::Apercu(reponse))),
            Arc::new(move |reponse| poster_images(Message::ImageApercu(reponse))),
        )
    };
    let premiere = {
        let poster = poster.clone();
        VuePanneau::nouvelle(
            ui,
            Cote::Premier,
            Arc::new(move |reponse| poster(Message::Liste(Cote::Premier, reponse))),
        )
    };
    let modele_menu = Rc::new(VecModel::default());
    let modele_noms_larges = Rc::new(VecModel::default());
    let modele_actions = Rc::new(VecModel::default());
    let modele_options = Rc::new(VecModel::default());
    let modele_barre = Rc::new(VecModel::default());
    ui.set_menu_lignes(ModelRc::from(modele_menu.clone()));
    ui.set_menu_noms_larges(ModelRc::from(modele_noms_larges.clone()));
    ui.set_menu_actions(ModelRc::from(modele_actions.clone()));
    ui.set_menu_options(ModelRc::from(modele_options.clone()));
    menus::options::preparer(ui);
    ui.set_actions_barre(ModelRc::from(modele_barre.clone()));
    let nav = Navigation::sur(depart, poste);
    let liaison = Rc::new(RefCell::new(Liaison {
        numero,
        ui: ui.as_weak(),
        nav,
        vues: [Some(premiere), None],
        appels: Default::default(),
        disposes: Disposes::nouveaux(poster, depart),
        comparaison: None,
        apercu,
        panneau_apercu: PanneauApercu::nouveau(apercu_ouvert),
        barre,
        modele_menu,
        modele_noms_larges,
        modele_actions,
        modele_options,
        modele_barre,
        menu_actions: None,
        boite: None,
        question_de_docker: None,
        outils: outils::Etat::default(),
        repli_planifie: false,
        avis: None,
        operation_attendue: false,
        operation_montree: None,
        zones_depot: ZonesDepot::default(),
        glisse: None,
        tirage: None,
        session_annoncee: Cell::default(),
        clic_deplace: None,
        sejour: Sejour::default(),
        preparations: ailleurs::preparer::Preparations::default(),
        inactive: false,
    }));
    FENETRES.with(|r| r.borrow_mut().inscrire(numero, &liaison));
    brancher_rappels(ui, numero);
    brancher_l_apercu(ui, numero);
    brancher_la_vue_en_grand(ui, numero);
    ui.global::<ApercuUi>().set_ouvert(apercu_ouvert);
    {
        let mut liaison = liaison.borrow_mut();
        // Rien ne se lit avant que la taille de la fenêtre ne donne sa place à l'aperçu (R296).
        liaison.suivre_la_visibilite();
        liaison.poser_les_reglages();
        liaison.poser_la_mise_a_jour();
        if liaison.nav.double() {
            liaison.montrer_le_second(ui);
        } else {
            liaison.montrer();
        }
    }
    // La taille de la fenêtre et la zone du média, maintenant que leurs rappels sont branchés.
    ui.invoke_annoncer_apercu();
    if exterieur::avec(|e| matches!(e, Exterieur::Reel)) {
        ecouter_les_volumes();
    }
    liaison
}

/// La fenêtre `numero` devient active ou inactive (le clavier lui revient ou la quitte) : la garde du menu
/// d'un dépôt ouvert s'arrête ou part (R220). Active (montrée, ou de retour), ses onglets font relire le
/// chemin réel de leur dossier, qu'un autre programme a pu changer entre-temps (R233). Inactive, elle peut
/// ne jamais savoir le bouton relâché : ce que la souris tenait est lâché.
pub fn activite(numero: u64, active: bool) {
    if active {
        relais::activee(numero);
    }
    agir(numero, move |liaison| {
        liaison.inactive = !active;
        liaison.garder_le_menu_du_depot();
        if active {
            liaison.revenir();
            liaison.reprendre_la_question();
            outils::archives::reprendre(liaison);
        } else {
            liaison.apercu.lacher_modele();
            liaison.lacher_la_souris();
        }
    });
}

/// Un bouton Précédent ou Suivant de la souris, pris par la procédure de la fenêtre `numero` au
/// `point` de son client, en pixels physiques (aucun : une touche multimédia).
pub fn geste(numero: u64, sens: Sens, point: Option<(i32, i32)>) {
    agir(numero, move |liaison| liaison.geste(sens, point));
}

/// La sélection de la fenêtre `numero` descend d'une ligne, comme par ↓ (la rafale d'essai).
pub fn descendre(numero: u64) {
    let touche = Touche::Fleche {
        sens: recif_core::grille::Sens::Bas,
        maj: false,
    };
    agir(numero, move |liaison| liaison.touche(touche));
}

/// Les gestes de l'essai d'un gros lot (`essai::lot`), sans clavier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Geste {
    ToutChoisir,
    Remonter,
    Revenir,
    DeplacerEnFace,
    Annuler,
}

/// Fait `geste` dans le panneau actif de la fenêtre `numero`, comme sa touche.
pub fn faire_le_geste(numero: u64, geste: Geste) {
    agir(numero, move |liaison| match geste {
        Geste::ToutChoisir => liaison.touche(Touche::Tout),
        Geste::Remonter => liaison.faire(Navigation::parent),
        Geste::Revenir => liaison.faire(Navigation::precedent),
        Geste::DeplacerEnFace => liaison.touche(Touche::Action(Action::DeplacerEnFace)),
        Geste::Annuler => liaison.touche(Touche::Action(Action::Annuler)),
    });
}

/// La fenêtre cachée `numero` resert : un seul panneau, un seul onglet sur le dossier de `depart`,
/// ou ce qu'il décrit, lu et surveillé à neuf, l'aperçu ouvert ou fermé comme l'état retenu le dit
/// (R264).
pub fn recommencer(numero: u64, depart: Depart, apercu_ouvert: bool) {
    agir(numero, move |liaison| {
        liaison.recommencer(&depart, apercu_ouvert);
    });
}

/// La fenêtre `numero` se voit, ou non (réduite ou cachée) : son aperçu ne lit que si elle se
/// voit (R296).
pub fn visibilite(numero: u64, visible: bool) {
    agir(numero, move |liaison| liaison.voir_la_fenetre(visible));
}

/// Ce que le lecteur de vidéo et de son de la fenêtre `numero` annonce (`apercu::mpv`).
pub fn nouvelle_du_lecteur(numero: u64, evenement: EvenementLecteur) {
    agir(numero, move |liaison| {
        liaison.recevoir(Message::Lecteur(evenement));
    });
}

/// Ce que l'hôte Office de la fenêtre `numero` annonce (`apercu::hotes`).
pub fn nouvelle_d_office(numero: u64, evenement: EvenementOffice) {
    agir(numero, move |liaison| {
        liaison.recevoir(Message::Office(evenement));
    });
}

/// Choisit `chemin` dans la fenêtre `numero` dès que sa liste le montre, comme un élément collé
/// ou créé (la fenêtre d'essai, `--choisir`, R325).
pub fn choisir_a_l_arrivee(numero: u64, chemin: PathBuf) {
    let lancee = Instant::now();
    agir(numero, move |liaison| {
        liaison.choisir_a_l_arrivee(&[chemin], false, lancee);
    });
}

/// La fenêtre `numero` est cachée et plus rien ne se voit : ses onglets lâchent leur
/// surveillance (un volume reste éjectable) et leur lecture, et un disque parti ne les fait
/// plus relire. Tout repart avec [`recommencer`]. Un renommage en cours est abandonné, la vue en
/// grand et la boîte ouverte se ferment, le lien dont la cible se cherche est oublié : rien
/// ne change sur le disque ni ne s'ouvre fenêtre fermée.
pub fn suspendre(numero: u64) {
    agir(numero, |liaison| {
        liaison.abandonner_nom();
        outils::archives::suspendre(liaison);
        liaison.renoncer();
        liaison.lacher_la_souris();
        liaison.fermer_en_grand();
        liaison.panneau_apercu.oublier_le_lien();
        liaison.nav.suspendre();
        liaison.suivre_le_sejour();
        onglets_fermes::oublier_la_fenetre(liaison.numero);
        liaison.lacher_la_seconde_vue();
    });
}

/// Les images, comptes et types gardés par la liste de la fenêtre `numero` sont oubliés (la
/// règle des 5 minutes).
pub fn vider_caches(numero: u64) {
    agir(numero, |liaison| liaison.lacher_ce_qui_est_garde());
}

/// Les onglets de chaque panneau de la fenêtre `numero` (rendu hors écran) ; `None` si elle
/// n'existe plus ou qu'elle travaille.
pub fn emplacements(numero: u64) -> Option<Vec<OngletsDuPanneau>> {
    let partage = FENETRES.with(|r| r.borrow().trouver(numero))?;
    let liaison = partage.try_borrow().ok()?;
    Some(liaison.onglets_des_panneaux())
}

/// Fait `action` sur la fenêtre `numero`, si elle vit encore. Si elle est déjà occupée (un
/// rappel de Slint né d'un changement qu'elle fait), l'action attend le tour suivant de la
/// boucle d'événements.
#[track_caller]
pub(crate) fn agir(numero: u64, action: impl FnOnce(&mut Liaison) + 'static) {
    let appelant = Location::caller();
    let Some(partage) = FENETRES.with(|r| r.borrow().trouver(numero)) else {
        return;
    };
    let Ok(mut liaison) = partage.try_borrow_mut() else {
        slint::Timer::single_shot(Duration::ZERO, move || agir(numero, action));
        return;
    };
    arrets::pendant(|| arrets::lieu(appelant), || action(&mut liaison));
}

/// [`agir`] sur chaque fenêtre inscrite, montrée ou cachée, dans l'ordre de leur inscription.
#[track_caller]
pub(crate) fn a_chaque_fenetre(action: impl Fn(&mut Liaison) + Clone + 'static) {
    for numero in FENETRES.with(|r| r.borrow().numeros()) {
        agir(numero, action.clone());
    }
}

/// Vrai si rien de l'appli n'est emprunté sur ce fil : ni le registre des fenêtres, ni l'une
/// d'elles, ni le chantier, ni la vie de l'appli. À vérifier avant un appel modal de Windows (le
/// menu de Windows, le glisser) : sa boucle de messages peut rappeler Récif, qui doit pouvoir tout
/// prendre (R183, R222).
pub(crate) fn rien_d_emprunte() -> bool {
    let fenetres_libres = FENETRES.with(|r| {
        r.try_borrow_mut().is_ok_and(|registre| {
            registre.numeros().into_iter().all(|numero| {
                registre
                    .trouver(numero)
                    .is_none_or(|partage| partage.try_borrow_mut().is_ok())
            })
        })
    });
    fenetres_libres && chantier_libre() && vie::libre()
}

/// Dans une fenêtre, un nom s'écrit ; et une boîte est ouverte. Un menu ne compte pas : il ne garde rien, et se ferme au clic. Une fenêtre prise à l'instant compte pour les deux.
/// La page de réglages, où tout vaut déjà, ne compte pas : « Redémarrer Récif » y est.
pub(crate) fn saisies_ouvertes() -> (bool, bool) {
    let toutes = FENETRES.with(|r| {
        let registre = r.borrow();
        let numeros = registre.numeros().into_iter();
        numeros
            .filter_map(|numero| registre.trouver(numero))
            .collect::<Vec<_>>()
    });
    let mut ouvertes = (false, false);
    for partage in toutes {
        let Ok(liaison) = partage.try_borrow() else {
            return (true, true);
        };
        ouvertes.0 |= liaison
            .nav
            .panneaux_montres()
            .any(|panneau| panneau.renommage().is_some());
        let ui = liaison.ui.upgrade();
        if liaison.montre_les_reglages() {
            ouvertes.0 |= ui.is_some_and(|ui| ui.global::<ReglagesUi>().get_nomme());
        } else {
            ouvertes.1 |=
                liaison.boite.is_some() || ui.is_some_and(|ui| ui.global::<Boites>().get_ouverte());
        }
    }
    ouvertes
}

/// Une fenêtre : sa navigation, et ce que Slint en montre.
pub struct Liaison {
    numero: u64,
    ui: slint::Weak<FenetrePrincipale>,
    nav: Navigation,
    /// Ce que Slint montre de chaque panneau, par le rang de son côté.
    vues: [Option<VuePanneau>; 2],
    appels: [AppelDuChamp; 2],
    disposes: Disposes,
    /// La comparaison des deux dossiers, quand elle est allumée.
    comparaison: Option<Comparaison>,
    apercu: Apercu,
    /// Le panneau qui montre l'aperçu, et d'où vient son sujet.
    panneau_apercu: PanneauApercu,
    barre: BarreLaterale,
    modele_menu: Rc<VecModel<LigneMenu>>,
    modele_noms_larges: Rc<VecModel<SharedString>>,
    /// Les lignes du menu d'actions (« Plus »).
    modele_actions: Rc<VecModel<LigneAction>>,
    /// Celles du menu du tri.
    modele_options: Rc<VecModel<LigneOption>>,
    /// Les boutons d'action de la barre du bas, avant « Plus ».
    modele_barre: Rc<VecModel<LigneAction>>,
    /// Le menu d'actions ouvert, s'il y en a un.
    menu_actions: Option<MenuOuvert>,
    /// La boîte ouverte, et ce qu'elle attend.
    boite: Option<Boite>,
    /// La question sur Docker qui s'ouvrira une fois ses conteneurs relus ; une autre la remplace.
    question_de_docker: Option<QuestionEnAttente>,
    /// Ce que chaque outil retient de la fenêtre.
    outils: outils::Etat,
    repli_planifie: bool,
    /// Ce qu'on voyait quand l'avis de la barre d'état s'est montré, s'il y en a un : il part
    /// dès que l'onglet, son dossier ou sa sélection changent (une relecture le laisse), ou qu'une
    /// opération lancée après lui se montre.
    avis: Option<AvisMontre>,
    /// Vrai quand une minuterie attend que la ligne de l'opération en cours puisse paraître.
    operation_attendue: bool,
    /// L'opération dont la ligne se montre : celle qu'« Arrêter » arrête.
    operation_montree: Option<u64>,
    /// Où l'on dépose dans la fenêtre, tel que Slint l'annonce.
    zones_depot: ZonesDepot,
    /// L'onglet que la souris emmène, s'il y en a un.
    glisse: Option<Glisse>,
    /// Le rectangle de sélection en cours, s'il y en a un.
    tirage: Option<rectangle::Tirage>,
    /// Le dernier clic dont la validation d'un nom a déplacé l'élément.
    clic_deplace: Option<lignes::ClicDeplace>,
    /// Depuis quand on est dans le dossier montré, pour l'historique.
    sejour: Sejour,
    /// Ce qui se cherche chez un hôte distant avant une question.
    preparations: ailleurs::preparer::Preparations,
    /// Ce que la session retient de la fenêtre, à la dernière annonce (son empreinte).
    session_annoncee: Cell<Option<u64>>,
    /// Vrai depuis que la fenêtre a perdu le clavier, jusqu'à son retour ([`activite`]). Une
    /// fenêtre qui ne l'a jamais perdu compte pour active.
    inactive: bool,
}

impl Liaison {
    /// Fait `action` sur la navigation (un geste de l'utilisateur), puis montre le nouvel état.
    /// Un renommage en cours se valide d'abord ; refusé, le geste n'a pas lieu (R150).
    fn faire(&mut self, action: impl FnOnce(&mut Navigation)) {
        if !self.quitter_le_renommage() {
            return;
        }
        action(&mut self.nav);
        self.montrer();
    }

    /// Une touche de la liste : la sélection bouge, et le curseur se fait voir. F5 relit aussi
    /// les disques. Une action (Ctrl+X, Suppr…) va droit à [`Liaison::action`], sans passer
    /// par la navigation ni toucher à la sélection (R132) ; Entrée ouvre l'élément du curseur,
    /// s'il est choisi, comme un double-clic. Un renommage en cours se valide d'abord (F5 depuis son champ).
    fn touche(&mut self, touche: Touche) {
        if !self.quitter_le_renommage() {
            return;
        }
        let touche = match touche {
            // Maj+Entrée : sans jeu à lancer, Entrée.
            Touche::Action(Action::LancerLeJeu) if !self.nav.panneau().montre_les_jeux() => {
                Touche::Ouvrir
            }
            // F2 sur plusieurs éléments : la boîte du renommage en lot.
            Touche::Action(Action::Renommer) => {
                let choisis = self.nav.panneau().contenu().selection.bilan().0;
                Touche::Action(outils::renommer(choisis))
            }
            touche => touche,
        };
        if self.touche_de_docker(touche) || self.touche_des_telephones(touche) {
            return;
        }
        match touche {
            Touche::Action(Action::Annuler) => return self.annuler_au_clavier(),
            Touche::Action(action) => return self.action(action),
            Touche::Ouvrir => {
                let a_ouvrir = self.nav.panneau().contenu().a_ouvrir();
                match a_ouvrir {
                    Some(i) => self.ouvrir_element(i),
                    None => self.connecter_au_clavier(),
                }
                return;
            }
            // Le clic droit au clavier : le menu d'actions, sous la ligne du curseur.
            Touche::MenuContextuel => return self.menu_au_clavier(),
            Touche::EnGrand => return self.ouvrir_en_grand(),
            Touche::Double => return self.basculer_le_double(),
            Touche::Disposition => return self.basculer_la_disposition(),
            Touche::AutrePanneau => {
                self.activer_cote(self.nav.actif().autre());
                return;
            }
            Touche::Ranger { sens, tenue } => return self.ranger_au_clavier(sens, tenue),
            Touche::Vue(genre) => return self.changer_de_vue(self.nav.actif(), genre),
            Touche::Ecrire(c) => return self.ecrire(c),
            Touche::FermerRecherche => return self.fermer_la_recherche(),
            Touche::Actualiser => {
                self.barre.actualiser();
                self.oublier_l_absence_de_docker();
            }
            _ => {}
        }
        let (grille, hauteur) = self.rangees();
        let curseur = self.nav.touche(touche, &grille, hauteur);
        self.montrer();
        if let (Some(i), Some(ui)) = (curseur, self.ui.upgrade()) {
            self.montrer_la_ligne(&ui, self.nav.actif(), i);
        }
    }

    /// Un favori ou un disque de la barre latérale : `chemin` dans l'onglet, ou dans un nouvel
    /// onglet.
    fn ouvrir(&mut self, chemin: Option<String>, nouvel_onglet: bool) {
        let Some(chemin) = chemin else {
            return;
        };
        self.faire(|nav| {
            if nouvel_onglet {
                nav.nouvel_onglet_sur(Path::new(&chemin));
            } else {
                nav.aller(Path::new(&chemin));
            }
        });
    }

    /// Une mesure de Slint, prise pendant sa mise en page : rien ne s'y écrit. Le repli se
    /// calcule au tour suivant de la boucle, une fois pour toutes les mesures du tour.
    fn mesure(&mut self, changee: bool) {
        if !changee || self.repli_planifie {
            return;
        }
        self.repli_planifie = true;
        let numero = self.numero;
        slint::Timer::single_shot(Duration::ZERO, move || {
            agir(numero, |liaison| {
                liaison.repli_planifie = false;
                for cote in Cote::TOUS {
                    if liaison.nav.replier_chemin(cote) {
                        liaison.montrer_segments(cote);
                    }
                }
            });
        });
    }
}
