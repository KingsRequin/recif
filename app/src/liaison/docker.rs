//! La vue des conteneurs d'un serveur, à la place de la liste d'un panneau : ce qu'elle montre et ses gestes. Rien n'y vise
//! un fichier ; le terminal et les assistants d'un projet s'ouvrent dans son dossier, ceux d'un conteneur dedans (`gestes`).

mod fin;
pub(super) mod gestes;
pub(super) mod menu;
pub(super) mod question;

use std::rc::Rc;

use recif_core::citation::citer;
use recif_core::disposition::Cote;
use recif_core::distant::Alias;
use recif_core::distant::docker::{
    Conteneur, DossierDuProjet, EtatDuConteneur, GesteDocker, Projet, Sante,
};
use recif_core::grille::Sens;
use recif_core::historique::Lieu;
use recif_core::raccourcis::Commande;
use recif_core::signes::sans_tromper;
use recif_ui::{
    BoutonDeDocker, DockerUi, FenetrePrincipale, LigneDockerUi, PastilleUi, VueDockerUi,
};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use self::gestes::{ou_sans_terminal, refus_d_y_entrer, refus_du_geste};
use super::{Liaison, a_chaque_fenetre};
use crate::actions::Action;
use crate::ailleurs::oublier_les_sans_docker;
use crate::ailleurs::tenus::{self, Tenu};
use crate::clavier::Touche;
use crate::modeles::poser;
use crate::panneau::{IdDeLigne, LigneDeDocker, Panneau, Pas};
use crate::raccourcis;

/// Au-delà, un texte du serveur se coupe : aucun nom de Docker n'est aussi long.
const SIGNES_MAX: usize = 200;
const SIGNES_D_UN_NOM: usize = 60;
/// La hauteur d'une ligne et de l'en-tête (`vue-docker.slint`).
const LIGNE: f32 = 36.0;
const SANS_PROJET: &str = "Sans projet";

const DOSSIER_INCONNU: &str = "Docker ne dit pas le dossier de ce projet";
const PLUSIEURS_DOSSIERS: &str = "Ses conteneurs viennent de plusieurs dossiers";

/// Pourquoi rien ne s'ouvre dans le dossier de ce projet ; vide s'il est connu.
pub(super) fn refus_du_projet(projet: &Projet) -> &'static str {
    match projet.dossier {
        DossierDuProjet::Connu(_) => "",
        DossierDuProjet::Inconnu => DOSSIER_INCONNU,
        DossierDuProjet::Plusieurs => PLUSIEURS_DOSSIERS,
    }
}

/// Où s'ouvrent les assistants de ce panneau.
pub(super) fn ou_ouvrir(panneau: &Panneau) -> SharedString {
    match panneau.projet_choisi() {
        Some(projet) => format!("le dossier de {}", montrable(&projet.nom)).into(),
        None => "ce dossier".into(),
    }
}

/// Un texte du serveur, tel qu'il se montre : aucun de ses signes ne trompe, et il a une fin.
fn montrable(texte: &str) -> SharedString {
    coupe(texte, SIGNES_MAX).into()
}

/// De même, pour une phrase, où il ne doit pas cacher la suite.
pub(super) fn nom_court(nom: &str) -> String {
    coupe(nom, SIGNES_D_UN_NOM)
}

fn coupe(texte: &str, signes: usize) -> String {
    let net = sans_tromper(texte);
    match net.char_indices().nth(signes) {
        Some((fin, _)) => format!("{}…", &net[..fin]),
        None => net.into_owned(),
    }
}

/// « a », « b » et 3 autres : `max` noms cités au plus.
pub(super) fn en_liste<'a>(noms: impl ExactSizeIterator<Item = &'a str>, max: usize) -> String {
    let autres = noms.len().saturating_sub(max);
    let mut cites: Vec<_> = noms.take(max).map(|nom| citer(&nom_court(nom))).collect();
    let dernier = match autres {
        0 if cites.len() > 1 => cites.pop(),
        0 => None,
        1 => Some("1 autre".to_owned()),
        n => Some(format!("{n} autres")),
    };
    let debut = cites.join(", ");
    match dernier {
        Some(dernier) => format!("{debut} et {dernier}"),
        None => debut,
    }
}

