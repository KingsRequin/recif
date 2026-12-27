//! Ce qu'on demande à un conteneur, ou à un projet entier : un terminal, ses journaux, démarrer, arrêter, redémarrer
//! (tâche 13c). Une action part toujours de ce qui se montre, figé ; sa fin se relit, et se dit à la fenêtre qui l'a demandée.

use std::sync::Arc;

use recif_core::distant::Alias;
use recif_core::distant::commande::{Cibles, CommandeDeTerminal};
use recif_core::distant::docker::{
    ActionDocker, Constat, Conteneur, EtatDuConteneur, GesteDocker, IdConteneur, PanneDocker, Parc,
    Projet,
};

use super::fin::Fin;
use crate::ailleurs::tenus;
use crate::choix;
use crate::exterieur::{self, Programme};
use crate::incidents::sur_la_boucle;
use crate::liaison::avis::{GesteDit, dire_avec_un_geste};
use crate::liaison::{Liaison, a_chaque_fenetre};
use crate::ouvriers::agir_sur_docker;
use crate::panneau::LigneDeDocker;
use crate::raccourcis;

const DEJA_EN_COURS: &str = "Une action est déjà en cours";
pub(super) const PROJET_PARTI: &str = "Ce projet n'est plus là.";
pub(super) const CONTENEUR_PARTI: &str = "Ce conteneur n'est plus là.";

/// Pourquoi rien ne peut se faire de ce conteneur pour l'instant.
fn refus_s_il_est_tenu(alias: &Alias, id: &IdConteneur) -> Option<&'static str> {
    let tenu = tenus::tenu(alias, id)?;
    Some(match tenu.fin_inconnue {
        true => raccourcis::pour_actualiser("Récif ne sait pas si c'est fini :", "voir"),
        false => DEJA_EN_COURS,
    })
}

/// Vrai si une action en cours finira d'elle-même : un essai ne retient pas la sienne.
pub(in crate::liaison) fn une_action_finira() -> bool {
    let retient = |alias: &Alias| {
        exterieur::avec(|e| (e.fictif()).is_some_and(|f| f.lieux.retient_les_actions(alias)))
    };
    !tenus::serveurs_occupes().iter().all(retient)
}

/// Faux si l'action court peut-être encore : personne n'en a vu la fin, et la liste relue ne la montre pas faite.
fn fin_sue(resultat: &Result<Constat, PanneDocker>) -> bool {
    let cause = match resultat {
        Ok(constat) if constat.fait => None,
        Ok(constat) => constat.cause,
        Err(panne) => Some(*panne),
    };
    !matches!(cause, Some(PanneDocker::TropLong | PanneDocker::Incertaine))
}

/// Pourquoi aucun terminal ne s'ouvre dans ce conteneur ; vide s'il s'ouvre.
pub(super) fn refus_d_y_entrer(alias: &Alias, conteneur: &Conteneur) -> &'static str {
    if let Some(refus) = refus_s_il_est_tenu(alias, &conteneur.id) {
        return refus;
    }
    match conteneur.etat {
        EtatDuConteneur::EnMarche => "",
        EtatDuConteneur::Arrete => "Il est arrêté",
        EtatDuConteneur::JamaisDemarre => "Il n'a jamais démarré",
        EtatDuConteneur::EnPause => "Il est en pause",
        EtatDuConteneur::EnBoucle => "Il redémarre en boucle",
        EtatDuConteneur::EnSuppression => "Docker est en train de le supprimer",
        EtatDuConteneur::Mort => "Docker n'a pas fini de le supprimer",
        EtatDuConteneur::Inconnu => "Récif ne connaît pas son état",
    }
}

