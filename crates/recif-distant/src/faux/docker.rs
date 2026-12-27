//! Le Docker d'un faux serveur : des conteneurs en mémoire, que la vraie lecture relit comme une réponse de Docker, et des pannes à la
//! demande.

use std::collections::{HashMap, HashSet};
use std::sync::PoisonError;

use recif_core::apercu::Jeton;
use recif_core::distant::commande::CommandeDocker;
use recif_core::distant::docker::{
    ActionDocker, Constat, IdConteneur, PanneDocker, Parc, Reglages, lire, lire_les_reglages,
};
use recif_core::distant::{Alias, Hote, Panne};

use super::Faux;
use crate::docker::{Docker, ReglagesLus, conduire, tout_relire};

/// Les champs d'un conteneur, comme la vraie commande les rend.
type Champs = [String; 10];

const ID: usize = 0;
const ETAT: usize = 3;
const STATUT: usize = 4;
const PONCTUEL: usize = 8;
const DEPEND_DE: usize = 9;

#[derive(Default)]
pub(super) struct FauxDocker {
    conteneurs: Vec<Champs>,
    /// Combien ont été faits en tout : chacun a son identifiant.
    faits: u64,
    commandes: Vec<CommandeDocker>,
    panne: Option<PanneDocker>,
    lectures_a_rater: Vec<PanneDocker>,
    reglages_a_rater: Vec<PanneDocker>,
    actions_a_rater: Vec<PanneDocker>,
    /// Celui dont chacun emprunte le réseau.
    reseaux: HashMap<IdConteneur, IdConteneur>,
    /// Ceux qu'il efface dès qu'ils s'arrêtent.
    jetables: HashSet<IdConteneur>,
    /// Ceux qui partiront, un par lecture des réglages, juste avant elle.
    fuyards: Vec<IdConteneur>,
    /// Ceux que Docker refuse de démarrer, et pourquoi.
    refuses: HashMap<IdConteneur, PanneDocker>,
    /// Ceux qui finissent aussitôt démarrés, sans erreur.
    brefs: HashSet<IdConteneur>,
    reessais: usize,
    /// Ses lectures en cours, et le plus qu'il y en ait eu à la fois.
    en_cours: usize,
    au_plus: usize,
    par_sudo: bool,
    retenues: bool,
}

impl FauxDocker {
    fn neuf(&mut self) -> IdConteneur {
        self.faits += 1;
        IdConteneur::new(&format!("{:016x}", self.faits).repeat(4)).expect("64 chiffres")
    }

    /// Note la commande, et échoue si un essai l'a prévu.
    fn commencer(&mut self, commande: &CommandeDocker) -> Result<(), PanneDocker> {
        self.commandes.push(commande.clone());
        let a_rater = match commande {
            CommandeDocker::Lister => &mut self.lectures_a_rater,
            CommandeDocker::Reglages(_) => &mut self.reglages_a_rater,
            _ => &mut self.actions_a_rater,
        };
        if !a_rater.is_empty() {
            return Err(a_rater.remove(0));
        }
        self.panne.map_or(Ok(()), Err)
    }

    fn en_marche(&self, id: &IdConteneur) -> bool {
        let lui = self.conteneurs.iter().find(|c| c[ID] == id.texte());
        lui.is_some_and(|c| c[ETAT] == "running")
    }

    /// Comme Docker : l'un après l'autre, chacun se fait ou se refuse, et la première raison se dit à la fin.
    fn faire(&mut self, commande: &CommandeDocker) -> Result<(), PanneDocker> {
        let (cibles, demarre) = match commande {
            CommandeDocker::Lister | CommandeDocker::Reglages(_) => {
                return Err(Panne::Interne.into());
            }
            CommandeDocker::Demarrer(cibles) | CommandeDocker::Redemarrer(cibles) => (cibles, true),
            CommandeDocker::Arreter(cibles) => (cibles, false),
        };
        let mut refus = None;
        let mut effaces = Vec::new();
        for id in cibles.ids() {
            let sans_reseau =
                (self.reseaux.get(id)).is_some_and(|preteur| !self.en_marche(preteur));
            let panne = match self.la(id) {
                false => Some(PanneDocker::Disparu),
                true if demarre && sans_reseau => Some(PanneDocker::Autre),
                true if demarre => self.refuses.get(id).copied(),
                true => None,
            };
            let jetable = self.jetables.contains(id);
            if panne.is_some() {
                refus = refus.or(panne);
                // Redémarré, il s'était arrêté.
                effaces.extend(jetable.then(|| id.texte().to_owned()));
                continue;
            }
            let (etat, statut) = match demarre && !self.brefs.contains(id) {
                true => ("running", "Up Less than a second"),
                false => ("exited", "Exited (0) Less than a second ago"),
            };
            if jetable && etat == "exited" {
                effaces.push(id.texte().to_owned());
            }
            let conteneur = self.conteneurs.iter_mut().find(|c| c[ID] == id.texte());
            if let Some(conteneur) = conteneur {
                conteneur[ETAT] = etat.into();
                conteneur[STATUT] = statut.into();
            }
        }
        self.conteneurs.retain(|c| !effaces.contains(&c[ID]));
        refus.map_or(Ok(()), Err)
    }

