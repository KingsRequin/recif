//! Le menu d'un projet ou d'un conteneur, dans la vue des conteneurs : « ⋯ », le clic droit et la touche Menu. Et celui d'un serveur de la
//! barre latérale, d'où s'ouvrent aussi ses conteneurs.

use recif_core::assistants::Assistant;
use recif_core::citation::sans_delimiteurs;
use recif_core::distant::docker::{Conteneur, EtatDuConteneur, GesteDocker, Projet};
use recif_core::distant::{Ailleurs, Alias, Hote};
use recif_core::historique::Lieu;
use recif_ui::{ActionUi, LigneAction};

use super::gestes::{
    CONTENEUR_PARTI, PROJET_PARTI, ou_sans_terminal, refus_d_y_entrer, refus_du_geste,
    refus_du_geste_entier,
};
use super::{en_liste, refus_du_projet};
use crate::choix;
use crate::liaison::Liaison;
use crate::liaison::actions::depuis_ui;
use crate::liaison::menus::GenreMenu;
use crate::panneau::{IdDeLigne, LigneDeDocker, Panneau};
use crate::raccourcis;

fn ligne(action: ActionUi, libelle: &str, raccourci: &str, refus: &str) -> LigneAction {
    LigneAction {
        action,
        libelle: libelle.into(),
        raccourci: raccourci.into(),
        active: refus.is_empty(),
        pourquoi: refus.into(),
        vise_un_dossier: true,
        ..LigneAction::default()
    }
}

fn separateur() -> LigneAction {
    LigneAction {
        separateur: true,
        ..LigneAction::default()
    }
}

/// Au-delà, l'infobulle de « Démarrer tout » compte.
const NOMS_MAX: usize = 3;

const GESTES: [(ActionUi, GesteDocker); 3] = [
    (ActionUi::Demarrer, GesteDocker::Demarrer),
    (ActionUi::Arreter, GesteDocker::Arreter),
    (ActionUi::Redemarrer, GesteDocker::Redemarrer),
];

/// Les lignes du menu de la ligne choisie ; aucune sur « Sans projet ».
pub(in crate::liaison) fn vues_de_docker(panneau: &Panneau) -> Vec<LigneAction> {
    let Some(alias) = panneau.docker() else {
        return Vec::new();
    };
    match panneau.ligne_de_docker() {
        Some(LigneDeDocker::Projet { projet, .. }) => vues_du_projet(alias, projet),
        Some(LigneDeDocker::Conteneur(conteneur)) => vues_du_conteneur(alias, conteneur),
        Some(LigneDeDocker::Seuls { .. }) | None => Vec::new(),
    }
}

/// Démarrer, arrêter et redémarrer ; « … » : une question d'abord.
fn vues_des_gestes(
    libelles: [&str; 3],
    refus: impl Fn(GesteDocker) -> &'static str,
) -> impl Iterator<Item = LigneAction> {
    let lignes = GESTES.into_iter().zip(libelles);
    let vues =
        lignes.map(move |((action, geste), libelle)| ligne(action, libelle, "", refus(geste)));
    std::iter::once(separateur()).chain(vues.collect::<Vec<_>>())
}

fn vues_du_conteneur(alias: &Alias, conteneur: &Conteneur) -> Vec<LigneAction> {
    let entree = |en_marche: bool| match en_marche == (conteneur.etat == EtatDuConteneur::EnMarche)
    {
        true => "Entrée",
        false => "",
    };
    let refus = ou_sans_terminal(refus_d_y_entrer(alias, conteneur));
    let mut vues = vec![
        ligne(
            ActionUi::Terminal,
            "Terminal dans ce conteneur",
            entree(true),
            refus,
        ),
        ligne(
            ActionUi::Journaux,
            "Voir les journaux",
            entree(false),
            ou_sans_terminal(""),
        ),
    ];
    vues.extend(vues_des_gestes(
        ["Démarrer", "Arrêter…", "Redémarrer…"],
        |geste| refus_du_geste(alias, geste, conteneur),
    ));
    vues
}

