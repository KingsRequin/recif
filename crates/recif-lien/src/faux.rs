//! Un registre en mémoire pour les essais : il se compare d'un coup, note chaque écriture et en refuse à la demande. Et des
//! paquets de Windows, de même.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use windows::Win32::Foundation::ERROR_ACCESS_DENIED;

use crate::cles::{Brut, PORTE, Valeur};
use crate::paquets::{Inscrit, Paquets};
use crate::registre::RegistreEcrit;

/// Les clés par leur chemin en minuscules : comme Windows, le registre garde la casse et l'ignore.
pub type Image = BTreeMap<String, CleFausse>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CleFausse {
    pub nom: String,
    pub valeurs: BTreeMap<String, (String, Brut)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Geste {
    Ecrire(Valeur),
    Supprimer(Valeur),
    SupprimerCle(String),
}

/// Ce que le registre refuse, par le rang du geste, à partir de 0. Un refus d'écrire laisse la clé créée.
#[derive(Clone, Copy, Debug, Default)]
pub enum Refus {
    #[default]
    Aucun,
    Le(usize),
    DepuisLe(usize),
    /// Ce geste-là est accepté, et n'a aucun effet sur une valeur.
    SansEffet(usize),
}

#[derive(Default)]
pub struct RegistreFaux {
    cles: RefCell<Image>,
    gestes: RefCell<Vec<Geste>>,
    pub refus: Cell<Refus>,
}

impl RegistreFaux {
    /// Un autre logiciel écrit : ni noté, ni refusé.
    pub fn ailleurs(&self, cle: &str, nom: &str, brut: Brut) {
        self.creer(cle);
        let mut cles = self.cles.borrow_mut();
        let valeurs = &mut cles.get_mut(&cle.to_lowercase()).unwrap().valeurs;
        let deja = valeurs.remove(&nom.to_lowercase());
        let nom_garde = deja.map_or(nom.to_owned(), |(nom, _)| nom);
        valeurs.insert(nom.to_lowercase(), (nom_garde, brut));
    }

    /// Un autre logiciel crée une clé, et celles qui la portent.
    pub fn creer(&self, cle: &str) {
        let mut cles = self.cles.borrow_mut();
        let fins = cle.match_indices('\\').map(|(fin, _)| fin);
        for fin in fins.chain([cle.len()]) {
            let nom = &cle[..fin];
            let neuve = || CleFausse {
                nom: nom.into(),
                ..CleFausse::default()
            };
            cles.entry(nom.to_lowercase()).or_insert_with(neuve);
        }
    }

    /// Un autre logiciel enlève une valeur.
    pub fn enlever(&self, cle: &str, nom: &str) {
        if let Some(cle) = self.cles.borrow_mut().get_mut(&cle.to_lowercase()) {
            cle.valeurs.remove(&nom.to_lowercase());
        }
    }

    pub fn image(&self) -> Image {
        self.cles.borrow().clone()
    }

    /// Les gestes faits depuis le dernier appel, refusés compris.
    pub fn gestes(&self) -> Vec<Geste> {
        self.gestes.take()
    }

    /// Note le geste ; faux s'il doit rester sans effet.
    fn noter(&self, geste: Geste) -> io::Result<bool> {
        let mut gestes = self.gestes.borrow_mut();
        let rang = gestes.len();
        gestes.push(geste);
        let refuse = match self.refus.get() {
            Refus::Aucun => false,
            Refus::Le(n) => rang == n,
            Refus::DepuisLe(n) => rang >= n,
            Refus::SansEffet(n) => return Ok(rang != n),
        };
        if refuse {
            return Err(io::Error::from_raw_os_error(ERROR_ACCESS_DENIED.0 as i32));
        }
        Ok(true)
    }
}

impl RegistreEcrit for RegistreFaux {
    fn lire(&self, v: &Valeur) -> io::Result<Option<Brut>> {
        let cles = self.cles.borrow();
        let cle = cles.get(&v.cle.to_lowercase());
        let valeur = cle.and_then(|cle| cle.valeurs.get(&v.nom.to_lowercase()));
        Ok(valeur.map(|(_, brut)| brut.clone()))
    }

    fn sous_cles(&self, cle: &str) -> io::Result<Option<Vec<String>>> {
        let cles = self.cles.borrow();
        let cle = cle.to_lowercase();
        if !cles.contains_key(&cle) {
            return Ok(None);
        }
        let filles = cles.iter().filter_map(|(chemin, fille)| {
            let (mere, _) = chemin.rsplit_once('\\')?;
            let (_, nom) = fille.nom.rsplit_once('\\')?;
            (mere == cle).then(|| nom.to_owned())
        });
        Ok(Some(filles.collect()))
    }

    fn ecrire(&self, v: &Valeur, brut: &Brut) -> io::Result<()> {
        let issue = self.noter(Geste::Ecrire(v.clone()));
        self.creer(&v.cle);
        if issue? {
            self.ailleurs(&v.cle, &v.nom, brut.clone());
        }
        Ok(())
    }

    fn supprimer(&self, v: &Valeur) -> io::Result<()> {
        if self.noter(Geste::Supprimer(v.clone()))? {
            self.enlever(&v.cle, &v.nom);
        }
        Ok(())
    }

    fn supprimer_cle_vide(&self, cle: &str) -> io::Result<()> {
        let Some(filles) = self.sous_cles(cle)? else {
            return Ok(());
        };
        let basse = cle.to_lowercase();
        if !filles.is_empty() || !self.cles.borrow()[&basse].valeurs.is_empty() {
            return Ok(());
        }
        self.noter(Geste::SupprimerCle(cle.into()))?;
        self.cles.borrow_mut().remove(&basse);
        Ok(())
    }
}

/// Les pannes des paquets de Windows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Panne {
    #[default]
    Aucune,
    Lecture,
    /// Seulement une fois un paquet retiré.
    LectureApresRetrait,
    Ajout,
    /// Accepté, et sans effet.
    AjoutMuet,
    Retrait,
    /// Windows ne répond pas à temps ; le geste peut finir plus tard.
    Attente,
}

