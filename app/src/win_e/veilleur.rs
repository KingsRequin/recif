//! Ce que fait le fil de l'écoute, un ordre après l'autre : la poser, la reposer, la remplacer, la lâcher.

use std::io;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender};

use recif_sys::reveil;
use recif_sys::win_e::{self, Numero, Ordre as OrdreDesGestes};

use super::demande::{Demande, Pose};
use crate::journal;

/// Une écoute morte, ou refusée, se remplace une fois ; au second échec de suite, Win+E reste à Windows.
const ECHECS: u32 = 2;

/// Une écoute posée. La lâcher la retire, et ouvre l'Explorateur si une demande n'a pas sa fenêtre.
pub trait Ecoute: Send {
    /// Faux : elle est morte.
    fn montree(&self, numero: Numero) -> bool;
    /// Faux : elle est morte.
    fn reposer(&self) -> bool;
}

impl Ecoute for win_e::Ecoute {
    fn montree(&self, numero: Numero) -> bool {
        win_e::Ecoute::montree(self, numero)
    }

    fn reposer(&self) -> bool {
        win_e::Ecoute::reposer(self)
    }
}

/// Le guet des réveils, tant qu'il vit.
pub trait Guet: Send {
    /// Ce que Windows a refusé, au démarrage de la session par exemple, se redemande.
    fn completer(&self);
}

impl Guet for reveil::Reveils {
    fn completer(&self) {
        reveil::Reveils::completer(self);
    }
}

/// Appelé à chaque Win+E, sur le fil du crochet.
pub type Demander = Box<dyn Fn(Numero) + Send>;
pub type Poser = Box<dyn Fn(OrdreDesGestes, Demander) -> io::Result<Box<dyn Ecoute>> + Send>;
type Renoncer = Box<dyn Fn(Option<&io::Error>) + Send>;
type Guetter = Box<dyn Fn(Box<dyn Fn() + Send>) -> io::Result<Box<dyn Guet>> + Send>;

/// Ce qui est hors de Récif, qu'un essai remplace.
pub struct Moyens {
    /// Le réglage est allumé.
    pub allume: Box<dyn Fn() -> io::Result<bool> + Send>,
    /// Celui de la prochaine écoute.
    pub ordre: Box<dyn Fn() -> OrdreDesGestes + Send>,
    pub poser: Poser,
    /// Appelle à chaque réveil du PC et déverrouillage, tant que ce qu'il rend vit.
    pub guetter: Guetter,
    /// Porte un Win+E au fil de l'interface, sans l'attendre.
    pub remettre: Arc<dyn Fn(Demande) + Send + Sync>,
    /// Reçoit la raison qui laisse Win+E à Windows ; rien quand l'écoute est posée, ou n'est plus voulue.
    pub renoncer: Renoncer,
}

pub enum Ordre {
    /// Le réglage se relit ; l'écoute se pose, se repose ou se retire.
    Suivre,
    Recommencer,
    /// La fenêtre de cette demande se voit.
    Montree(Arc<Pose>, Numero),
    Finir,
}

pub struct Veilleur {
    moyens: Moyens,
    /// Pour ce qui naît d'une écoute.
    ordres: Sender<Ordre>,
    posee: Option<(Box<dyn Ecoute>, Arc<Pose>)>,
    /// Le guet des réveils, tant qu'une écoute est voulue.
    reveils: Option<Box<dyn Guet>>,
    /// Les échecs de suite.
    echecs: u32,
    /// Le dernier avertissement au journal, qui se répéterait à chaque ordre.
    dit: Option<String>,
}

impl Veilleur {
    pub fn nouveau(moyens: Moyens, ordres: Sender<Ordre>) -> Self {
        Self {
            moyens,
            ordres,
            posee: None,
            reveils: None,
            echecs: 0,
            dit: None,
        }
    }

    /// `premier` et ceux qui sont déjà arrivés, les fenêtres montrées d'abord : lire le registre prend du temps, et
    /// l'Explorateur n'attend pas. Faux une fois fini.
    pub fn traiter_les_arrives(&mut self, premier: Ordre, recus: &Receiver<Ordre>) -> bool {
        let arrives = std::iter::once(premier).chain(recus.try_iter());
        let (montrees, autres): (Vec<_>, Vec<_>) =
            arrives.partition(|ordre| matches!(ordre, Ordre::Montree(..)));
        montrees
            .into_iter()
            .chain(autres)
            .all(|ordre| self.traiter(ordre))
    }