/// Aucune question ne le dira : « Démarrer tout » relance aussi une préparation finie, ou celui qu'on avait arrêté (R2570).
fn qui_demarre(projet: &Projet) -> String {
    let arretes: Vec<_> = (projet.vises().filter(|c| c.etat.se_demarre()))
        .map(|c| c.nom.as_str())
        .collect();
    let sont = match arretes.len() {
        1 => "qui est arrêté",
        _ => "qui sont arrêtés",
    };
    let noms = sans_delimiteurs(&en_liste(arretes.into_iter(), NOMS_MAX));
    format!("Démarre {noms}, {sont}")
}

fn vues_du_projet(alias: &Alias, projet: &Projet) -> Vec<LigneAction> {
    let refus = refus_du_projet(projet);
    let dans_un_onglet = ActionUi::OuvrirNouvelOnglet;
    let mut vues = vec![
        ligne(ActionUi::Ouvrir, "Ouvrir son dossier", "Entrée", refus),
        ligne(dans_un_onglet, "Ouvrir dans un nouvel onglet", "", refus),
        separateur(),
        ligne(ActionUi::Terminal, "Terminal", "", ou_sans_terminal(refus)),
    ];
    let assistants = choix::assistants_d_un_serveur();
    for (assistant, action) in [
        (Assistant::ClaudeCode, ActionUi::ClaudeCode),
        (Assistant::Codex, ActionUi::Codex),
    ] {
        if assistants.a(assistant) {
            let touche = (assistants.commande(assistant)).map_or("", raccourcis::texte);
            vues.push(ligne(action, assistant.titre(), touche, refus));
        }
    }
    vues.extend(vues_des_gestes(
        ["Démarrer tout", "Arrêter tout…", "Redémarrer tout…"],
        |geste| refus_du_geste_entier(alias, geste, projet),
    ));
    let demarrer = vues.iter_mut().find(|l| l.action == ActionUi::Demarrer);
    if let Some(ligne) = demarrer.filter(|ligne| ligne.active) {
        ligne.pourquoi = qui_demarre(projet).into();
    }
    vues
}

/// Les lignes du menu d'un serveur de la barre latérale.
pub(in crate::liaison) fn vues_du_serveur() -> Vec<LigneAction> {
    let dans_un_onglet = ActionUi::OuvrirNouvelOnglet;
    vec![
        ligne(ActionUi::Ouvrir, "Ouvrir", "", ""),
        ligne(dans_un_onglet, "Ouvrir dans un nouvel onglet", "", ""),
        separateur(),
        ligne(ActionUi::Docker, "Docker", "", ""),
        ligne(
            ActionUi::DockerNouvelOnglet,
            "Docker dans un nouvel onglet",
            "",
            "",
        ),
    ]
}

pub(super) fn partie_de_la(visee: &IdDeLigne) -> &'static str {
    match visee {
        IdDeLigne::Conteneur(_) => CONTENEUR_PARTI,
        IdDeLigne::Projet(_) | IdDeLigne::Seuls => PROJET_PARTI,
    }
}

impl Liaison {
    /// Le clic droit sur la ligne `cle`, au point (`x`, `y`) de la fenêtre, ou ce qui l'y remplace et que le menu ne couvre
    /// pas, de cette `hauteur` : elle devient la choisie. « Sans projet » n'a pas de menu.
    pub(in crate::liaison) fn menu_de_docker(
        &mut self,
        cle: &str,
        (x, y): (f32, f32),
        hauteur: f32,
    ) {
        if self.boite.is_none()
            && self.choisir_de_docker(cle)
            && !vues_de_docker(self.nav.panneau()).is_empty()
        {
            self.ouvrir_menu(GenreMenu::Docker, (x, y + hauteur), y, None);
            if let Some(menu) = &mut self.menu_actions {
                menu.de_docker = IdDeLigne::lire(cle);
            }
        }
    }

