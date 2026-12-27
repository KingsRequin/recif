//! « Arrêter « web » ? » : la question d'une action sur Docker. Elle porte l'action figée qui partira : un F5, un autre onglet ou
//! un autre choix, derrière elle, n'y changent rien (R2570, R2571).

use recif_core::citation::sans_delimiteurs;
use recif_core::distant::Alias;
use recif_core::distant::docker::{ActionDocker, GesteDocker};

use recif_ui::SigneDeBoite;

use super::Boite;
use crate::liaison::Liaison;
use crate::liaison::docker::{en_liste, nom_court};

/// Au-delà, les conteneurs d'un projet se comptent.
const NOMS_MAX: usize = 5;

pub(in crate::liaison) struct QuestionDeDocker {
    pub(in crate::liaison) alias: Alias,
    pub(in crate::liaison) action: ActionDocker,
}

impl QuestionDeDocker {
    fn redemarre(&self) -> bool {
        self.action.geste() == GesteDocker::Redemarrer
    }

    /// Ceux que Docker effacera, à la seule condition de ce geste : redémarrer n'efface que s'il échoue.
    fn effaces(&self) -> Vec<&str> {
        let jetables = self.action.jetables().filter(|_| !self.redemarre());
        jetables.map(|c| c.nom.as_str()).collect()
    }