    /// Faux une fois fini.
    fn traiter(&mut self, ordre: Ordre) -> bool {
        match ordre {
            Ordre::Suivre => self.suivre(),
            Ordre::Recommencer => {
                self.lacher(true);
                self.suivre();
            }
            Ordre::Montree(pose, numero) => self.montree(&pose, numero),
            Ordre::Finir => {
                self.reveils = None;
                self.lacher(false);
                return false;
            }
        }
        true
    }

    fn suivre(&mut self) {
        let allume = (self.moyens.allume)().unwrap_or_else(|e| {
            self.dire(format!(
                "Le réglage ne se lit pas, Win+E reste tel quel : {e}"
            ));
            self.posee.is_some()
        });
        if !allume {
            self.reveils = None;
            self.lacher(true);
            self.echecs = 0;
            self.dit = None;
            (self.moyens.renoncer)(None);
            return;
        }
        self.guetter_les_reveils();
        match &self.posee {
            Some((ecoute, _)) if ecoute.reposer() => self.echecs = 0,
            Some(_) => self.remplacer(),
            None => self.poser(),
        }
    }

    fn guetter_les_reveils(&mut self) {
        if let Some(reveils) = &self.reveils {
            reveils.completer();
            return;
        }
        let ordres = self.ordres.clone();
        let rappel = Box::new(move || {
            let _ = ordres.send(Ordre::Suivre);
        });
        match (self.moyens.guetter)(rappel) {
            Ok(reveils) => self.reveils = Some(reveils),
            Err(e) => self.dire(format!("Le réveil du PC ne se verra pas : {e}")),
        }
    }

    /// Un numéro d'une écoute passée ne dit rien à la neuve : les siens recommencent.
    fn montree(&mut self, pose: &Arc<Pose>, numero: Numero) {
        pose.oublier(numero);
        match &self.posee {
            Some((_, sienne)) if !Arc::ptr_eq(sienne, pose) => {}
            Some((ecoute, _)) if ecoute.montree(numero) => self.echecs = 0,
            Some(_) => self.remplacer(),
            None => {}
        }
    }

    /// Elle est morte.
    fn remplacer(&mut self) {
        self.lacher(true);
        self.compter_un_echec(&io::Error::other("l'écoute s'est arrêtée"));
        self.poser();
    }

    fn poser(&mut self) {
        while self.echecs < ECHECS {
            let ordre = (self.moyens.ordre)();
            let pose = Arc::new(Pose::nouvelle(ordre));
            let (sienne, ordres) = (Arc::clone(&pose), self.ordres.clone());
            let remettre = Arc::clone(&self.moyens.remettre);
            let demander = Box::new(move |numero| {
                remettre(Demande::nouvelle(
                    numero,
                    Arc::clone(&sienne),
                    ordres.clone(),
                ));
            });
            match (self.moyens.poser)(ordre, demander) {
                Ok(ecoute) => {
                    self.posee = Some((ecoute, pose));
                    (self.moyens.renoncer)(None);
                    return;
                }
                // Un essai la tient : elle se reprendra au prochain ordre.
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    self.dire(format!("Win+E reste à Windows pour l'instant : {e}"));
                    return;
                }
                Err(e) => self.compter_un_echec(&e),
            }
        }
    }

    fn compter_un_echec(&mut self, raison: &io::Error) {
        self.echecs += 1;
        if self.echecs == ECHECS {
            (self.moyens.renoncer)(Some(raison));
        }
    }

    /// Une demande que l'interface n'a pas prise va à l'Explorateur, et elle la jettera. `recif_montrera` : celles
    /// qu'elle a prises auront leur fenêtre ; sinon elles vont à l'Explorateur aussi.
    fn lacher(&mut self, recif_montrera: bool) {
        let Some((ecoute, pose)) = self.posee.take() else {
            return;
        };
        let prises = pose.finir();
        if recif_montrera {
            for numero in prises {
                // Morte, elle a déjà ouvert l'Explorateur.
                let _ = ecoute.montree(numero);
            }
        }
    }

    /// Une fois de suite.
    fn dire(&mut self, texte: String) {
        if self.dit.as_ref() != Some(&texte) {
            journal::avertissement(&texte);
            self.dit = Some(texte);
        }
    }
}