    fn la(&self, id: &IdConteneur) -> bool {
        self.conteneurs.iter().any(|c| c[ID] == id.texte())
    }

    /// Comme `inspect` : ceux qui sont là, même s'il en manque.
    fn reponse_des_reglages(&self, commande: &CommandeDocker) -> Vec<u8> {
        let CommandeDocker::Reglages(cibles) = commande else {
            return Vec::new();
        };
        let ligne = |id: &IdConteneur| {
            let reseau = match self.reseaux.get(id) {
                Some(preteur) => format!("container:{}", preteur.texte()),
                None => "bridge".to_owned(),
            };
            format!(
                "recif:{}\n",
                serde_json::json!([id.texte(), reseau, self.jetables.contains(id)])
            )
        };
        let la = cibles.ids().filter(|id| self.la(id));
        la.map(ligne).collect::<String>().into_bytes()
    }

    /// Sa réponse à la lecture, au signe près.
    fn reponse(&self) -> Vec<u8> {
        let ligne = |champs| format!("recif:{}\n", serde_json::json!(champs));
        let lignes: String = self.conteneurs.iter().map(ligne).collect();
        lignes.into_bytes()
    }
}

/// Le Docker d'un faux serveur, posé et relu par un essai. Au départ, il répond, et n'a aucun conteneur.
impl Faux {
    /// Un conteneur de plus. `etat` et `statut` s'écrivent comme Docker : « running », « Up 3 days (healthy) ». Le dossier d'un
    /// `projet` est `/srv/<projet>` ; vide, le conteneur est d'aucun projet.
    ///
    /// # Panics
    /// Si l'hôte n'a pas été ajouté.
    pub fn conteneur(
        &self,
        hote: &Hote,
        projet: &str,
        nom: &str,
        etat: &str,
        statut: &str,
    ) -> IdConteneur {
        let (dossier, service) = match projet {
            "" => (String::new(), ""),
            _ => (format!("/srv/{projet}"), nom),
        };
        let image = format!("exemple/{nom}:1");
        self.conteneur_brut(hote, [nom, &image, etat, statut, projet, &dossier, service])
    }

    /// De même, chaque champ au choix, piégé ou non : nom, image, état, statut, projet, dossier du projet, service.
    ///
    /// # Panics
    /// Si l'hôte n'a pas été ajouté.
    pub fn conteneur_brut(&self, hote: &Hote, champs: [&str; 7]) -> IdConteneur {
        self.chez(hote, |maison| {
            let id = maison.docker.neuf();
            let [nom, image, etat, statut, projet, dossier, service] = champs;
            let champs = [
                id.texte(),
                nom,
                image,
                etat,
                statut,
                projet,
                dossier,
                service,
                "False",
                "",
            ];
            maison.docker.conteneurs.push(champs.map(str::to_owned));
            id
        })
    }

    /// Quelqu'un l'a recréé sous le même nom : tout est pareil, sauf l'identifiant.
    ///
    /// # Panics
    /// S'il n'est pas là.
    pub fn recreer_le_conteneur(&self, hote: &Hote, id: &IdConteneur) -> IdConteneur {
        self.chez(hote, |maison| {
            let neuf = maison.docker.neuf();
            let mut conteneurs = maison.docker.conteneurs.iter_mut();
            let conteneur = conteneurs.find(|c| c[ID] == id.texte());
            conteneur.expect("un conteneur")[ID] = neuf.texte().to_owned();
            neuf
        })
    }

    /// Quelqu'un l'a supprimé.
    pub fn enlever_le_conteneur(&self, hote: &Hote, id: &IdConteneur) {
        self.chez(hote, |maison| {
            maison.docker.conteneurs.retain(|c| c[ID] != id.texte());
        });
    }

    /// Combien de lectures il a eues en même temps, au plus.
    pub fn docker_au_plus(&self, hote: &Hote) -> usize {
        self.chez(hote, |maison| maison.docker.au_plus)
    }