/// `refus`, sinon celui d'un PC sans Windows Terminal ; vide si un terminal peut s'ouvrir.
pub(super) fn ou_sans_terminal(refus: &'static str) -> &'static str {
    match refus {
        "" if !choix::terminal() => "Windows Terminal n'est pas installé",
        refus => refus,
    }
}

/// Pourquoi ce geste ne sert à rien sur ce conteneur ; vide s'il sert.
pub(super) fn refus_du_geste(
    alias: &Alias,
    geste: GesteDocker,
    conteneur: &Conteneur,
) -> &'static str {
    let etat = conteneur.etat;
    let sert = match geste {
        GesteDocker::Demarrer => etat.se_demarre(),
        GesteDocker::Arreter | GesteDocker::Redemarrer => etat.tourne(),
    };
    if sert && tenus::tenu(alias, &conteneur.id).is_none() {
        return "";
    }
    match refus_d_y_entrer(alias, conteneur) {
        "" => "Il est déjà en marche",
        refus => refus,
    }
}

/// Pourquoi ce geste ne sert à rien sur ce projet entier ; vide s'il sert.
pub(super) fn refus_du_geste_entier(
    alias: &Alias,
    geste: GesteDocker,
    projet: &Projet,
) -> &'static str {
    let un = |f: &dyn Fn(&Conteneur) -> bool| projet.vises().any(f);
    let mut tenus = projet
        .vises()
        .filter_map(|c| refus_s_il_est_tenu(alias, &c.id));
    if let Some(refus) = tenus.next() {
        return refus;
    }
    match (projet.vises().count(), geste) {
        (0, _) => "Ses conteneurs ont été lancés à part",
        (nombre, _) if nombre > Cibles::MAX => "Il a trop de conteneurs",
        (_, GesteDocker::Demarrer) if !un(&|c| c.etat.se_demarre()) => "Rien n'y est arrêté",
        (_, GesteDocker::Arreter | GesteDocker::Redemarrer) if !un(&|c| c.etat.tourne()) => {
            "Rien n'y est en marche"
        }
        _ => "",
    }
}

/// Le programme d'un terminal dans un conteneur, ou sur ses journaux.
fn programme(alias: &Alias, id: &IdConteneur, sudo: bool, journaux: bool) -> Programme {
    let id = id.clone();
    Programme::Distant {
        alias: alias.clone(),
        quoi: match journaux {
            true => CommandeDeTerminal::Journaux { id, sudo },
            false => CommandeDeTerminal::DansConteneur { id, sudo },
        },
    }
}

/// Une liste relue vaut pour toutes les fenêtres qui montrent ces conteneurs.
pub(super) fn montrer_partout(alias: &Alias, parc: &Parc) {
    let (alias, parc) = (alias.clone(), parc.clone());
    a_chaque_fenetre(move |liaison| liaison.recevoir_le_parc(&alias, &parc));
}

/// L'action a fini, bien ou mal : ce qui est relu se montre, puis sa phrase va à la fenêtre `numero`, ou à une autre si elle
/// est fermée.
fn finir(
    numero: u64,
    alias: &Alias,
    action: &ActionDocker,
    resultat: &Result<Constat, PanneDocker>,
) {
    tenus::finir(alias, action, fin_sue(resultat));
    match resultat {
        Ok(constat) => montrer_partout(alias, &constat.parc),
        Err(_) => a_chaque_fenetre(Liaison::montrer_les_panneaux),
    }
    let fin = Fin::de(alias, action, resultat);
    let journaux = fin
        .journaux
        .map(|id| GesteDit::Journaux(programme(alias, &id, action.avec_sudo(), true)));
    dire_avec_un_geste(numero, fin.texte, journaux);
}

impl Liaison {
    /// Le conteneur choisi, son serveur, et s'il a été lu par `sudo`.
    fn conteneur_choisi(&self) -> Option<(Alias, Conteneur, bool)> {
        let panneau = self.nav.panneau();
        match panneau.ligne_de_docker()? {
            LigneDeDocker::Conteneur(conteneur) => Some((
                panneau.docker()?.clone(),
                conteneur.clone(),
                panneau.parc()?.avec_sudo,
            )),
            LigneDeDocker::Projet { .. } | LigneDeDocker::Seuls { .. } => None,
        }
    }

