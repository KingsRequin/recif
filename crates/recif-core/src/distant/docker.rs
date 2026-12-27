//! Les conteneurs Docker d'un serveur, rangés par projet compose (R2563).
//!
//! Tout texte d'ici vient du serveur, et reste tel qu'il l'a donné : l'écran le passe d'abord par
//! [`sans_tromper`](crate::signes::sans_tromper), et le coupe. Aucun `Debug` ne le montre.

mod action;
mod etat;
mod lecture;
mod ordre;
mod panne;
mod phrase;

use std::collections::BTreeMap;
use std::fmt;

use super::CheminDistant;
use lecture::premier_nom;

pub use action::{ActionDocker, Constat, GesteDocker};
pub use etat::{Depuis, EtatDuConteneur, Sante, Unite};
pub use lecture::lire;
pub use ordre::{Ordre, Reglage, Reglages, lire_les_reglages};
pub use panne::PanneDocker;

/// Le plus de conteneurs qui se lisent.
pub const CONTENEURS_MAX: usize = 2_000;

/// Un conteneur, par ses 64 chiffres hexadécimaux : recréé sous le même nom, il en a d'autres (R2571).
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct IdConteneur(String);

impl IdConteneur {
    pub fn new(texte: &str) -> Option<Self> {
        let chiffre = |octet| matches!(octet, b'0'..=b'9' | b'a'..=b'f');
        let bon = texte.len() == 64 && texte.bytes().all(chiffre);
        bon.then(|| Self(texte.to_owned()))
    }

    /// Pour une commande ; ni pour l'écran, ni pour le journal.
    pub fn texte(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for IdConteneur {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("…")
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Conteneur {
    pub id: IdConteneur,
    pub nom: String,
    /// Son service dans le projet compose.
    pub service: Option<String>,
    pub image: String,
    pub etat: EtatDuConteneur,
    /// Depuis quand il est en marche, en pause compris ; arrêté ou en boucle, depuis sa dernière fin.
    pub depuis: Option<Depuis>,
    /// Le code de sa dernière fin, s'il est arrêté ou redémarre en boucle.
    pub code: Option<i64>,
    pub sante: Option<Sante>,
    /// Lancé à part, par `compose run` : une action sur son projet entier ne le vise pas.
    pub ponctuel: bool,
    /// Les services de son projet dont il dépend ; `None` si leur étiquette ne se lit pas.
    pub depend_de: Option<Vec<String>>,
}

/// Des nombres et l'état, rien de ce qui le nomme.
impl fmt::Debug for Conteneur {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Conteneur({:?}, ", self.etat)?;
        write!(f, "{:?}, {:?}, {:?})", self.depuis, self.code, self.sante)
    }
}

/// Le dossier d'un projet, là où ses conteneurs s'accordent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DossierDuProjet {
    Connu(CheminDistant),
    /// Un conteneur n'en dit aucun, ou en dit un qui n'est pas un chemin entier et propre.
    Inconnu,
    /// Ils n'en disent pas tous le même.
    Plusieurs,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Projet {
    pub nom: String,
    pub dossier: DossierDuProjet,
    /// Par ordre alphabétique ; jamais vide.
    pub conteneurs: Vec<Conteneur>,
}

impl fmt::Debug for Projet {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Projet({} conteneurs)", self.conteneurs.len())
    }
}

/// Tous les conteneurs d'un serveur.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Parc {
    /// Par ordre alphabétique.
    pub projets: Vec<Projet>,
    /// Ceux d'aucun projet, de même.
    pub seuls: Vec<Conteneur>,
    /// Lu par `sudo` : les actions y passeront aussi (R2568).
    pub avec_sudo: bool,
}

impl fmt::Debug for Parc {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let (projets, conteneurs) = (self.projets.len(), self.conteneurs().count());
        write!(f, "Parc({projets} projets, {conteneurs} conteneurs, ")?;
        write!(f, "sudo : {})", self.avec_sudo)
    }
}