    /// La touche Menu : sous la ligne choisie, dont la vue rend la place par [`Self::menu_de_docker`].
    pub(super) fn menu_de_docker_au_clavier(&mut self) {
        if self.boite.is_some() || vues_de_docker(self.nav.panneau()).is_empty() {
            return;
        }
        let actif = self.nav.actif();
        if let Some(vue) = self.vue_mut(actif) {
            vue.docker.menu = vue.docker.menu.wrapping_add(1);
        }
        self.montrer();
    }

    /// Une relecture a ôté la ligne sur laquelle le menu s'est ouvert : le menu se ferme, et le dit.
    pub(in crate::liaison) fn suivre_le_menu_de_docker(&mut self) {
        let visee = (self.menu_actions.as_ref()).and_then(|menu| menu.de_docker.as_ref());
        let lignes = self.nav.panneau().lignes_de_docker();
        let partie = visee.filter(|id| lignes.iter().all(|ligne| ligne.id() != **id));
        if let Some(phrase) = partie.map(partie_de_la) {
            self.fermer_menu_actions();
            self.dire(phrase.to_owned());
        }
    }

    /// Une ligne du menu d'un projet ou d'un conteneur : elle vise celui du clic, même si un autre a été choisi depuis.
    pub(in crate::liaison) fn choisir_pour_docker(&mut self, action: ActionUi) {
        let visee = (self.menu_actions.as_mut()).and_then(|menu| menu.de_docker.take());
        self.fermer_menu_actions();
        let Some(visee) = visee else {
            return;
        };
        if !self.choisir_de_docker(&visee.cle()) {
            return self.dire(partie_de_la(&visee).to_owned());
        }
        if let Some((_, geste)) = GESTES.into_iter().find(|(sienne, _)| *sienne == action) {
            return self.faire_a_docker(geste);
        }
        match (action, &visee) {
            (ActionUi::Terminal, IdDeLigne::Conteneur(_)) => self.entrer_dans_le_conteneur(),
            (ActionUi::Journaux, IdDeLigne::Conteneur(_)) => self.voir_les_journaux(),
            (ActionUi::Ouvrir, _) => self.ouvrir_le_projet(false),
            (ActionUi::OuvrirNouvelOnglet, _) => self.ouvrir_le_projet(true),
            _ => {
                if let Some(action) = depuis_ui(action) {
                    self.action(action);
                }
            }
        }
    }

    /// Le clic droit sur la ligne `rang` de la section « Ailleurs » : le menu d'un serveur, rien ailleurs.
    pub(in crate::liaison) fn menu_de_l_hote(&mut self, rang: usize, x: f32, y: f32) {
        let hote = match self.barre.hotes().lieu(rang) {
            Some(Ailleurs::Depart(Hote::Serveur(alias))) => alias,
            _ => return,
        };
        if self.boite.is_some() || !self.quitter_le_renommage() {
            return;
        }
        self.ouvrir_menu(GenreMenu::Serveur, (x, y), y, None);
        if let Some(menu) = &mut self.menu_actions {
            menu.serveur = Some(hote);
        }
    }

    /// Une ligne du menu d'un serveur : celui du clic, même si la barre a changé depuis.
    pub(in crate::liaison) fn choisir_pour_le_serveur(&mut self, action: ActionUi) {
        let alias = self.menu_actions.as_ref().and_then(|m| m.serveur.clone());
        self.fermer_menu_actions();
        let Some(alias) = alias else {
            return;
        };
        let (lieu, nouvel_onglet) = match action {
            ActionUi::Ouvrir => (Ailleurs::Depart(Hote::Serveur(alias)), false),
            ActionUi::OuvrirNouvelOnglet => (Ailleurs::Depart(Hote::Serveur(alias)), true),
            ActionUi::Docker => (Ailleurs::Docker(alias), false),
            ActionUi::DockerNouvelOnglet => (Ailleurs::Docker(alias), true),
            _ => return,
        };
        self.ouvrir_le_lieu(Lieu::ailleurs(lieu), nouvel_onglet);
    }
}