    /// Un terminal dans le conteneur choisi (R2576).
    pub(super) fn entrer_dans_le_conteneur(&mut self) {
        let Some((alias, conteneur, sudo)) = self.conteneur_choisi() else {
            return;
        };
        match ou_sans_terminal(refus_d_y_entrer(&alias, &conteneur)) {
            "" => self.lancer_programme(programme(&alias, &conteneur.id, sudo, false)),
            refus => self.dire(format!("{refus}.")),
        }
    }

    /// Ses journaux, qui suivent, dans un terminal.
    pub(super) fn voir_les_journaux(&mut self) {
        if let Some((alias, conteneur, sudo)) = self.conteneur_choisi() {
            self.lancer_programme(programme(&alias, &conteneur.id, sudo, true));
        }
    }

    /// Entrée ou double-clic sur un conteneur : en marche, on y entre ; sinon, ses journaux disent pourquoi (R2565).
    pub(super) fn ouvrir_le_conteneur(&mut self) {
        match self.conteneur_choisi() {
            Some((_, conteneur, _)) if conteneur.etat == EtatDuConteneur::EnMarche => {
                self.entrer_dans_le_conteneur();
            }
            _ => self.voir_les_journaux(),
        }
    }

    /// Démarrer, arrêter ou redémarrer la ligne choisie, conteneur ou projet entier. Démarrer part sans question (R2570).
    pub(super) fn faire_a_docker(&mut self, geste: GesteDocker) {
        let panneau = self.nav.panneau();
        let (Some(alias), Some(parc)) = (panneau.docker().cloned(), panneau.parc()) else {
            return;
        };
        let Some(ligne) = panneau.ligne_de_docker() else {
            return;
        };
        let (refus, action) = match ligne {
            LigneDeDocker::Conteneur(conteneur) => (
                refus_du_geste(&alias, geste, conteneur),
                parc.viser(geste, &conteneur.id),
            ),
            LigneDeDocker::Projet { projet, .. } => (
                refus_du_geste_entier(&alias, geste, projet),
                parc.viser_le_projet(geste, &projet.nom),
            ),
            LigneDeDocker::Seuls { .. } => return,
        };
        let visee = ligne.id();
        if !refus.is_empty() {
            return self.dire(format!("{refus}."));
        }
        match (geste, action) {
            (GesteDocker::Demarrer, Some(action)) => self.lancer_sur_docker(alias, action),
            (GesteDocker::Demarrer, None) => {}
            (GesteDocker::Arreter | GesteDocker::Redemarrer, _) => {
                self.relire_avant_la_question(alias, visee, geste);
            }
        }
    }

    /// `action` part. Elle ne s'arrête plus : ni l'onglet ni la fenêtre qui se ferment n'y changent rien (R2572).
    pub(in crate::liaison) fn lancer_sur_docker(&mut self, alias: Alias, action: ActionDocker) {
        if !tenus::prendre(&alias, &action) {
            return self.dire(format!("{DEJA_EN_COURS}."));
        }
        let numero = self.numero;
        let (chez, faite) = (alias.clone(), action.clone());
        let retour = move |resultat| {
            let (alias, action) = (chez.clone(), faite.clone());
            sur_la_boucle(
                || "la fin d'une action sur Docker",
                move || finir(numero, &alias, &action, &resultat),
            );
        };
        agir_sur_docker(alias, action, Arc::new(retour));
        a_chaque_fenetre(Liaison::montrer_les_panneaux);
    }

    /// Les conteneurs de `alias` viennent d'être relus, pour une action ou une question.
    fn recevoir_le_parc(&mut self, alias: &Alias, parc: &Parc) {
        if self.nav.recevoir_le_parc(alias, parc) {
            self.montrer_les_panneaux();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La raison du conteneur passe d'abord : installer un terminal n'y changerait rien.
    #[test]
    fn sans_windows_terminal_un_conteneur_dit_pourquoi_on_n_y_entre_pas() {
        assert_eq!(ou_sans_terminal(""), "");
        choix::poser_terminal(false);
        assert!(ou_sans_terminal("").starts_with("Windows Terminal"));
        assert_eq!(ou_sans_terminal("Il est arrêté"), "Il est arrêté");
    }
}