/// Ce qui se fait d'un conteneur, à la place de son état.
fn en_train(tenu: Tenu) -> String {
    let nom = nom_du_geste(tenu.geste);
    match tenu.fin_inconnue {
        true => match raccourcis::texte(Commande::Actualiser) {
            "" => format!("{nom} à vérifier"),
            touche => format!("{nom} à vérifier · {touche}"),
        },
        false => format!("{nom}…"),
    }
}

fn nom_du_geste(geste: GesteDocker) -> &'static str {
    match geste {
        GesteDocker::Demarrer => "Démarrage",
        GesteDocker::Arreter => "Arrêt",
        GesteDocker::Redemarrer => "Redémarrage",
    }
}

fn vue_du_projet(projet: &Projet, replie: bool) -> LigneDockerUi {
    let dossier = match &projet.dossier {
        DossierDuProjet::Connu(chemin) => montrable(&chemin.affiche()),
        DossierDuProjet::Inconnu | DossierDuProjet::Plusieurs => SharedString::new(),
    };
    let nom = montrable(&projet.nom);
    let infobulle = match dossier.is_empty() {
        true => nom.clone(),
        false => format!("{nom}\n{dossier}").into(),
    };
    LigneDockerUi {
        groupe: true,
        replie,
        nom,
        dossier,
        a_boutons: true,
        refus: refus_du_projet(projet).into(),
        infobulle,
        ..LigneDockerUi::default()
    }
}

fn vue_du_conteneur(alias: &Alias, conteneur: &Conteneur) -> LigneDockerUi {
    let en_cours = tenus::tenu(alias, &conteneur.id);
    let demarre = conteneur.etat.se_demarre();
    let refus = match demarre {
        true => refus_du_geste(alias, GesteDocker::Demarrer, conteneur),
        false => ou_sans_terminal(refus_d_y_entrer(alias, conteneur)),
    };
    let pastille = match conteneur.etat {
        _ if en_cours.is_some() => PastilleUi::Barree,
        EtatDuConteneur::EnMarche => PastilleUi::Pleine,
        EtatDuConteneur::Arrete | EtatDuConteneur::JamaisDemarre => PastilleUi::Vide,
        EtatDuConteneur::EnPause
        | EtatDuConteneur::EnBoucle
        | EtatDuConteneur::EnSuppression
        | EtatDuConteneur::Mort
        | EtatDuConteneur::Inconnu => PastilleUi::Barree,
    };
    let (nom, image) = (montrable(&conteneur.nom), montrable(&conteneur.image));
    let etat = match en_cours {
        Some(tenu) => en_train(tenu),
        None => conteneur.etat_lisible(),
    };
    let mut infobulle = nom.to_string();
    if let Some(service) = &conteneur.service {
        infobulle.push_str(&format!("\nService : {}", montrable(service)));
    }
    infobulle.push_str(&format!("\nImage : {image}\n{etat}"));
    LigneDockerUi {
        nom,
        image,
        etat: etat.into(),
        pastille,
        alerte: en_cours.is_none()
            && (conteneur.sante == Some(Sante::Mauvaise)
                || matches!(
                    conteneur.etat,
                    EtatDuConteneur::EnBoucle | EtatDuConteneur::Mort
                )),
        a_boutons: true,
        demarre,
        refus: refus.into(),
        infobulle: infobulle.into(),
        ..LigneDockerUi::default()
    }
}

