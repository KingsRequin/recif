//! La section « Ailleurs » de la barre latérale : le téléphone ou son ajout, puis un serveur par ligne, dans l'ordre de
//! `~/.ssh/config` (R2202), sauf ceux que les réglages cachent (R2814). Rien n'y dit si un hôte répond : personne n'est
//! joint avant un clic.

use std::collections::BTreeSet;
use std::fs;
use std::io::ErrorKind;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use recif_core::distant::docker::PanneDocker;
use recif_core::distant::{Ailleurs, Alias, Hote, Multimedia};
use recif_core::pages::Couleur;
use recif_distant::Serveur;
use recif_ui::{FenetrePrincipale, HoteDeLaBarre, SectionAilleurs, SigneUi};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::reseau::Reseau;
use super::{File, Rapport};
use crate::ailleurs::adresse::{DOCKER, TELEPHONE};
use crate::ailleurs::est_sans_docker;
use crate::ailleurs::meme_hote::retenir_les_serveurs;
use crate::exterieur::{self, Exterieur};
use crate::incidents::signaler;
use crate::modeles::poser;
use crate::ouvriers::{Retour, lancer};
use crate::reglages;

/// Ce qui cache le téléphone dans `hotes_caches`. Un alias n'a pas d'espace : aucun serveur ne porte ce nom.
pub const LE_TELEPHONE: &str = "le téléphone";

/// Celui de la ligne « Docker » d'un serveur.
pub const PICTO_DE_DOCKER: &str = "container";

/// Le signe d'un hôte ; sans hôte, celui du téléphone, qui n'est pas encore trouvé.
pub fn signe_de_l_hote(hote: Option<&Hote>) -> SigneUi {
    let (picto, couleur) = match hote {
        Some(Hote::Serveur(_)) => ("server", Couleur::Systeme),
        Some(Hote::Multimedia(_)) => ("hard-drive", Couleur::Ciel),
        Some(Hote::Telephone(_)) | None => ("smartphone", Couleur::Voix),
    };
    SigneUi {
        picto: picto.into(),
        couleur: couleur.nom().into(),
    }
}

/// Le signe des conteneurs d'un serveur.
pub fn signe_de_docker() -> SigneUi {
    SigneUi {
        picto: PICTO_DE_DOCKER.into(),
        couleur: Couleur::Ciel.nom().into(),
    }
}

/// Ce qu'une lecture dit des serveurs.
#[derive(Debug)]
pub struct ServeursLus {
    /// `None` : la lecture de la configuration a échoué.
    serveurs: Option<Vec<Serveur>>,
    /// Ce PC a de quoi joindre un téléphone.
    telephone: bool,
    /// Le fichier qui les nomme, s'il existe.
    fichier: Option<PathBuf>,
}

/// Faux seulement s'il n'y a vraiment rien : un fichier que Windows refuse est là.
fn existe(fichier: &Path) -> bool {
    match fs::metadata(fichier) {
        Ok(lu) => lu.is_file(),
        Err(e) => e.kind() != ErrorKind::NotFound,
    }
}

/// Les noms d'un serveur parmi les cachés : il l'est sous n'importe lequel, et se remontre en les oubliant tous.
pub fn noms_caches(serveur: &Serveur, caches: &BTreeSet<String>) -> Vec<String> {
    let noms = std::iter::once(&serveur.alias).chain(&serveur.autres);
    noms.map(|alias| alias.texte().to_owned())
        .filter(|nom| caches.contains(nom))
        .collect()
}

/// Les hôtes de la section : ceux que ce PC connaît, et ceux qu'elle montre, dans son ordre.
pub struct HotesMontres {
    serveurs: Vec<Serveur>,
    telephone: bool,
    fichier: Option<PathBuf>,
    /// Vrai une fois la configuration lue : la section paraît entière.
    lus: bool,
    pub(super) reseau: Reseau,
    lectures: File<()>,
    modele: Rc<VecModel<HoteDeLaBarre>>,
}

