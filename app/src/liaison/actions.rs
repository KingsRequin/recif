//! Les actions sur les fichiers, de l'interface au chantier : la barre du bas, le menu « Plus »,
//! le clic droit, les raccourcis et les boutons des assistants passent tous par [`Liaison::action`].
//! Les suites du chantier reviennent aux fenêtres (avis, éléments à choisir à leur arrivée, ligne
//! de l'opération en cours, fichiers coupés à redessiner) et à l'appli (chantier au travail ou au
//! repos), par `suites.rs`. La suppression définitive attend la réponse de la boîte de confirmation (`boites.rs`).
//! Les programmes lancés (Claude Code, Codex, terminal, VS Code, propriétés, Ouvrir avec), le menu de
//! Windows (« Plus d'options ») et le glisser sortant passent par l'extérieur, sans le chantier.
//! Les menus d'actions sont dans `menus.rs`.

mod ajout;
mod glisser;
mod jeux;
mod noms;
pub(super) mod page;
pub(super) mod possibles;
mod suites;
mod tours;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use recif_core::depot::EffetsDepot;
use recif_core::noms_suivis::Deplacements;
use recif_sys::operations::{Demande, Genre};
use recif_ui::FenetrePrincipale;
use slint::ComponentHandle;

use super::recents::issue_de;
use super::{Liaison, agir, outils};
use crate::actions::chantier::{
    Chantier, DELAI_PROGRESSION, EnCours, GenreOperation, agir_au_chantier, avec_chantier,
    montrer_la_progression,
};
use crate::actions::fiche::Reponse;
use crate::actions::{Action, CibleMenu, programme_pour};
use crate::barre_bas;
use crate::exterieur::{self, Issue, Programme};
use crate::liaison::ailleurs::coller::que_du_distant;
use crate::vie;
pub(super) use noms::depuis_ui;
pub(crate) use noms::vers_ui;
pub(super) use suites::rafraichir_les_actions;
pub(crate) use suites::{
    appliquer, appliquer_ce_qui_attend, suites_en_attente, suivre_les_hotes_occupes,
};

/// Le presse-papiers a changé (`WM_CLIPBOARDUPDATE`, sur le fil de l'interface) : les fichiers
/// coupés qui n'y sont plus redeviennent ordinaires, et « Coller » s'allume ou s'éteint.
pub(crate) fn presse_papiers_change() {
    agir_au_chantier(Chantier::presse_papiers_change);
    rafraichir_les_actions();
}

/// Montre dans la barre du bas de `ui` la ligne de `operation` (dessin D) si elle dure depuis
/// plus de 400 ms, et la cache sinon ; vrai si elle se montre. Le rendu hors écran passe par
/// elle aussi.
pub(crate) fn montrer_operation(ui: &FenetrePrincipale, operation: Option<&EnCours>) -> bool {
    let Some(operation) = operation.filter(|o| montrer_la_progression(o.depuis, Instant::now()))
    else {
        ui.set_operation(Default::default());
        return false;
    };
    ui.set_operation_genre(match operation.genre {
        GenreOperation::Copie => 0,
        GenreOperation::Deplacement => 1,
        GenreOperation::Suppression => 2,
    });
    ui.set_operation(barre_bas::citation(&operation.libelle));
    ui.set_operation_part(operation.part.clamp(0.0, 1.0));
    ui.set_operation_autres(i32::try_from(operation.autres).unwrap_or(i32::MAX));
    true
}

impl Liaison {
    /// Vrai si sa fenêtre est à l'écran (ni fermée, ni gardée cachée en réserve).
    pub(super) fn est_montree(&self) -> bool {
        self.ui.upgrade().is_some_and(|ui| ui.window().is_visible())
    }

    /// Récif a renommé ou déplacé des éléments : les onglets de la fenêtre les suivent aussitôt (voir
    /// [`crate::navigation::Navigation::chemins_deplaces`] ; une fenêtre cachée n'a rien à
    /// suivre). Ce n'est pas un geste : le renommage en cours reste ouvert, et rien ne passe par
    /// [`Liaison::faire`], qui le validerait (R150, R166).
    fn chemins_deplaces(&mut self, suivis: &Deplacements) {
        if self.nav.chemins_deplaces(suivis) {
            self.montrer_les_panneaux();
        }
    }