/// Un conteneur tel que lu, avant d'être rangé dans son projet.
#[derive(Clone)]
pub struct Vu {
    projet: String,
    dossier: Option<CheminDistant>,
    conteneur: Conteneur,
}

impl Vu {
    /// Des champs que demande [`Lister`](super::commande::CommandeDocker::Lister), dans leur ordre : identifiant, noms, image,
    /// état, statut, puis projet, dossier, service, `oneoff` et `depends_on` de compose. `None` si l'identifiant n'en est pas un.
    pub fn new(champs: [String; 10]) -> Option<Self> {
        let [
            id,
            noms,
            image,
            etat,
            statut,
            projet,
            dossier,
            service,
            ponctuel,
            depend_de,
        ] = champs;
        let id = IdConteneur::new(&id)?;
        let nom = premier_nom(&noms).unwrap_or(&id.texte()[..12]).to_owned();
        let etat = EtatDuConteneur::lire(&etat);
        let details = etat::Details::lire(etat, &statut);
        let propre = !dossier.contains(char::is_control);
        Some(Self {
            projet,
            dossier: propre.then(|| CheminDistant::new(&dossier)).flatten(),
            conteneur: Conteneur {
                id,
                nom,
                service: (!service.is_empty()).then_some(service),
                image,
                etat,
                depuis: details.depuis,
                code: details.code,
                sante: details.sante,
                ponctuel: ponctuel.eq_ignore_ascii_case("true"),
                depend_de: ordre::services(&depend_de),
            },
        })
    }
}

/// L'ordre alphabétique, sans la casse d'abord.
fn cle(nom: &str) -> (String, String) {
    (nom.to_lowercase(), nom.to_owned())
}

impl Parc {
    pub fn ranger(vus: Vec<Vu>, avec_sudo: bool) -> Self {
        let mut projets = BTreeMap::<_, Vec<Vu>>::new();
        for vu in vus {
            projets.entry(cle(&vu.projet)).or_default().push(vu);
        }
        let mut parc = Self {
            avec_sudo,
            ..Self::default()
        };
        for ((_, nom), vus) in projets {
            let dossier = dossier_commun(&vus);
            let mut conteneurs: Vec<_> = vus.into_iter().map(|vu| vu.conteneur).collect();
            conteneurs.sort_by_cached_key(|c| (cle(&c.nom), c.id.clone()));
            match nom.is_empty() {
                true => parc.seuls = conteneurs,
                false => parc.projets.push(Projet {
                    nom,
                    dossier,
                    conteneurs,
                }),
            }
        }
        parc
    }

    /// Oublie les autres, et les projets qui n'en ont plus.
    pub fn garder(&mut self, la: impl Fn(&IdConteneur) -> bool) {
        for projet in &mut self.projets {
            projet.conteneurs.retain(|c| la(&c.id));
        }
        self.projets.retain(|projet| !projet.conteneurs.is_empty());
        self.seuls.retain(|c| la(&c.id));
    }

    /// Ceux des projets, puis les autres, dans l'ordre où ils se montrent.
    pub fn conteneurs(&self) -> impl Iterator<Item = &Conteneur> {
        let ranges = self.projets.iter().flat_map(|projet| &projet.conteneurs);
        ranges.chain(&self.seuls)
    }
}

fn dossier_commun(vus: &[Vu]) -> DossierDuProjet {
    let mut communs = vus.iter().map(|vu| &vu.dossier);
    match communs.next() {
        Some(Some(premier)) => {
            let mut sorte = DossierDuProjet::Connu(premier.clone());
            for autre in communs {
                match autre {
                    None => return DossierDuProjet::Inconnu,
                    Some(autre) if autre != premier => sorte = DossierDuProjet::Plusieurs,
                    Some(_) => {}
                }
            }
            sorte
        }
        _ => DossierDuProjet::Inconnu,
    }
}

#[cfg(test)]
mod tests;