impl HotesMontres {
    pub(super) fn nouveaux(ui: &FenetrePrincipale) -> Self {
        let modele = Rc::new(VecModel::default());
        (ui.global::<SectionAilleurs>()).set_hotes(ModelRc::from(modele.clone()));
        Self {
            serveurs: Vec::new(),
            telephone: false,
            fichier: None,
            lus: false,
            reseau: Reseau::default(),
            lectures: File::default(),
            modele,
        }
    }

    /// Relit la configuration sur un ouvrier.
    pub(super) fn relire(&mut self, retour: &Retour<Rapport>) {
        if self.lectures.demander(()).is_some() {
            self.lancer(retour);
        }
    }

    fn lancer(&mut self, retour: &Retour<Rapport>) {
        let retour = retour.clone();
        let annuaire = exterieur::avec(Exterieur::lieux);
        let fichier = exterieur::avec(Exterieur::fichier_des_serveurs);
        let ouvrier = move || {
            let serveurs = catch_unwind(AssertUnwindSafe(|| annuaire.serveurs())).ok();
            let fichier = fichier.filter(|fichier| existe(fichier));
            let telephone = catch_unwind(AssertUnwindSafe(|| annuaire.sait_joindre_un_telephone()));
            retour(Rapport::Serveurs(ServeursLus {
                serveurs,
                telephone: telephone.unwrap_or(false),
                fichier,
            }));
        };
        if let Err(e) = lancer("recif-serveurs", ouvrier) {
            signaler(format_args!("Lecture des serveurs impossible : {e}"));
            self.lectures.abandonner();
        }
    }

    /// Une lecture qui a échoué n'apprend rien : ce qu'on savait reste vrai.
    pub(super) fn recevoir(&mut self, lus: ServeursLus, retour: &Retour<Rapport>) {
        if let Some(serveurs) = lus.serveurs {
            retenir_les_serveurs(&serveurs);
            self.serveurs = serveurs;
        }
        self.telephone = lus.telephone;
        self.fichier = lus.fichier;
        self.lus = true;
        self.montrer();
        if self.lectures.finie().is_some() {
            self.lancer(retour);
        }
    }

    /// Ceux que ce PC sait joindre, cachés ou non ; `None` avant la première lecture.
    pub fn connus(&self) -> Option<&[Serveur]> {
        self.lus.then_some(&self.serveurs)
    }

    /// Ce PC a de quoi joindre un téléphone, à la dernière lecture.
    pub fn telephone(&self) -> bool {
        self.telephone
    }

    /// Le fichier où l'utilisateur les nomme, s'il existe.
    pub fn fichier(&self) -> Option<&Path> {
        self.fichier.as_deref()
    }