    /// L'entrée unique des actions : barre du bas, menus et raccourcis. Une action éteinte
    /// (sans objet ici, ou pas encore branchée) ne fait rien, ni aucune tant que la boîte de
    /// confirmation est ouverte ; un renommage en cours se valide d'abord (refusé, l'action n'a
    /// pas lieu). Les actions du chantier passent par `agir_au_chantier`, sans toucher à la
    /// sélection : un choix fait ici écarterait la sélection de fin de l'opération (R132).
    pub(super) fn action(&mut self, action: Action) {
        self.action_du_menu(action, None);
    }

    /// [`Liaison::action`], choisie dans le menu du clic droit `clic` (sa cible et son point)
    /// s'il y en a un : « Plus d'options » y ouvre le menu de Windows à la même place, sur la
    /// même cible. Sans lui, elle l'ouvre comme la touche Menu.
    pub(super) fn action_du_menu(&mut self, action: Action, clic: Option<(CibleMenu, (f32, f32))>) {
        if !self.peut_agir(action) || self.vise_un_absent(action) {
            return;
        }
        match self.contexte().reponse(action) {
            Reponse::RetirerDeLaPage => return self.retirer_de_la_page(),
            Reponse::RetirerDesRecents => return self.retirer_des_recents(),
            Reponse::PourDeBon => return self.demander_la_suppression(),
            // `ouvrir_element` le montre.
            Reponse::MontrerLApercu => {}
            Reponse::CommeAilleurs | Reponse::NomAffiche | Reponse::Refusee(_) => {}
        }
        self.noter_ce_que_touche(action);
        let numero = self.numero;
        match action {
            Action::Ouvrir => {
                // L'élément choisi (seul, d'après `disponible`), pas le curseur. Le clic droit
                // choisit la ligne visée avant d'ouvrir son menu.
                let choisi = {
                    let contenu = self.nav.panneau().contenu();
                    contenu.selection.seul_choisi(contenu.entrees())
                };
                if let Some(i) = choisi {
                    self.ouvrir_element(i);
                }
            }
            Action::OuvrirNouvelOnglet => {
                // Un dossier seul est choisi (`disponible`).
                if let Some(lieu) = self.lieu_choisi() {
                    self.faire(|nav| nav.nouvel_onglet_a(lieu));
                }
            }
            Action::OuvrirEnFace => self.ouvrir_en_face(),
            Action::OuvrirEmplacement => {
                if let Some(lieu) = self.nav.panneau().emplacement_du_choix() {
                    self.faire(|nav| nav.aller_a(lieu));
                }
            }
            Action::CopierEnFace => self.envoyer_en_face(EffetsDepot::COPIE),
            Action::DeplacerEnFace => self.envoyer_en_face(EffetsDepot::DEPLACEMENT),
            Action::Couper | Action::Copier if self.nav.panneau().ailleurs().is_some() => {
                self.poser_les_distants(action == Action::Couper);
            }
            Action::Couper => {
                let chemins = self.chemins_des_cibles();
                self.poser(chemins, true);
            }
            Action::Copier => {
                let chemins = self.chemins_des_cibles();
                self.poser(chemins, false);
            }
            Action::Coller => {
                let panneau = self.nav.panneau();
                if let Some(vers) = panneau.lieu_distant() {
                    self.coller_la_bas(vers.clone());
                } else if let Some(dossier) = panneau.dossier() {
                    self.coller_dans(dossier.to_path_buf());
                }
            }
            Action::Renommer => self.commencer_renommage(),
            // La corbeille, sans boîte (R47) ; pour de bon, après la boîte C (R48).
            Action::Supprimer => {
                let cibles = self.chemins_des_cibles();
                if self.parmi_des_resultats() {
                    self.agir_sur_des_resultats(Demande::Corbeille { cibles });
                } else {
                    let origine = self.origine();
                    agir_au_chantier(move |c| c.supprimer(origine, cibles, false));
                }
            }
            Action::SupprimerDefinitivement => self.demander_la_suppression(),
            Action::NouveauDossier => self.creer(Genre::Dossier),
            Action::NouveauFichier => self.creer(Genre::FichierTexte),
            Action::Annuler => agir_au_chantier(move |c| c.annuler(numero)),
            Action::CopierChemin if self.nav.panneau().ailleurs().is_some() => {
                self.copier_le_chemin_distant();
            }
            Action::CopierChemin => {
                // Rien de choisi : le dossier montré.
                let mut chemins = self.chemins_choisis();
                if chemins.is_empty() {
                    chemins.extend(self.nav.panneau().dossier().map(Path::to_path_buf));
                }
                agir_au_chantier(move |c| c.copier_chemin(numero, chemins));
            }
            Action::Restaurer => self.restaurer_les_choisis(),
            Action::ViderLaCorbeille => self.demander_a_vider(),
            Action::EffacerLesRecents => self.demander_a_effacer_les_recents(),
            // Son sous-menu dit à laquelle (`cocher_la_page`).
            Action::AjouterAUnePage => {}
            Action::EpinglerAuxFavoris => self.epingler_le_dossier_choisi(),
            Action::RetirerDesFavoris => self.retirer_le_dossier_choisi(),
            Action::Remontrer => self.remontrer_les_jeux(),
            Action::MontrerLesMasques => self.basculer_les_masques(),
            Action::TrierLesJeux => self.trier_les_jeux(),
            Action::AjouterUnJeu => self.ajouter_un_jeu(),
            Action::LancerLeJeu
            | Action::OuvrirLesSauvegardes
            | Action::ChoisirLeProgramme
            | Action::ChoisirLesSauvegardes
            | Action::ChoisirUneImage => self.agir_sur_le_jeu(action),
            Action::ClaudeCode
            | Action::Codex
            | Action::Terminal
            | Action::VsCode
            | Action::Proprietes
            | Action::OuvrirAvec
            | Action::AjouterALaSoundboard => self.lancer(action),
            Action::RenommerEnLot
            | Action::Compresser
            | Action::ExtraireIci
            | Action::Etiqueter
            | Action::TrouverLesDoublons
            | Action::ComparerEnProfondeur
            | Action::ToutLire => outils::faire(self, action),
            Action::PlusDOptions => {
                let au_clavier = || {
                    self.au_clavier()
                        .map(|(cible, pointeur, _)| (cible, pointeur))
                };
                if let Some((cible, pointeur)) = clic.or_else(au_clavier) {
                    self.plus_d_options(cible, pointeur, false);
                }
            }
        }
    }

