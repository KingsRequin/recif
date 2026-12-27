//! Une action demandée à Docker, figée telle que l'écran l'a montrée, et ce qu'on en constate après (R2591 à R2593).

use std::collections::BTreeSet;
use std::fmt;

use super::ordre::{self, Reglages};
use super::{Conteneur, DossierDuProjet, EtatDuConteneur, IdConteneur, PanneDocker, Parc, Projet};
use crate::distant::commande::{Cibles, CommandeDocker};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GesteDocker {
    Demarrer,
    Arreter,
    Redemarrer,
}

/// Se fait d'un [`Parc`] montré, et porte tout ce que la question doit dire. Rien de ce qui se relit ensuite ne la change.
#[derive(Clone, PartialEq, Eq)]
pub struct ActionDocker {
    geste: GesteDocker,
    vises: Vec<Conteneur>,
    /// Le projet visé, ou celui du conteneur visé.
    projet: Option<String>,
    entier: bool,
    plusieurs_dossiers: bool,
    avec_sudo: bool,
    /// Lus juste avant la question.
    reglages: Option<Reglages>,
    coupes: Vec<Conteneur>,
}

/// Rien de ce qui nomme.
impl fmt::Debug for ActionDocker {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let nombre = self.vises.len();
        write!(f, "ActionDocker({:?}, {nombre} conteneurs, ", self.geste)?;
        write!(f, "sudo : {})", self.avec_sudo)
    }
}

impl Projet {
    /// Ceux que vise une action sur le projet entier : tous, sauf ceux de `compose run`, lancés à part.
    pub fn vises(&self) -> impl Iterator<Item = &Conteneur> {
        self.conteneurs.iter().filter(|c| !c.ponctuel)
    }
}

impl Parc {
    /// `None` s'il n'est pas de ce parc.
    pub fn viser(&self, geste: GesteDocker, id: &IdConteneur) -> Option<ActionDocker> {
        let vise = self.conteneurs().find(|c| c.id == *id)?;
        let de_lui = |projet: &&Projet| projet.conteneurs.iter().any(|c| c.id == *id);
        Some(ActionDocker {
            geste,
            vises: vec![vise.clone()],
            projet: self.projets.iter().find(de_lui).map(|p| p.nom.clone()),
            entier: false,
            plusieurs_dossiers: false,
            avec_sudo: self.avec_sudo,
            reglages: None,
            coupes: Vec::new(),
        })
    }

    /// Un projet entier, [`Projet::vises`]. `None` s'il n'est pas de ce parc, n'a personne à viser, ou en a plus de
    /// [`Cibles::MAX`].
    pub fn viser_le_projet(&self, geste: GesteDocker, nom: &str) -> Option<ActionDocker> {
        let projet = self.projets.iter().find(|p| p.nom == nom)?;
        let vises: Vec<_> = projet.vises().cloned().collect();
        (1..=Cibles::MAX)
            .contains(&vises.len())
            .then(|| ActionDocker {
                geste,
                vises,
                projet: Some(nom.to_owned()),
                entier: true,
                plusieurs_dossiers: projet.dossier == DossierDuProjet::Plusieurs,
                avec_sudo: self.avec_sudo,
                reglages: None,
                coupes: Vec::new(),
            })
    }
}

impl ActionDocker {
    pub fn geste(&self) -> GesteDocker {
        self.geste
    }

    /// Elle sait ce qu'elle entraîne : ses conteneurs viennent d'être lus dans `parc`, et `reglages` vaut pour tout `parc`.
    pub fn eclairer(mut self, parc: &Parc, reglages: Reglages) -> Self {
        self.coupes = ordre::emprunteurs(&self.vises, parc, &reglages);
        self.coupes.retain(|c| c.etat.tourne());
        self.reglages = Some(reglages);
        self
    }

    /// Lancé avec `--rm`, s'il se sait.
    fn jetable(&self, id: &IdConteneur) -> bool {
        let reglage = self.reglages.as_ref().and_then(|reglages| reglages.get(id));
        reglage.is_some_and(|reglage| reglage.jetable)
    }