fn vue_de_la_ligne(alias: &Alias, ligne: &LigneDeDocker<'_>) -> LigneDockerUi {
    let vue = match *ligne {
        LigneDeDocker::Projet { projet, replie } => vue_du_projet(projet, replie),
        LigneDeDocker::Seuls { replie } => LigneDockerUi {
            groupe: true,
            replie,
            nom: SANS_PROJET.into(),
            ..LigneDockerUi::default()
        },
        LigneDeDocker::Conteneur(conteneur) => vue_du_conteneur(alias, conteneur),
    };
    LigneDockerUi {
        cle: ligne.id().cle().into(),
        ..vue
    }
}

/// La vue des conteneurs d'un panneau, telle que Slint la montre.
#[derive(Default)]
pub(super) struct VueDeDocker {
    lignes: Rc<VecModel<LigneDockerUi>>,
    appel: i32,
    menu: i32,
}

impl VueDeDocker {
    pub(super) fn montrer(&self, ui: &FenetrePrincipale, cote: Cote, panneau: &Panneau) {
        let choisie = panneau.rang_de_docker();
        let mut lignes: Vec<_> = (panneau.lignes_de_docker().iter())
            .filter_map(|ligne| Some(vue_de_la_ligne(panneau.docker()?, ligne)))
            .collect();
        if let Some(choisie) = choisie {
            lignes[choisie].choisie = true;
        }
        poser(&self.lignes, lignes);
        let parc = panneau.parc();
        let par_sudo = parc.is_some_and(|parc| parc.avec_sudo);
        let lu = [
            par_sudo.then(|| "Lu avec sudo".to_owned()),
            (panneau.lu_a().filter(|_| parc.is_some())).map(|heure| format!("Lu à {heure}")),
        ];
        let vue = VueDockerUi {
            onglet: panneau.numero_de_docker(),
            haut: panneau.haut_de_docker().unwrap_or(-1.0),
            montree: parc.is_some(),
            compte: parc
                .filter(|parc| parc.conteneurs().next().is_some())
                .map(|parc| parc.compte())
                .unwrap_or_default()
                .into(),
            lu: (lu.into_iter().flatten().collect::<Vec<_>>())
                .join(" · ")
                .into(),
            lignes: ModelRc::from(self.lignes.clone()),
            choisie: choisie.and_then(|r| i32::try_from(r).ok()).unwrap_or(-1),
            appel: self.appel,
            menu: self.menu,
        };
        let docker = ui.global::<DockerUi>();
        match cote {
            Cote::Premier => docker.set_vue_1(vue),
            Cote::Second => docker.set_vue_2(vue),
        }
    }
}

/// Les barres latérales disent toutes quels serveurs n'ont pas Docker.
pub(super) fn suivre_docker_partout() {
    a_chaque_fenetre(|liaison| liaison.barre.hotes().montrer());
}

impl Liaison {
    /// F5 : Docker a pu s'installer sur un serveur qui ne l'avait pas.
    pub(super) fn oublier_l_absence_de_docker(&self) {
        oublier_les_sans_docker();
        suivre_docker_partout();
    }

    /// La ligne `cle` du panneau actif devient la choisie. Faux si elle n'y est plus.
    pub(super) fn choisir_de_docker(&mut self, cle: &str) -> bool {
        let Some(id) = IdDeLigne::lire(cle) else {
            return false;
        };
        let mut choisie = false;
        self.faire(|nav| choisie = nav.panneau_mut().choisir_de_docker(&id));
        choisie
    }

    pub(super) fn plier_de_docker(&mut self, cle: &str) {
        if let Some(id) = IdDeLigne::lire(cle) {
            self.faire(|nav| nav.panneau_mut().basculer_de_docker(&id));
        }
    }

    /// Double-clic : comme Entrée sur elle.
    pub(super) fn ouvrir_de_docker(&mut self, cle: &str) {
        if self.choisir_de_docker(cle) {
            self.ouvrir_la_ligne_de_docker();
        }
    }