    /// Toute commande échoue ainsi ; `None` répare.
    pub fn docker_en_panne(&self, hote: &Hote, panne: Option<PanneDocker>) {
        self.chez(hote, |maison| maison.docker.panne = panne);
    }

    /// La prochaine lecture échoue ainsi, une fois.
    pub fn rater_docker(&self, hote: &Hote, panne: PanneDocker) {
        self.chez(hote, |maison| maison.docker.lectures_a_rater.push(panne));
    }

    /// La prochaine lecture des réglages, qui suit une liste bien lue, échoue ainsi, une fois.
    pub fn rater_les_reglages(&self, hote: &Hote, panne: PanneDocker) {
        self.chez(hote, |maison| maison.docker.reglages_a_rater.push(panne));
    }

    /// Quelqu'un le supprime entre la prochaine liste et ses réglages ; un autre, entre les suivantes.
    pub fn enlever_avant_les_reglages(&self, hote: &Hote, id: &IdConteneur) {
        self.chez(hote, |maison| maison.docker.fuyards.push(id.clone()));
    }

    /// La prochaine action échoue ainsi, une fois, sans rien changer. Elle est partie : la lecture d'avant s'est bien passée.
    pub fn rater_l_action(&self, hote: &Hote, panne: PanneDocker) {
        self.chez(hote, |maison| maison.docker.actions_a_rater.push(panne));
    }

    /// Celui-ci a été lancé à part, par `compose run`.
    ///
    /// # Panics
    /// S'il n'est pas là.
    pub fn lancer_a_part(&self, hote: &Hote, id: &IdConteneur) {
        self.chez(hote, |maison| {
            let mut conteneurs = maison.docker.conteneurs.iter_mut();
            let conteneur = conteneurs.find(|c| c[ID] == id.texte());
            conteneur.expect("un conteneur")[PONCTUEL] = "True".into();
        });
    }

    /// Il dépend de ces services de son projet : l'étiquette de compose, telle quelle.
    ///
    /// # Panics
    /// S'il n'est pas là.
    pub fn faire_dependre(&self, hote: &Hote, id: &IdConteneur, etiquette: &str) {
        self.chez(hote, |maison| {
            let mut conteneurs = maison.docker.conteneurs.iter_mut();
            let conteneur = conteneurs.find(|c| c[ID] == id.texte());
            conteneur.expect("un conteneur")[DEPEND_DE] = etiquette.into();
        });
    }

    /// Il passe par le réseau de `preteur` : arrêté, celui-ci l'empêche de démarrer.
    pub fn emprunter_le_reseau(&self, hote: &Hote, id: &IdConteneur, preteur: &IdConteneur) {
        let (id, preteur) = (id.clone(), preteur.clone());
        self.chez(hote, |maison| maison.docker.reseaux.insert(id, preteur));
    }

    /// Lancé avec `--rm` : Docker l'efface dès qu'il s'arrête.
    pub fn rendre_jetable(&self, hote: &Hote, id: &IdConteneur) {
        self.chez(hote, |maison| maison.docker.jetables.insert(id.clone()));
    }

    /// Docker refuse de le démarrer, pour cette raison ; les autres d'une même action partent.
    pub fn refuser_le_conteneur(&self, hote: &Hote, id: &IdConteneur, panne: PanneDocker) {
        self.chez(hote, |maison| {
            maison.docker.refuses.insert(id.clone(), panne)
        });
    }

    /// Il finit aussitôt démarré, sans erreur : une préparation, une migration.
    pub fn finir_aussitot(&self, hote: &Hote, id: &IdConteneur) {
        self.chez(hote, |maison| maison.docker.brefs.insert(id.clone()));
    }

    /// Combien de fois [`Docker::reessayer`] a été demandé.
    pub fn reessais_de_docker(&self, hote: &Hote) -> usize {
        self.chez(hote, |maison| maison.docker.reessais)
    }

    /// Tout y passe par `sudo`, ou non.
    pub fn docker_par_sudo(&self, hote: &Hote, oui: bool) {
        self.chez(hote, |maison| maison.docker.par_sudo = oui);
    }

    /// Les actions durent : parties, elles ne finissent, et ne changent les états, qu'une fois ceci rendu à `false`.
    pub fn retenir_les_actions(&self, hote: &Hote, oui: bool) {
        self.chez(hote, |maison| maison.docker.retenues = oui);
    }