    /// Ceux qui tournent, ne sont pas visés, et passent par le réseau d'un visé : ils le perdent. Vide tant que l'action n'est pas
    /// [éclairée](Self::eclairer).
    pub fn coupes(&self) -> &[Conteneur] {
        &self.coupes
    }

    /// Ceux des visés que Docker efface en les arrêtant ; de même.
    pub fn jetables(&self) -> impl Iterator<Item = &Conteneur> {
        let vises = self.vises.iter();
        vises.filter(|c| c.etat.tourne() && self.jetable(&c.id))
    }

    /// Tels que montrés, dans leur ordre ; jamais vide.
    pub fn vises(&self) -> &[Conteneur] {
        &self.vises
    }

    /// Le projet visé, ou celui du conteneur visé.
    pub fn projet(&self) -> Option<&str> {
        self.projet.as_deref()
    }

    /// Elle vise un projet entier, et non un conteneur.
    pub fn entier(&self) -> bool {
        self.entier
    }

    /// Des projets de même nom, dans plusieurs dossiers, n'en font qu'un pour Docker : la question doit le dire.
    pub fn plusieurs_dossiers(&self) -> bool {
        self.plusieurs_dossiers
    }

    /// La question doit le dire (R2568).
    pub fn avec_sudo(&self) -> bool {
        self.avec_sudo
    }

    /// Les dépendances écrites sur ses conteneurs se lisent, et ne tournent pas en rond.
    pub fn ordre_sur(&self) -> bool {
        self.ordre(Some(&Reglages::new())).sur
    }

    /// Ceux de la question passent avant : c'est cet ordre qu'elle a jugé.
    fn ordre(&self, reglages: Option<&Reglages>) -> ordre::Ordre {
        ordre::ranger(&self.vises, self.reglages.as_ref().or(reglages))
    }

    /// De quoi savoir qui emprunte le réseau de qui ; `None` si l'ordre ne compte pas, ou se sait déjà.
    pub fn a_lire_avant(&self) -> Option<CommandeDocker> {
        if self.reglages.is_some() {
            return None;
        }
        let ids: Vec<_> = self.vises.iter().map(|c| c.id.clone()).collect();
        let cibles = Cibles::new(ids).filter(|_| self.vises.len() > 1)?;
        Some(CommandeDocker::Reglages(cibles))
    }

    /// Ce qui part, et si l'ordre en est sûr. `reglages` : la réponse à [`Self::a_lire_avant`], `None` si elle ne s'est pas lue.
    pub fn commande(&self, reglages: Option<&Reglages>) -> (CommandeDocker, bool) {
        let ordre = self.ordre(reglages);
        let cibles = Cibles::par_niveaux(ordre.niveaux);
        let commande = match self.geste {
            GesteDocker::Demarrer => CommandeDocker::Demarrer(cibles),
            GesteDocker::Arreter => CommandeDocker::Arreter(cibles),
            GesteDocker::Redemarrer => CommandeDocker::Redemarrer(cibles),
        };
        (commande, ordre.sur)
    }

