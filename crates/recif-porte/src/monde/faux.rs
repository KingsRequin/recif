//! Un monde qui n'ouvre rien : il note ce qu'on lui demande, et peut renvoyer à la porte ce qu'elle rend à Windows.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use recif_core::assistants::{Assistant, Permissions};
use recif_sys::instance::{Quoi, chemin_des_unites};

use super::{Genre, Issue, Monde, Resolu, Silence, Suivi};
use crate::ouvrir::ouvrir;
use crate::passage::{Marque, Passage, Retour, empreinte};

#[derive(Default)]
pub struct Faux {
    pub dossiers: Vec<&'static str>,
    pub fichiers: Vec<&'static str>,
    pub muets: Vec<&'static str>,
    /// Ce que connaît le shell : un nom, son nom entier, et son chemin s'il en a un. Sans chemin, un dossier, sauf dans
    /// [`Self::applis`].
    pub objets: Vec<(&'static str, &'static str, Option<&'static str>)>,
    /// Des objets du shell qui se lancent.
    pub applis: Vec<&'static str>,
    /// Ce que répond l'instance ; `None` : aucune ne tourne.
    pub instance: Option<Issue>,
    /// Ce que répond celle qui vient d'être lancée.
    pub neuve: Option<Issue>,
    /// L'élément qu'une autre appli choisit une fois le dossier montré.
    pub choix: Option<&'static str>,
    /// Combien de fois Récif répond que le dossier ne se montre plus : on y est parti ailleurs.
    pub refus: Cell<u32>,
    /// Ce que répond l'instance après un refus, si elle change.
    pub apres_un_refus: Cell<Option<Option<Issue>>>,
    /// Le shell ne répond pas.
    pub shell_muet: bool,
    pub installation: bool,
    pub recif: Option<&'static str>,
    pub permissions: Permissions,
    /// Les gestes qui échouent : `claude`, `codex`, `permissions`, `recif`, `rendre`, `marquer`, `cle`, `explorateur`.
    pub pannes: Vec<&'static str>,
    /// Les gestes qui font paniquer la porte.
    pub paniques: Vec<&'static str>,
    /// La clé de la machine ne répond pas à temps : ce qu'elle finit par donner.
    pub lente: Option<Result<(), io::ErrorKind>>,
    /// Les moyens (`cle`, `explorateur`) que Windows renvoie à la porte tant qu'elle a les clés.
    pub renvois: Vec<&'static str>,
    pub rendues: Cell<bool>,
    /// Vrai une fois l'Explorateur, ou Récif, à l'écran : combien de fois.
    pub fenetres: Cell<u32>,
    pub faits: RefCell<Vec<String>>,
    /// Ce qu'il est, en millisecondes, et ce que prend chaque tour de boucle.
    pub heure: Cell<u64>,
    pub tour: u64,
    /// L'heure du dernier geste de l'utilisateur ; il touche la souris sans arrêt, s'il s'`agite`.
    pub geste: Cell<u64>,
    pub agite: bool,
    pub marques: RefCell<HashMap<String, Marque>>,
    /// La variable de ce processus, dont hérite ce que lance la clé de la machine.
    pub heritee: RefCell<Option<(String, Marque)>>,
}

impl Faux {
    pub fn avec(dossier: &'static str) -> Self {
        Self {
            dossiers: vec![dossier],
            ..Self::default()
        }
    }

    fn noter(&self, geste: &'static str, suite: impl std::fmt::Display) -> io::Result<()> {
        let mut faits = self.faits.borrow_mut();
        faits.push(format!("{geste} {suite}").trim_end().to_owned());
        assert!(faits.len() < 400, "une boucle sans fin : {faits:#?}");
        drop(faits);
        assert!(
            !self.paniques.contains(&geste),
            "{geste} panique, comme demandé"
        );
        if self.pannes.contains(&geste) {
            Err(io::Error::other("en panne"))
        } else {
            Ok(())
        }
    }