    /// Rien ne s'efface sans que le bouton le dise (R2574).
    fn bouton(&self) -> &'static str {
        match self.action.geste() {
            GesteDocker::Demarrer => "Démarrer",
            GesteDocker::Arreter if self.effaces().is_empty() => "Arrêter",
            GesteDocker::Arreter => "Arrêter et effacer",
            GesteDocker::Redemarrer => "Redémarrer",
        }
    }

    pub(super) fn signe(&self) -> SigneDeBoite {
        match self.redemarre() {
            true => SigneDeBoite::Relance,
            false => SigneDeBoite::Arret,
        }
    }

    fn projet(&self) -> Option<String> {
        self.action.projet().map(nom_court)
    }

    /// Ceux qui s'arrêteront ou redémarreront, et ceux que l'arrêt trouvera déjà arrêtés.
    fn touches(&self) -> (Vec<&str>, Vec<&str>) {
        let (mut touches, mut deja) = (Vec::new(), Vec::new());
        for vise in self.action.vises() {
            match !self.redemarre() && vise.etat.se_demarre() {
                true => deja.push(vise.nom.as_str()),
                false => touches.push(vise.nom.as_str()),
            }
        }
        (touches, deja)
    }

    fn titre(&self) -> String {
        let Some(projet) = self.projet().filter(|_| self.action.entier()) else {
            let nom = nom_court(&self.action.vises()[0].nom);
            return format!("{} « {nom} » ?", self.bouton());
        };
        let (touches, deja) = self.touches();
        let geste = match self.redemarre() {
            true => "Redémarrer",
            false => "Arrêter",
        };
        match (touches.len(), deja.is_empty()) {
            (1, true) => format!("{geste} le conteneur de « {projet} » ?"),
            (1, false) => format!("{geste} le conteneur de « {projet} » qui tourne ?"),
            (n, true) => format!("{geste} les {n} conteneurs de « {projet} » ?"),
            (n, false) => format!("{geste} les {n} conteneurs de « {projet} » qui tournent ?"),
        }
    }

    /// Une ligne vide sépare ses phrases.
    fn message(&self) -> String {
        let alias = self.alias.texte();
        let mut phrases = match self.action.entier() {
            true => self.d_un_projet(alias),
            false => self.d_un_conteneur(alias),
        };
        phrases.extend(self.sans_reseau());
        if !self.action.ordre_sur() {
            phrases.push("Récif n'est pas sûr de l'ordre à suivre entre eux.".to_owned());
        }
        if self.action.avec_sudo() {
            phrases.push("Récif le fera avec sudo.".to_owned());
        }
        phrases.join("\n\n")
    }

    /// Ce que devient ce qu'il sert.
    fn suite(&self) -> &'static str {
        match (self.redemarre(), self.effaces().is_empty()) {
            (true, _) => "redémarrera : ce qu'il sert ne répondra plus pendant quelques secondes.",
            (false, true) => {
                "s'arrêtera : ce qu'il sert ne répondra plus tant qu'il n'est pas redémarré."
            }
            (false, false) => "s'arrêtera : ce qu'il sert ne répondra plus.",
        }
    }

    fn d_un_conteneur(&self, alias: &str) -> Vec<String> {
        let lequel = match self.projet() {
            Some(projet) => format!("Ce conteneur de « {projet} », sur {alias},"),
            None => format!("Ce conteneur, sur {alias},"),
        };
        let mut phrases = vec![format!("{lequel} {}", self.suite())];
        match (self.action.jetables().next(), self.redemarre()) {
            (None, _) => {}
            (Some(_), false) => phrases.push(
                "Ce conteneur s'efface quand il s'arrête, avec ce qu'il contient : il ne pourra pas redémarrer."
                    .to_owned(),
            ),
            (Some(_), true) => phrases.push(
                "Si Docker n'arrive pas à le redémarrer, il l'effacera, avec ce qu'il contient."
                    .to_owned(),
            ),
        }
        phrases
    }

    fn d_un_projet(&self, alias: &str) -> Vec<String> {
        let mut phrases = Vec::new();
        if self.action.plusieurs_dossiers() {
            phrases.push(
                "Ses conteneurs viennent de plusieurs dossiers : ce sont peut-être plusieurs projets du même nom."
                    .to_owned(),
            );
        }
        let (touches, deja) = self.touches();
        phrases.push(format!("Sur {alias} : {}.", cites(&touches)));
        phrases.push(format!("Ce projet {}", self.suite()));
        let jetables: Vec<_> = self.action.jetables().map(|c| c.nom.as_str()).collect();
        let noms = cites(&jetables);
        match (self.redemarre(), jetables.len()) {
            (_, 0) => {}
            (false, 1) => phrases.push(format!(
                "{noms} s'efface quand il s'arrête, avec ce qu'il contient."
            )),
            (false, _) => phrases.push(format!(
                "{noms} s'effacent quand ils s'arrêtent, avec ce qu'ils contiennent."
            )),
            (true, 1) => phrases.push(format!(
                "Si Docker n'arrive pas à redémarrer {noms}, il l'effacera, avec ce qu'il contient."
            )),
            (true, _) => phrases.push(format!(
                "Si Docker n'arrive pas à redémarrer {noms}, il les effacera, avec ce qu'ils contiennent."
            )),
        }
        let arretes = self.action.vises().iter().filter(|c| c.etat.se_demarre());
        match (self.redemarre(), arretes.count()) {
            (_, 0) => {}
            (false, 1) => phrases.push(format!("{} est déjà arrêté.", cites(&deja))),
            (false, _) => phrases.push(format!("{} sont déjà arrêtés.", cites(&deja))),
            (true, 1) => phrases.push("Celui qui est arrêté démarrera aussi.".to_owned()),
            (true, n) => phrases.push(format!("Les {n} qui sont arrêtés démarreront aussi.")),
        }
        phrases
    }

    /// Ceux qui ne sont pas visés, et que ce geste prive de réseau (R2675). Ils ne le retrouvent qu'en redémarrant ; et
    /// jamais, si celui qui le prête est effacé.
    fn sans_reseau(&self) -> Option<String> {
        let coupes: Vec<_> = (self.action.coupes().iter())
            .map(|c| c.nom.as_str())
            .collect();
        let noms = cites(&coupes);
        let par = match self.action.entier() {
            true => "par le réseau de ce projet",
            false => "par son réseau",
        };
        let pour_de_bon = !self.effaces().is_empty();
        Some(match (coupes.len(), pour_de_bon) {
            (0, _) => return None,
            (1, true) => format!("{noms} passe {par} : il n'y aura plus accès."),
            (_, true) => format!("{noms} passent {par} : ils n'y auront plus accès."),
            (1, false) => format!(
                "{noms} passe {par} : il n'y aura plus accès tant qu'il n'aura pas redémarré lui aussi."
            ),
            (_, false) => format!(
                "{noms} passent {par} : ils n'y auront plus accès tant qu'ils n'auront pas redémarré eux aussi."
            ),
        })
    }
}

/// « a », « b » et 3 autres.
fn cites(noms: &[&str]) -> String {
    sans_delimiteurs(&en_liste(noms.iter().copied(), NOMS_MAX))
}

impl Liaison {
    pub(in crate::liaison) fn demander_a_docker(&mut self, question: QuestionDeDocker) {
        let (titre, message, bouton) = (question.titre(), question.message(), question.bouton());
        self.demander_confirmation(Boite::Docker(question), titre, message, bouton);
    }
}