    /// Les conteneurs qu'a maintenant ce que vise l'action, si c'est un projet.
    fn du_projet<'a>(&self, parc: &'a Parc) -> BTreeSet<&'a IdConteneur> {
        let projet = parc.projets.iter().find(|p| self.projet() == Some(&p.nom));
        let vises = projet.iter().flat_map(|p| p.vises());
        vises.map(|c| &c.id).collect()
    }

    /// La question l'a dit déjà arrêté, et il tourne dans `parc` : il s'arrêterait sans qu'elle l'ait dit.
    fn relance(&self, vise: &Conteneur, parc: &Parc) -> bool {
        let tourne = |id: &IdConteneur| parc.conteneurs().any(|c| c.id == *id && c.etat.tourne());
        self.geste == GesteDocker::Arreter && vise.etat.se_demarre() && tourne(&vise.id)
    }

    /// Ce que la question a montré vaut-il toujours ? `parc` vient d'être relu.
    pub fn verifier(&self, parc: &Parc) -> Result<(), PanneDocker> {
        if self.entier {
            let memes = self.du_projet(parc) == self.vises.iter().map(|c| &c.id).collect();
            let pareil = memes && !self.vises.iter().any(|vise| self.relance(vise, parc));
            return pareil.then_some(()).ok_or(PanneDocker::AChange);
        }
        let la = parc.conteneurs().any(|c| c.id == self.vises[0].id);
        la.then_some(()).ok_or(PanneDocker::Disparu)
    }

    /// `parc` a été relu après l'action ; `cause` : pourquoi elle n'a pas bien fini.
    pub fn constater(&self, parc: Parc, cause: Option<PanneDocker>, ordre_sur: bool) -> Constat {
        let (mut restent, mut finis, mut effaces) = (Vec::new(), Vec::new(), 0);
        for vise in &self.vises {
            let relu = parc.conteneurs().find(|c| c.id == vise.id);
            let etat = relu.map(|c| c.etat);
            effaces += usize::from(relu.is_none() && self.jetable(&vise.id));
            let fait = match self.geste {
                GesteDocker::Arreter => !matches!(
                    etat,
                    Some(
                        EtatDuConteneur::EnMarche
                            | EtatDuConteneur::EnPause
                            | EtatDuConteneur::EnBoucle
                            | EtatDuConteneur::Inconnu
                    )
                ),
                GesteDocker::Demarrer | GesteDocker::Redemarrer => {
                    etat == Some(EtatDuConteneur::EnMarche)
                }
            };
            // Après un refus, il a pu ne pas démarrer, et ce code est celui d'avant.
            let fini = cause.is_none()
                && etat == Some(EtatDuConteneur::Arrete)
                && relu.is_some_and(|c| c.code == Some(0));
            match (fait, fini) {
                (true, _) => {}
                (false, true) => finis.push(vise.clone()),
                (false, false) => restent.push(vise.clone()),
            }
        }
        let neuf = |id: &IdConteneur| self.vises.iter().all(|c| c.id != *id);
        let change = self.entier && self.du_projet(&parc).into_iter().any(neuf);
        let sans_refus = match cause {
            None => true,
            // Sa fin ne s'est pas sue, mais l'état voulu s'est relu ; redémarrer, lui, n'en laisse aucune trace.
            Some(PanneDocker::Incertaine | PanneDocker::TropLong) => {
                self.geste != GesteDocker::Redemarrer
            }
            Some(_) => false,
        };
        Constat {
            fait: restent.is_empty() && !change && sans_refus,
            parc,
            cause,
            restent,
            finis,
            effaces,
            change,
            ordre_sur,
        }
    }

    /// Rien n'est parti, pour cette cause ; `parc` vient d'être relu.
    pub fn rien_n_est_parti(&self, parc: Parc, cause: PanneDocker) -> Constat {
        Constat {
            fait: false,
            change: cause == PanneDocker::AChange,
            finis: Vec::new(),
            effaces: 0,
            parc,
            cause: Some(cause),
            restent: self.vises.clone(),
            ordre_sur: true,
        }
    }
}

/// Ce qui est là après une action, relu : seul [`Self::fait`] permet de dire que tout est fait (R2593, R2661).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Constat {
    /// La liste relue : à montrer telle quelle.
    pub parc: Parc,
    /// Chaque conteneur visé est dans l'état voulu, ou a déjà fini, et le projet n'en a pas d'autre.
    pub fait: bool,
    /// Pourquoi l'action n'a pas bien fini.
    pub cause: Option<PanneDocker>,
    /// Ceux, tels que montrés, qui ne sont pas dans l'état voulu.
    pub restent: Vec<Conteneur>,
    /// Démarrés, ils ont déjà fini, sans erreur : une préparation, une migration.
    pub finis: Vec<Conteneur>,
    /// Combien, jetables, ne sont plus là : Docker les a effacés en les arrêtant.
    pub effaces: usize,
    /// Le projet visé n'a plus les mêmes conteneurs : un outil les a recréés pendant l'action.
    pub change: bool,
    /// Voir [`Ordre::sur`](super::Ordre::sur).
    pub ordre_sur: bool,
}

#[cfg(test)]
mod tests;