    /// Ctrl+Z. Pendant une opération, la ligne « Annuler » du menu est éteinte ; la touche, elle, va au
    /// chantier, qui refuse et dit pourquoi (R117, R960). De même juste après l'effacement des Récents.
    pub(super) fn annuler_au_clavier(&mut self) {
        if self.boite.is_none() && avec_chantier(|c| c.repond_a_ctrl_z()).unwrap_or_default() {
            let numero = self.numero;
            agir_au_chantier(move |c| c.annuler_au_clavier(numero));
        } else {
            self.action(Action::Annuler);
        }
    }

    /// Colle les fichiers du presse-papiers dans `dossier`, ou ce qui a été copié dans un lieu distant.
    pub(super) fn coller_dans(&self, dossier: PathBuf) {
        if que_du_distant() {
            return self.coller_d_ailleurs(dossier);
        }
        let numero = self.numero;
        agir_au_chantier(move |c| c.coller(numero, dossier));
    }

    /// Un assistant, le terminal, VS Code, les propriétés, Ouvrir avec : le programme part vers
    /// sa cible (`programme_pour`).
    fn lancer(&mut self, action: Action) {
        if self.nav.panneau().ailleurs().is_some() {
            return self.lancer_chez_le_serveur(action);
        }
        let vides = self.nav.panneau().contenu().selection.bilan().0 == 0;
        let dossier = self.nav.panneau().dossier().map(Path::to_path_buf);
        self.relire_les_choisis_puis(move |liaison, choisis| {
            if choisis.is_empty() && !vides {
                return;
            }
            if let Some(quoi) = programme_pour(action, &choisis, dossier.as_deref()) {
                let sur_un_dossier = !matches!(choisis.as_slice(), [(_, false)]);
                liaison.lancer_vers(quoi, sur_un_dossier);
            }
        });
    }

    /// Double-clic, Entrée ou « Ouvrir » sur la ligne `i` : un dossier s'ouvre dans l'onglet,
    /// un fichier avec son appli, lancé par l'extérieur comme les autres programmes (R181). Un
    /// renommage en cours se valide d'abord (`faire`). Ce qui est à la corbeille ne s'ouvre pas : il se montre.
    pub(super) fn ouvrir_element(&mut self, i: usize) {
        if self.dire_l_absent(i) {
            return;
        }
        if self.nav.panneau().montre_la_corbeille() {
            return self.montrer_le_jete(i);
        }
        if self.nav.panneau().ailleurs().is_some() {
            return self.ouvrir_l_element_distant(i);
        }
        // Un jeu ajouté par son programme ne se lance que par « Lancer ».
        let jeu = self.jeu_de_la_fiche(self.nav.actif(), i);
        if let Some(jeu) = jeu.filter(|jeu| !jeu.est_dossier) {
            return self.ouvrir_le_dossier_du_jeu(&jeu);
        }
        let mut fichier = None;
        self.faire(|nav| fichier = nav.ouvrir_element(i));
        if let Some(fichier) = fichier {
            self.relire_puis(vec![fichier], |liaison, relecture| {
                for fichier in relecture.restants {
                    liaison.lancer_programme(Programme::Ouvrir(fichier));
                }
            });
        }
    }

