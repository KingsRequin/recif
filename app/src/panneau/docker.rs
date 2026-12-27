//! L'onglet devant les conteneurs d'un serveur, rangés par projet : ce qui en est lu, la ligne choisie et les projets
//! repliés. Ce ne sont pas des éléments d'une liste : aucun geste de fichier ne les trouve (R2560).

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::atomic::{AtomicI32, Ordering};

use recif_core::distant::docker::{
    Conteneur, DossierDuProjet, IdConteneur, PanneDocker, Parc, Projet,
};
use recif_core::distant::{Alias, Hote, LieuDistant, Panne};

use super::Panneau;
use super::ailleurs::BoutonDAilleurs;
use super::endroit::Emplacement;
use crate::ailleurs::{noter_docker, tenus};
use crate::jour;

/// Une ligne de la vue. Elle se retrouve par là d'une lecture à l'autre, où que l'ordre l'ait mise.
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum IdDeLigne {
    Projet(String),
    /// « Sans projet ».
    Seuls,
    Conteneur(IdConteneur),
}

impl IdDeLigne {
    /// Pour l'interface, qui la rend telle quelle sans la montrer.
    pub fn cle(&self) -> String {
        match self {
            Self::Projet(nom) => format!("p{nom}"),
            Self::Seuls => "s".to_owned(),
            Self::Conteneur(id) => format!("c{}", id.texte()),
        }
    }

    pub fn lire(cle: &str) -> Option<Self> {
        if cle == "s" {
            return Some(Self::Seuls);
        }
        match cle.strip_prefix('c') {
            Some(id) => IdConteneur::new(id).map(Self::Conteneur),
            None => (cle.strip_prefix('p')).map(|nom| Self::Projet(nom.to_owned())),
        }
    }
}

/// Ce que porte une ligne. `replie` : ses conteneurs ne se montrent pas.
#[derive(Clone, Copy)]
pub enum LigneDeDocker<'a> {
    Projet { projet: &'a Projet, replie: bool },
    Seuls { replie: bool },
    Conteneur(&'a Conteneur),
}

impl LigneDeDocker<'_> {
    pub fn id(&self) -> IdDeLigne {
        match self {
            Self::Projet { projet, .. } => IdDeLigne::Projet(projet.nom.clone()),
            Self::Seuls { .. } => IdDeLigne::Seuls,
            Self::Conteneur(conteneur) => IdDeLigne::Conteneur(conteneur.id.clone()),
        }
    }

    /// Repliée ou non ; `None` pour un conteneur.
    fn replie(&self) -> Option<bool> {
        match self {
            Self::Projet { replie, .. } | Self::Seuls { replie } => Some(*replie),
            Self::Conteneur(_) => None,
        }
    }
}

/// Ce que l'utilisateur a fait de la vue d'un serveur : l'onglet le retient tant qu'il vit (R2564), même refait ailleurs.
#[derive(Clone, PartialEq)]
struct Reglee {
    /// À elle seule : la vue change de place quand elle change.
    numero: i32,
    choisie: Option<IdDeLigne>,
    replies: HashSet<IdDeLigne>,
    /// Jusqu'où elle a défilé, en pixels ; `None` tant qu'elle ne s'est pas montrée.
    haut: Option<f32>,
}

impl Default for Reglee {
    fn default() -> Self {
        static DERNIER: AtomicI32 = AtomicI32::new(0);
        Self {
            numero: DERNIER.fetch_add(1, Ordering::Relaxed).wrapping_add(1),
            choisie: None,
            replies: HashSet::new(),
            haut: None,
        }
    }
}

/// Une par serveur dont l'onglet a montré les conteneurs.
#[derive(Clone, Default, PartialEq)]
pub struct VuesDeDocker(HashMap<Alias, Reglee>);

/// Sans nommer ni serveur, ni projet.
impl fmt::Debug for VuesDeDocker {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "VuesDeDocker({})", self.0.len())
    }
}

/// Ce qu'une lecture en a rendu.
#[derive(Default)]
pub(super) struct Conteneurs {
    /// La dernière qui a abouti.
    parc: Option<Parc>,
    /// Pourquoi la dernière n'a pas abouti ; `None` aussi tant qu'aucune n'est partie.
    pub(super) panne: Option<PanneDocker>,
}

/// Un déplacement au clavier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pas {
    /// De tant de lignes ; vers le haut, négatif.
    De(isize),
    Debut,
    Fin,
    /// ← : replie, ou remonte au projet.
    Replier,
    /// → : déplie, ou descend au premier conteneur.
    Deplier,
}

/// Ce qui s'en montre.
impl Panneau {
    fn conteneurs(&self) -> Option<(&Alias, &Conteneurs)> {
        match &self.emplacement {
            Emplacement::Ailleurs(montre) => Some((montre.lieu.docker()?, &montre.conteneurs)),
            _ => None,
        }
    }