    fn repondre(&self, quoi: &Quoi, patience: Duration, issue: Issue) -> Issue {
        let quoi = match quoi {
            Quoi::Dossier(unites) => chemin_des_unites(unites).display().to_string(),
            autre => format!("{autre:?}"),
        };
        let _ = self.noter("demande", format!("{quoi} {}s", patience.as_secs()));
        if issue == Issue::Montre {
            self.fenetres.set(self.fenetres.get() + 1);
        }
        issue
    }

    /// Windows ouvre l'Explorateur, ou appelle la porte, avec l'objet sous sa forme à lui.
    fn explorateur(&self, moyen: &'static str, objet: Option<&OsStr>) -> io::Result<()> {
        self.noter(moyen, objet.unwrap_or(OsStr::new("(rien)")).display())?;
        if moyen == "cle" && self.lente.is_some() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        if self.renvois.contains(&moyen) && !self.rendues.get() {
            let objet = objet.unwrap_or(OsStr::new("shell:MyComputerFolder"));
            let resolu = self.resoudre(objet);
            let sien = resolu
                .ok()
                .map(|r| r.chemin.map_or(r.nom, PathBuf::into_os_string));
            self.heure.set(self.heure.get() + self.tour);
            if self.agite {
                self.geste.set(self.heure.get());
            }
            // `explorer.exe` passe l'objet à l'Explorateur déjà là, qui n'hérite de rien.
            if moyen == "explorateur" {
                self.heritee.take();
            }
            ouvrir(self, Some(&sien.unwrap_or(objet.to_owned())));
        } else {
            self.fenetres.set(self.fenetres.get() + 1);
        }
        Ok(())
    }

    /// L'utilisateur refait le même geste, `apres` millisecondes plus tard : une porte neuve.
    pub fn encore(&self, apres: u64, objet: &OsStr) -> bool {
        self.heure.set(self.heure.get() + apres);
        self.geste.set(self.heure.get());
        self.heritee.take();
        ouvrir(self, Some(objet))
    }

    fn est(&self, noms: &[&str], chemin: &Path) -> bool {
        noms.iter().any(|nom| chemin == Path::new(nom))
    }
}

impl Monde for Faux {
    fn est_un_dossier(&self, chemin: &Path) -> bool {
        self.est(&self.dossiers, chemin)
    }

    fn genre(&self, chemin: &Path) -> Genre {
        if self.est(&self.dossiers, chemin) {
            Genre::Dossier
        } else if self.est(&self.fichiers, chemin) {
            Genre::Fichier
        } else if self.est(&self.muets, chemin) {
            Genre::Muet
        } else {
            Genre::Absent
        }
    }

    fn resoudre(&self, objet: &OsStr) -> Result<Resolu, Silence> {
        if self.shell_muet {
            return Err(Silence::Muet);
        }
        let connu = self.objets.iter().find(|(connu, ..)| objet == *connu);
        let (_, nom, chemin) = connu.ok_or(Silence::Inconnu)?;
        Ok(Resolu {
            nom: nom.into(),
            chemin: chemin.map(PathBuf::from),
            dossier: !self.applis.contains(nom),
        })
    }

    fn demander(&self, quoi: &Quoi, patience: Duration) -> Issue {
        let refuse = self.faits.borrow().iter().any(|f| f.starts_with("choisit"));
        let changee = self.apres_un_refus.get().filter(|_| refuse);
        let issue = changee.unwrap_or(self.instance).unwrap_or(Issue::Absente);
        self.repondre(quoi, patience, issue)
    }

    fn demander_au_neuf(&self, quoi: &Quoi, patience: Duration) -> Issue {
        self.repondre(quoi, patience, self.neuve.unwrap_or(Issue::Absente))
    }