    /// Voir [`Self::retenir_les_actions`].
    pub fn retient_les_actions(&self, alias: &Alias) -> bool {
        let hote = Hote::Serveur(alias.clone());
        (self.monde().maisons.iter()).any(|m| m.hote == hote && m.docker.retenues)
    }

    /// Toutes les commandes parties vers ce Docker, dans l'ordre, même en vain : une action relit la liste avant et après elle.
    pub fn commandes_docker(&self, hote: &Hote) -> Vec<CommandeDocker> {
        self.chez(hote, |maison| maison.docker.commandes.clone())
    }

    /// Joint le serveur, comme la vraie connexion.
    fn joindre_docker(&self, alias: &Alias, jeton: &Jeton) -> Result<Hote, PanneDocker> {
        self.pas_sur_l_interface();
        let hote = Hote::Serveur(alias.clone());
        if !self.monde().maisons.iter().any(|m| m.hote == hote) {
            return Err(Panne::Injoignable.into());
        }
        self.ecouter(&hote, jeton)?;
        self.chez(&hote, |maison| maison.ferme.map_or(Ok(()), Err))?;
        Ok(hote)
    }

    fn reglages(
        &self,
        alias: &Alias,
        commande: &CommandeDocker,
        jeton: &Jeton,
    ) -> Result<ReglagesLus, PanneDocker> {
        let hote = self.joindre_docker(alias, jeton)?;
        self.chez(&hote, |maison| {
            maison.docker.commencer(commande)?;
            if !maison.docker.fuyards.is_empty() {
                let parti = maison.docker.fuyards.remove(0);
                let la = &mut maison.docker.conteneurs;
                la.retain(|c| c[ID] != parti.texte());
            }
            let lus = lire_les_reglages(&maison.docker.reponse_des_reglages(commande))?;
            let partis = lus.len()
                < match commande {
                    CommandeDocker::Reglages(cibles) => cibles.ids().count(),
                    _ => 0,
                };
            Ok(ReglagesLus { lus, partis })
        })
    }

    /// Attend que l'action partie puisse finir.
    fn laisser_durer(&self, hote: &Hote) {
        let mut monde = self.monde();
        while (monde.maisons.iter()).any(|m| m.hote == *hote && m.docker.retenues) {
            let attente = self.0.reveil.wait(monde);
            monde = attente.unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl Docker for Faux {
    fn parc(&self, alias: &Alias, jeton: &Jeton) -> Result<Parc, PanneDocker> {
        let hote = Hote::Serveur(alias.clone());
        let compter = |de: isize| {
            let mut monde = self.monde();
            let maison = monde.maisons.iter_mut().find(|m| m.hote == hote);
            if let Some(FauxDocker {
                en_cours, au_plus, ..
            }) = maison.map(|m| &mut m.docker)
            {
                *en_cours = en_cours.saturating_add_signed(de);
                *au_plus = (*au_plus).max(*en_cours);
            }
        };
        compter(1);
        let joint = self.joindre_docker(alias, jeton);
        compter(-1);
        let hote = joint?;
        self.chez(&hote, |maison| {
            let docker = &mut maison.docker;
            docker.commencer(&CommandeDocker::Lister)?;
            Ok(Parc::ranger(lire(&docker.reponse())?, docker.par_sudo))
        })
    }

    fn parc_et_reglages(
        &self,
        alias: &Alias,
        jeton: &Jeton,
    ) -> Result<(Parc, Reglages), PanneDocker> {
        tout_relire(
            || self.parc(alias, jeton),
            |commande, _| self.reglages(alias, commande, jeton),
        )
    }

    fn reessayer(&self, alias: &Alias) {
        let hote = Hote::Serveur(alias.clone());
        self.chez(&hote, |maison| maison.docker.reessais += 1);
    }

    fn agir(
        &self,
        alias: &Alias,
        action: &ActionDocker,
        jeton: &Jeton,
    ) -> Result<Constat, PanneDocker> {
        let lire = |jeton: &Jeton| self.parc(alias, jeton);
        let reglages = |commande: &CommandeDocker| match self.reglages(alias, commande, jeton)? {
            ReglagesLus { partis: true, .. } => Err(PanneDocker::Disparu),
            ReglagesLus { lus, .. } => Ok(lus),
        };
        conduire(action, jeton, lire, reglages, |commande| {
            let hote = self.joindre_docker(alias, jeton)?;
            self.chez(&hote, |maison| maison.docker.commencer(commande))?;
            self.laisser_durer(&hote);
            self.chez(&hote, |maison| maison.docker.faire(commande))
        })
    }
}

#[cfg(test)]
mod tests;