    fn conteneurs_mut(&mut self) -> Option<&mut Conteneurs> {
        match &mut self.emplacement {
            Emplacement::Ailleurs(montre) if montre.lieu.docker().is_some() => {
                Some(&mut montre.conteneurs)
            }
            _ => None,
        }
    }

    /// Les conteneurs lus ; `None` tant qu'aucune lecture n'a abouti, et hors de cette vue.
    pub fn parc(&self) -> Option<&Parc> {
        self.conteneurs()?.1.parc.as_ref()
    }

    /// Pourquoi leur dernière lecture n'a pas abouti. Ce qui se montrait reste.
    pub fn panne_de_docker(&self) -> Option<PanneDocker> {
        self.conteneurs()?.1.panne
    }

    /// Ce que propose cette panne : réessayer ne sert à rien tant que rien n'a changé sur le serveur, et F5 reste.
    pub(super) fn bouton_de_docker(
        panne: PanneDocker,
        terminal_ouvert: bool,
    ) -> Option<BoutonDAilleurs> {
        match panne {
            PanneDocker::Lieu(Panne::CleChangee) | PanneDocker::Absent => None,
            PanneDocker::Lieu(Panne::HoteInconnu) if !terminal_ouvert => {
                Some(BoutonDAilleurs::OuvrirUnTerminal)
            }
            PanneDocker::Lieu(_)
            | PanneDocker::Eteint
            | PanneDocker::Refuse
            | PanneDocker::SudoRefuse
            | PanneDocker::Illisible
            | PanneDocker::Disparu
            | PanneDocker::PortPris
            | PanneDocker::TropLong
            | PanneDocker::Incertaine
            | PanneDocker::AChange
            | PanneDocker::Autre => Some(BoutonDAilleurs::Reessayer),
        }
    }

    fn reglee(&self) -> Option<&Reglee> {
        self.docker.0.get(self.docker()?)
    }

    fn reglee_mut(&mut self) -> Option<&mut Reglee> {
        let alias = self.docker()?.clone();
        Some(self.docker.0.entry(alias).or_default())
    }

    /// Celui de la vue montrée : un autre onglet, ou un autre serveur, a le sien ; 0 tant que rien n'est lu.
    pub fn numero_de_docker(&self) -> i32 {
        let lue = self.parc().and_then(|_| self.reglee());
        lue.map_or(0, |reglee| reglee.numero)
    }

    /// Là où l'utilisateur a laissé cette vue ; `None` si elle est neuve.
    pub fn haut_de_docker(&self) -> Option<f32> {
        self.reglee()?.haut
    }

    /// Les lignes qui se montrent : chaque projet et ses conteneurs, puis ceux d'aucun projet.
    pub fn lignes_de_docker(&self) -> Vec<LigneDeDocker<'_>> {
        let Some(parc) = self.parc() else {
            return Vec::new();
        };
        let est_replie = |id: &IdDeLigne| self.reglee().is_some_and(|r| r.replies.contains(id));
        let mut lignes = Vec::new();
        for projet in &parc.projets {
            let replie = est_replie(&IdDeLigne::Projet(projet.nom.clone()));
            lignes.push(LigneDeDocker::Projet { projet, replie });
            if !replie {
                lignes.extend(projet.conteneurs.iter().map(LigneDeDocker::Conteneur));
            }
        }
        if !parc.seuls.is_empty() {
            let replie = est_replie(&IdDeLigne::Seuls);
            lignes.push(LigneDeDocker::Seuls { replie });
            if !replie {
                lignes.extend(parc.seuls.iter().map(LigneDeDocker::Conteneur));
            }
        }
        lignes
    }

    /// Le rang de la ligne choisie, parmi celles qui se montrent.
    pub fn rang_de_docker(&self) -> Option<usize> {
        let choisie = self.reglee()?.choisie.as_ref()?;
        let lignes = self.lignes_de_docker();
        lignes.iter().position(|ligne| ligne.id() == *choisie)
    }

    /// La ligne choisie, si elle se montre.
    pub fn ligne_de_docker(&self) -> Option<LigneDeDocker<'_>> {
        self.lignes_de_docker().get(self.rang_de_docker()?).copied()
    }

    /// Le projet choisi, lui et non un de ses conteneurs.
    pub fn projet_choisi(&self) -> Option<&Projet> {
        match self.ligne_de_docker()? {
            LigneDeDocker::Projet { projet, .. } => Some(projet),
            LigneDeDocker::Seuls { .. } | LigneDeDocker::Conteneur(_) => None,
        }
    }
}

/// Les gestes.
impl Panneau {
    /// Le dossier du projet choisi, chez son serveur ; `None` s'il n'est pas connu (R2563).
    pub fn dossier_du_projet(&self) -> Option<LieuDistant> {
        let DossierDuProjet::Connu(chemin) = &self.projet_choisi()?.dossier else {
            return None;
        };
        Some(LieuDistant {
            hote: Hote::Serveur(self.docker()?.clone()),
            chemin: chemin.clone(),
        })
    }