    /// Un projet ouvre son dossier dans l'onglet, « Sans projet » se plie, un conteneur s'ouvre dans un terminal (R2565).
    fn ouvrir_la_ligne_de_docker(&mut self) {
        match self.nav.panneau().ligne_de_docker() {
            Some(LigneDeDocker::Projet { .. }) => self.ouvrir_le_projet(false),
            Some(LigneDeDocker::Seuls { .. }) => {
                self.faire(|nav| nav.panneau_mut().basculer_de_docker(&IdDeLigne::Seuls));
            }
            Some(LigneDeDocker::Conteneur(_)) => self.ouvrir_le_conteneur(),
            None => {}
        }
    }

    /// Le dossier du projet choisi, dans l'onglet ou dans un nouvel onglet ; inconnu, la barre d'état dit pourquoi.
    pub(super) fn ouvrir_le_projet(&mut self, nouvel_onglet: bool) {
        match self.nav.panneau().dossier_du_projet() {
            Some(dossier) => self.ouvrir_le_lieu(Lieu::ailleurs(dossier), nouvel_onglet),
            None => {
                let refus = self.nav.panneau().projet_choisi().map(refus_du_projet);
                if let Some(refus) = refus {
                    self.dire(format!("{refus}."));
                }
            }
        }
    }

    /// Un bouton d'une ligne, qui devient la choisie.
    pub(super) fn bouton_de_docker(&mut self, cle: &str, bouton: BoutonDeDocker, nouvel: bool) {
        if !self.choisir_de_docker(cle) {
            return;
        }
        match bouton {
            BoutonDeDocker::Ouvrir => self.ouvrir_le_projet(nouvel),
            BoutonDeDocker::Terminal => self.action(Action::Terminal),
            BoutonDeDocker::ClaudeCode => self.action(Action::ClaudeCode),
            BoutonDeDocker::Codex => self.action(Action::Codex),
            BoutonDeDocker::Entrer => self.entrer_dans_le_conteneur(),
            BoutonDeDocker::Demarrer => self.faire_a_docker(GesteDocker::Demarrer),
            BoutonDeDocker::Journaux => self.voir_les_journaux(),
        }
    }

    /// Une touche devant les conteneurs. Vrai si elle y a son propre sens, ou n'en a aucun.
    pub(super) fn touche_de_docker(&mut self, touche: Touche) -> bool {
        if self.nav.panneau().docker().is_none() {
            return false;
        }
        if touche == Touche::FermerRecherche && self.prepare_une_question() {
            self.annuler_la_question();
            return true;
        }
        let page = {
            let (_, hauteur) = self.rangees();
            ((hauteur / LIGNE) as isize - 1).max(1)
        };
        let pas = match touche {
            Touche::Fleche { sens, .. } => match sens {
                Sens::Haut => Pas::De(-1),
                Sens::Bas => Pas::De(1),
                Sens::Gauche => Pas::Replier,
                Sens::Droite => Pas::Deplier,
            },
            Touche::Page { vers_le_bas, .. } => Pas::De(if vers_le_bas { page } else { -page }),
            Touche::Debut { .. } => Pas::Debut,
            Touche::Fin { .. } => Pas::Fin,
            Touche::Ouvrir if self.nav.panneau().parc().is_some() => {
                self.ouvrir_la_ligne_de_docker();
                return true;
            }
            Touche::MenuContextuel => {
                self.menu_de_docker_au_clavier();
                return true;
            }
            Touche::Tout | Touche::EnGrand | Touche::Vue(_) | Touche::Ranger { .. } => return true,
            _ => return false,
        };
        self.voir_la_ligne_de_docker();
        self.faire(|nav| nav.panneau_mut().marcher_dans_docker(pas));
        true
    }

    /// La ligne choisie se fera voir quand l'actif se montrera.
    fn voir_la_ligne_de_docker(&mut self) {
        let actif = self.nav.actif();
        if let Some(vue) = self.vue_mut(actif) {
            vue.docker.appel = vue.docker.appel.wrapping_add(1);
        }
    }
}