/// Dit l'état du reste, pour ce paquet.
type Temoin = Box<dyn Fn(&str) -> String>;

/// Des paquets en mémoire ; comme Windows, ils refusent un nom déjà inscrit et une DLL absente.
#[derive(Default)]
pub struct PaquetsFaux {
    pub inscrits: RefCell<BTreeMap<String, Inscrit>>,
    pub sans_mode_developpeur: Cell<bool>,
    pub panne: Cell<Panne>,
    /// Celle de Windows.
    pub version: RefCell<String>,
    /// Combien de fois Windows a dit ses paquets.
    pub lectures: Cell<usize>,
    gestes: RefCell<Vec<String>>,
    /// Ce qui s'ajoute à chaque geste noté : l'état du reste pour ce paquet, à ce moment.
    pub temoin: Option<Temoin>,
}

impl PaquetsFaux {
    /// Les gestes faits depuis le dernier appel, refusés compris.
    pub fn gestes(&self) -> Vec<String> {
        self.gestes.take()
    }

    fn noter(&self, geste: &str, nom: &str) {
        let temoin = self
            .temoin
            .as_ref()
            .map(|temoin| format!(" [{}]", temoin(nom)));
        let temoin = temoin.unwrap_or_default();
        self.gestes
            .borrow_mut()
            .push(format!("{geste} {nom}{temoin}"));
    }

    fn panne(&self, pannes: &[Panne], dite: &str) -> io::Result<()> {
        if self.panne.get() == Panne::Attente && dite != "lecture" {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "trop long"));
        }
        if pannes.contains(&self.panne.get()) {
            return Err(io::Error::other(format!("{dite} en panne")));
        }
        Ok(())
    }
}

impl Paquets for PaquetsFaux {
    fn mode_developpeur(&self) -> io::Result<bool> {
        Ok(!self.sans_mode_developpeur.get())
    }

    fn windows(&self) -> String {
        self.version.borrow().clone()
    }

    fn inscrits(&self, nom: &str) -> io::Result<Vec<Inscrit>> {
        self.lectures.update(|n| n + 1);
        self.panne(&[Panne::Lecture], "lecture")?;
        let retrait = |geste: &String| geste.split(' ').take(2).eq(["retrait", nom]);
        if self.gestes.borrow().iter().any(retrait) {
            self.panne(&[Panne::LectureApresRetrait], "lecture")?;
        }
        Ok(self
            .inscrits
            .borrow()
            .get(nom)
            .cloned()
            .into_iter()
            .collect())
    }

    fn inscrire(&self, manifeste: &Path, externe: &Path) -> io::Result<()> {
        let texte = fs::read_to_string(manifeste)?;
        let entre = |debut: &str| {
            let (_, suite) = texte.split_once(debut).expect("dans le manifeste");
            suite.split_once('"').expect("un guillemet").0.to_owned()
        };
        let nom = entre("Identity Name=\"");
        self.noter("ajout", &nom);
        self.panne(&[Panne::Ajout], "ajout")?;
        if self.panne.get() == Panne::AjoutMuet {
            return Ok(());
        }
        if self.inscrits.borrow().contains_key(&nom) {
            return Err(io::Error::other("déjà inscrit"));
        }
        if !externe.join(entre(" Path=\"")).is_file() || !externe.join(PORTE).is_file() {
            return Err(io::Error::other("DLL ou porte absente"));
        }
        let inscrit = Inscrit {
            nom_entier: nom.clone(),
            dossier: manifeste.parent().expect("un dossier").into(),
            entier: true,
        };
        self.inscrits.borrow_mut().insert(nom, inscrit);
        Ok(())
    }

    fn retirer(&self, nom_entier: &str) -> io::Result<()> {
        self.noter("retrait", nom_entier);
        self.panne(&[Panne::Retrait], "retrait")?;
        self.inscrits.borrow_mut().remove(nom_entier);
        Ok(())
    }
}