    /// Choisit cette ligne. Faux si elle ne se montre plus : la vue s'est relue sous le geste.
    pub fn choisir_de_docker(&mut self, id: &IdDeLigne) -> bool {
        if !self
            .lignes_de_docker()
            .iter()
            .any(|ligne| ligne.id() == *id)
        {
            return false;
        }
        if let Some(reglee) = self.reglee_mut() {
            reglee.choisie = Some(id.clone());
        }
        true
    }

    /// La vue `numero` a défilé jusque-là. Rien si l'onglet en montre une autre.
    pub fn docker_a_defile(&mut self, numero: i32, haut: f32) {
        if self.numero_de_docker() == numero
            && let Some(reglee) = self.reglee_mut()
        {
            reglee.haut = Some(haut);
        }
    }

    /// Replie ou déplie ce projet. Le choix d'un conteneur qui se cache passe à son projet.
    pub fn basculer_de_docker(&mut self, id: &IdDeLigne) {
        let lignes = self.lignes_de_docker();
        let Some(rang) = lignes.iter().position(|ligne| ligne.id() == *id) else {
            return;
        };
        let Some(replie) = lignes[rang].replie() else {
            return;
        };
        let siens = lignes[rang + 1..]
            .iter()
            .take_while(|l| l.replie().is_none());
        let choisie = self.rang_de_docker();
        let cachee =
            choisie.is_some_and(|choisie| (rang + 1..=rang + siens.count()).contains(&choisie));
        if let Some(reglee) = self.reglee_mut() {
            match replie {
                true => reglee.replies.remove(id),
                false => reglee.replies.insert(id.clone()),
            };
            if cachee {
                reglee.choisie = Some(id.clone());
            }
        }
    }

    /// Un pas au clavier ; sans choix, il en fait un.
    pub fn marcher_dans_docker(&mut self, pas: Pas) {
        let lignes = self.lignes_de_docker();
        let Some(dernier) = lignes.len().checked_sub(1) else {
            return;
        };
        let ici = self.rang_de_docker();
        let replie = ici.and_then(|ici| lignes[ici].replie());
        let vers = match (pas, ici) {
            (Pas::Debut, _) => 0,
            (Pas::Fin, _) => dernier,
            (Pas::Replier | Pas::Deplier, None) => return,
            (Pas::De(n), None) if n < 0 => dernier,
            (Pas::De(_), None) => 0,
            (Pas::De(n), Some(ici)) => ici.saturating_add_signed(n).min(dernier),
            (Pas::Replier, Some(ici)) => match replie {
                Some(true) => return,
                Some(false) => return self.basculer_de_docker(&lignes[ici].id()),
                None => (lignes[..ici].iter())
                    .rposition(|ligne| ligne.replie().is_some())
                    .unwrap_or(ici),
            },
            (Pas::Deplier, Some(ici)) => match replie {
                Some(true) => return self.basculer_de_docker(&lignes[ici].id()),
                Some(false) => ici + 1,
                None => return,
            },
        };
        let id = lignes[vers].id();
        self.choisir_de_docker(&id);
    }
}

/// La lecture.
impl Panneau {
    /// Elle a fini. En échec, ce qui se montrait reste ; sinon, le choix et les replis suivent ce qui est encore là.
    pub(super) fn finir_docker(&mut self, resultat: Result<Parc, PanneDocker>) -> bool {
        self.chargement = None;
        let reussie = resultat.is_ok();
        let Emplacement::Ailleurs(montre) = &mut self.emplacement else {
            return false;
        };
        if let Some(alias) = montre.lieu.docker() {
            match &resultat {
                Err(PanneDocker::Absent) => noter_docker(alias, true),
                Ok(_) => noter_docker(alias, false),
                Err(_) => {}
            }
        }
        match resultat {
            Ok(parc) => {
                montre.lu_a = Some(jour::heure());
                montre.conteneurs = Conteneurs {
                    parc: Some(parc),
                    panne: None,
                };
            }
            Err(panne) => montre.conteneurs.panne = Some(panne),
        }
        if reussie {
            tenus::relu(self.generation);
            let parti = self.rang_de_docker().is_none();
            if let Some(reglee) = self.reglee_mut()
                && parti
            {
                // Il ne reviendrait pas choisi : le même nom est alors un autre conteneur (R2571).
                reglee.choisie = None;
            }
        }
        self.liste_changee();
        true
    }

    /// Une action vient de les relire : ils remplacent ceux que l'onglet a lus chez `alias`, et une lecture partie avant
    /// ne les remplacera pas. Faux s'il n'en montre pas.
    pub fn recevoir_le_parc(&mut self, alias: &Alias, parc: &Parc) -> bool {
        if self.docker() != Some(alias) || self.parc().is_none() {
            return false;
        }
        self.laisser_la_lecture();
        self.finir_docker(Ok(parc.clone()))
    }

    /// Un onglet endormi n'en garde rien.
    pub(super) fn oublier_les_conteneurs(&mut self) {
        if let Some(conteneurs) = self.conteneurs_mut() {
            *conteneurs = Conteneurs::default();
        }
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
pub use tests::parc_d_essai;