    /// Lance `quoi` par l'extérieur, hors du fil de l'interface. Un document qui s'ouvre et que l'aperçu
    /// allait montrer ne se montre plus (R481). Il n'entre pas dans Ctrl+Z et
    /// n'occupe pas le chantier ; cette fenêtre porte les boîtes de Windows (R174), et l'avis
    /// d'un échec, rendu de n'importe quel fil, revient par la boucle dans sa barre d'état (ou
    /// celle d'une autre fenêtre, si elle est fermée entre-temps : `dire_a`).
    pub(super) fn lancer_programme(&mut self, quoi: Programme) {
        self.lancer_vers(quoi, false);
    }

    /// [`Self::lancer_programme`] ; `vscode_sur_un_dossier` dit ce que VS Code ouvre, pour l'historique.
    fn lancer_vers(&mut self, quoi: Programme, vscode_sur_un_dossier: bool) {
        if let Programme::Ouvrir(fichier) | Programme::OuvrirAvec(fichier) = &quoi {
            self.apercu.s_ouvre(fichier);
            self.peindre_l_apercu();
        }
        let issue = issue_de(self.numero, &quoi, vscode_sur_un_dossier);
        self.lancer_avec(quoi, issue);
    }

    pub(super) fn lancer_avec(&self, quoi: Programme, issue: Issue) {
        exterieur::avec(|e| e.lancer(quoi, vie::hwnd_de(self.numero), issue));
    }

    /// Nouveau dossier, nouveau fichier texte : un nom libre dans le dossier montré. L'élément
    /// sera choisi à son arrivée, puis passera en renommage (sauf choix fait entre-temps, R132).
    fn creer(&mut self, genre: Genre) {
        let panneau = self.nav.panneau();
        if let Some(dans) = panneau.lieu_distant() {
            return self.creer_la_bas(dans.clone(), genre);
        }
        let Some(dossier) = panneau.dossier().map(Path::to_path_buf) else {
            return;
        };
        let nom = panneau.nom_nouveau(genre);
        let numero = self.numero;
        agir_au_chantier(move |c| c.creer(numero, dossier, genre, nom));
    }

    /// « Arrêter » sur la ligne de l'opération : celle qui est montrée, pas une autre qui l'aurait
    /// remplacée entre-temps.
    pub(super) fn arreter_operation(&mut self) {
        if let Some(id) = self.operation_montree {
            agir_au_chantier(move |c| {
                c.arreter(id);
                Vec::new()
            });
            // Son hôte se tait peut-être encore longtemps : les gestes d'après n'attendent pas sa réponse.
            self.finir_la_preparation(id);
        }
    }

    /// La ligne de l'opération en cours (R45, dessin D) : la plus ancienne opération de la
    /// fenêtre, une fois passées 400 ms. Plus tôt, une minuterie redemande l'état quand la ligne
    /// pourra paraître. Sans opération, la ligne part.
    pub(super) fn montrer_operation(&mut self) {
        let numero = self.numero;
        // Le chantier pris, une suite suivante redemandera l'état.
        if let Some(operation) = avec_chantier(|c| c.en_cours(numero)) {
            self.poser_l_operation(operation);
        }
    }

    /// La ligne de `operation`, la plus ancienne de la fenêtre.
    pub(crate) fn poser_l_operation(&mut self, operation: Option<EnCours>) {
        let numero = self.numero;
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let montree = montrer_operation(&ui, operation.as_ref());
        self.operation_montree = operation.as_ref().filter(|_| montree).map(|o| o.id);
        // L'avis de la fin d'une autre, dit avant son lancement, se lirait comme le sien.
        if let (Some(avis), Some(operation)) = (&self.avis, &operation)
            && montree
            && avis.dit < operation.depuis
        {
            self.laisser_partir_l_avis();
        }
        if let Some(operation) = operation.filter(|_| !montree)
            && !self.operation_attendue
        {
            self.operation_attendue = true;
            let reste = (operation.depuis + DELAI_PROGRESSION + Duration::from_millis(1))
                .saturating_duration_since(Instant::now());
            slint::Timer::single_shot(reste, move || {
                agir(numero, |liaison| {
                    liaison.operation_attendue = false;
                    liaison.montrer_operation();
                });
            });
        }
    }
}