    fn attendre_un_choix(&self, dossier: &Path) -> Option<OsString> {
        assert_eq!(self.fenetres.get(), 1, "le dossier se montre d'abord");
        let _ = self.noter("attend", dossier.display());
        self.choix.map(OsString::from)
    }

    fn choisir(&self, dossier: &Path, nom: &OsStr) -> bool {
        let refus = self.refus.get();
        if refus > 0 {
            self.refus.set(refus - 1);
            self.fenetres.set(0);
        }
        let choix = format!("{} dans {}", nom.display(), dossier.display());
        self.noter("choisit", choix).is_ok() && refus == 0
    }

    fn installation_en_cours(&self) -> bool {
        self.installation
    }

    fn recif(&self) -> Option<PathBuf> {
        self.recif.map(PathBuf::from)
    }

    fn lancer_recif(&self, _: &Path, dossier: Option<&Path>) -> io::Result<()> {
        self.noter("recif", dossier.unwrap_or(Path::new("--fond")).display())?;
        if dossier.is_some() {
            self.fenetres.set(self.fenetres.get() + 1);
        }
        Ok(())
    }

    fn rendre_les_cles(&self) -> io::Result<()> {
        self.noter("rendre", "")?;
        self.rendues.set(true);
        Ok(())
    }

    fn retour(&self, objet: Option<&OsStr>) -> Option<Retour> {
        let (sienne, maintenant) = (empreinte(objet), self.heure.get());
        let heritee = self.heritee.borrow().clone();
        let prouve = heritee
            .filter(|(objet, _)| *objet == sienne)
            .and_then(|(_, marque)| marque.retour(maintenant, None));
        prouve.or_else(|| {
            let marque = self.marques.borrow().get(&sienne).copied()?;
            marque.retour(maintenant, Some(self.geste.get()))
        })
    }

    fn marquer(&self, objet: Option<&OsStr>, passage: Passage, suivi: Suivi) -> io::Result<()> {
        // L'heure n'est jamais deux fois la même : un geste est avant la marque, ou après.
        self.heure.set(self.heure.get() + 1);
        let heure = self.heure.get();
        let marque = Marque { passage, heure };
        self.heritee.replace(Some((empreinte(objet), marque)));
        if suivi == Suivi::Fichier {
            if self.pannes.contains(&"marquer") {
                return Err(io::Error::other("en panne"));
            }
            self.marques.borrow_mut().insert(empreinte(objet), marque);
        }
        Ok(())
    }

    fn par_la_cle_de_la_machine(&self, objet: Option<&OsStr>) -> io::Result<()> {
        self.explorateur("cle", objet)
    }

    fn attendre_la_cle_de_la_machine(&self) -> io::Result<()> {
        self.noter("attend", "la clé")?;
        let issue = self.lente.unwrap().map_err(io::Error::from);
        issue.inspect(|()| self.fenetres.set(self.fenetres.get() + 1))
    }

    fn ouvrir_l_explorateur(&self, objet: Option<&OsStr>) -> io::Result<()> {
        self.explorateur("explorateur", objet)
    }

    fn permissions(&self) -> io::Result<Permissions> {
        match self.pannes.contains(&"permissions") {
            true => Err(io::Error::other("en panne")),
            false => Ok(self.permissions),
        }
    }

    fn ouvrir_l_assistant(
        &self,
        assistant: Assistant,
        permissions: Permissions,
        dossier: &Path,
    ) -> io::Result<()> {
        let nom = match assistant {
            Assistant::ClaudeCode => "claude",
            Assistant::Codex => "codex",
        };
        let comment = match permissions {
            Permissions::Demandees => "",
            Permissions::SansDemande => "sans demande ",
        };
        self.noter(nom, format!("{comment}{}", dossier.display()))
    }

    fn secours(&self) -> PathBuf {
        r"C:\Local\Recif\rendre-windows.ps1".into()
    }

    fn dire(&self, texte: &str) {
        let _ = self.noter("boîte", format!(": {texte}"));
    }
}