    /// Le téléphone, puis chaque serveur et sa ligne « Docker » (R2561) ; ni les cachés, ni rien avant la lecture.
    fn lignes(&self) -> Vec<Ligne<'_>> {
        if !self.lus {
            return Vec::new();
        }
        reglages::avec(|r| {
            let caches = &r.hotes_caches;
            let telephone = !caches.contains(LE_TELEPHONE);
            let telephone = telephone.then_some(Ligne::Telephone);
            let serveurs = self.serveurs.iter();
            let serveurs = serveurs.filter(|serveur| noms_caches(serveur, caches).is_empty());
            let serveurs = serveurs.flat_map(|s| [Ligne::Serveur(s), Ligne::Docker(s)]);
            let medias = self.reseau.multimedias.iter().map(Ligne::Multimedia);
            telephone
                .into_iter()
                .chain(serveurs)
                .chain(medias)
                .collect()
        })
    }

    pub fn montrer(&self) {
        let vues = self.lignes().into_iter().map(|ligne| match ligne {
            Ligne::Telephone => HoteDeLaBarre {
                nom: if self.telephone {
                    TELEPHONE
                } else {
                    "Ajouter un téléphone"
                }
                .into(),
                signe: signe_de_l_hote(None),
                ..HoteDeLaBarre::default()
            },
            Ligne::Serveur(serveur) => vue_serveur(serveur),
            Ligne::Docker(serveur) => vue_docker(serveur),
            Ligne::Multimedia(appareil) => HoteDeLaBarre {
                nom: recif_core::signes::sans_tromper(appareil.texte())
                    .as_ref()
                    .into(),
                signe: signe_de_l_hote(Some(&Hote::Multimedia(appareil.clone()))),
                infobulle: "Serveur multimédia · Lecture seule et copie vers le PC".into(),
                ..HoteDeLaBarre::default()
            },
        });
        poser(&self.modele, vues.chain(self.reseau.vues()).collect());
    }

    pub(super) fn debut_reseau(&self) -> usize {
        self.lignes().len()
    }

    pub fn rang_reseau(&self, dossier: &Path) -> Option<usize> {
        self.reseau.rang(dossier).map(|i| self.debut_reseau() + i)
    }

    pub(super) fn occupes(&self) -> bool {
        self.lectures.occupee()
    }

    /// Où mène un clic sur cette ligne.
    pub fn lieu(&self, rang: usize) -> Option<Ailleurs> {
        Some(match self.lignes().get(rang)? {
            Ligne::Telephone => Ailleurs::QuelTelephone,
            Ligne::Serveur(serveur) => Ailleurs::Depart(Hote::Serveur(serveur.alias.clone())),
            Ligne::Docker(serveur) => Ailleurs::Docker(serveur.alias.clone()),
            Ligne::Multimedia(appareil) => Ailleurs::Depart(Hote::Multimedia((*appareil).clone())),
        })
    }

    /// La ligne où est un onglet : son hôte, ou les conteneurs de cet hôte ; `None` s'il est caché.
    pub fn rang(&self, ailleurs: &Ailleurs) -> Option<usize> {
        let alias = match ailleurs.hote() {
            Some(Hote::Multimedia(nom)) => {
                return self
                    .lignes()
                    .into_iter()
                    .position(|ligne| matches!(ligne, Ligne::Multimedia(m) if m == &nom));
            }
            Some(Hote::Serveur(alias)) => Some(alias),
            Some(Hote::Telephone(_)) | None => None,
        };
        let sien = |serveur: &Serveur| {
            (alias.as_ref()).is_some_and(|a| serveur.alias == *a || serveur.autres.contains(a))
        };
        let docker = ailleurs.docker().is_some();
        self.lignes().into_iter().position(|ligne| match ligne {
            Ligne::Telephone => alias.is_none(),
            Ligne::Serveur(serveur) => !docker && sien(serveur),
            Ligne::Docker(serveur) => docker && sien(serveur),
            Ligne::Multimedia(_) => false,
        })
    }
}

/// Une ligne de la section.
enum Ligne<'a> {
    Multimedia(&'a Multimedia),
    Telephone,
    Serveur(&'a Serveur),
    Docker(&'a Serveur),
}

/// « Aussi : atelier, forge » ; vide s'il n'a qu'un nom.
pub fn autres_noms(serveur: &Serveur) -> String {
    let autres: Vec<&str> = serveur.autres.iter().map(Alias::texte).collect();
    match autres.is_empty() {
        true => String::new(),
        false => format!("Aussi : {}", autres.join(", ")),
    }
}

/// Ses autres alias se disent dans l'infobulle : ils mènent au même compte.
fn vue_serveur(serveur: &Serveur) -> HoteDeLaBarre {
    HoteDeLaBarre {
        nom: serveur.alias.texte().into(),
        signe: signe_de_l_hote(Some(&Hote::Serveur(serveur.alias.clone()))),
        infobulle: autres_noms(serveur).into(),
        ..HoteDeLaBarre::default()
    }
}

/// La ligne sous un serveur, qui ouvre ses conteneurs. Elle ne dit que ce qu'une lecture a appris : Docker n'y est pas.
fn vue_docker(serveur: &Serveur) -> HoteDeLaBarre {
    let sans = est_sans_docker(&serveur.alias);
    HoteDeLaBarre {
        nom: DOCKER.into(),
        signe: signe_de_docker(),
        infobulle: match sans {
            true => PanneDocker::Absent.phrase().into(),
            false => format!("Les conteneurs de {}", serveur.alias.texte()).into(),
        },
        docker: true,
        eteinte: sans,
        ..HoteDeLaBarre::default()
    }
}
