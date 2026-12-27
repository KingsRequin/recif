//! Un fichier (`pages.json`, `etiquettes.json`) que Windows n'a pas laissé lire au lancement (R1230) : un antivirus ou
//! une sauvegarde le tenait. Un ouvrier le relit, de plus en plus espacé, et s'arrête dès qu'il l'a lu. D'ici là rien
//! ne s'y écrit, et ce qui se déplace est gardé pour ce qui sera lu.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use crate::incidents::{signaler, sur_la_boucle};
use crate::journal;
use crate::ouvriers;

/// L'attente avant chaque nouvelle lecture ; la dernière se répète.
const DELAIS: [Duration; 6] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(10),
    Duration::from_secs(30),
    Duration::from_secs(60),
];
/// Entre deux lectures quand Récif s'arrête.
const A_L_ARRET: Duration = Duration::from_millis(200);
/// Autant de déplacements gardés au plus : un fichier que Windows refuse pour de bon ne remplit pas la
/// mémoire.
const PLAFOND: usize = 50_000;

/// L'attente du fichier. La lâcher arrête l'ouvrier, sans l'attendre : il ne fait que lire.
///
/// `L` est ce que le fichier donne, `B` ce qui a bougé.
pub struct Attente<L, B> {
    /// « les pages ».
    quoi: &'static str,
    chemin: PathBuf,
    ecrire: bool,
    /// Ce qui a bougé depuis le lancement, dans l'ordre.
    gardes: Vec<B>,
    nombre: usize,
    /// Le [`PLAFOND`] est atteint : plus rien ne se garde.
    plein: bool,
    /// Demande de lire sans plus espacer, jusqu'à cet instant.
    presser: Sender<Instant>,
    lues: Receiver<L>,
}

impl<L: Send + 'static, B> Attente<L, B> {
    /// Relit `chemin` par `lire`. `prevenir` s'exécute sur le fil de l'interface quand c'est fait. Rien de ce qui bouge
    /// n'est à retenir sans `ecrire`.
    pub fn demarrer(
        quoi: &'static str,
        chemin: PathBuf,
        ecrire: bool,
        lire: fn(&Path, bool) -> io::Result<L>,
        prevenir: fn(),
    ) -> Self {
        let (presser, pressions) = mpsc::channel();
        let (envoi, lues) = mpsc::channel();
        let ouvrier = {
            let chemin = chemin.clone();
            move || {
                if let Some(lu) = relire(&pressions, || lire(&chemin, ecrire))
                    && envoi.send(lu).is_ok()
                {
                    sur_la_boucle(move || format!("la remise de {quoi}, enfin lu"), prevenir);
                }
            }
        };
        if let Err(e) = ouvriers::lancer("recif-attente", ouvrier) {
            signaler(format_args!(
                "Le fichier qui tient {quoi} ne sera pas relu, son ouvrier n'a pas pu naître : {e}"
            ));
        }
        Self {
            quoi,
            chemin,
            ecrire,
            gardes: Vec::new(),
            nombre: 0,
            plein: false,
            presser,
            lues,
        }
    }

    /// Un fichier que personne ne relit.
    #[cfg(test)]
    pub fn sans_ouvrier() -> Self {
        Self {
            quoi: "un essai",
            chemin: PathBuf::new(),
            ecrire: false,
            gardes: Vec::new(),
            nombre: 0,
            plein: false,
            presser: mpsc::channel().0,
            lues: mpsc::channel().1,
        }
    }

    /// `bouge` compte pour `nombre` déplacements.
    pub fn garder(&mut self, bouge: B, nombre: usize) {
        let nombre = self.nombre + nombre;
        if self.plein || nombre > PLAFOND {
            if !std::mem::replace(&mut self.plein, true) {
                signaler(format_args!(
                    "Trop de déplacements pendant que le fichier qui tient {} ne se laisse pas lire : les \
                     prochains ne seront pas suivis",
                    self.quoi
                ));
            }
            return;
        }
        self.nombre = nombre;
        self.gardes.push(bouge);
    }

    /// Des déplacements se perdraient si Récif s'arrêtait là.
    pub fn a_retenir(&self) -> bool {
        self.ecrire && !self.gardes.is_empty()
    }

    /// Ce que l'ouvrier a lu, s'il y est arrivé.
    pub fn recues(&self) -> Option<L> {
        self.lues.try_recv().ok()
    }

    /// Une dernière lecture avant l'arrêt, refaite jusqu'à `limite`.
    pub fn derniere_lecture(&self, limite: Duration) -> Option<L> {
        // En erreur : il a fini, ce qu'il a lu attend.
        let _ = self.presser.send(Instant::now() + limite);
        self.lues.recv_timeout(limite).ok()
    }

    /// Le fichier est lu : ce qui a bougé depuis le lancement, dans l'ordre, à refaire sur ce qu'il donne.
    pub fn finir(&mut self) -> Vec<B> {
        journal::info(format_args!(
            "{} : enfin lu ; déplacements suivis depuis le lancement : {}",
            self.chemin.display(),
            self.nombre
        ));
        self.nombre = 0;
        std::mem::take(&mut self.gardes)
    }

    /// Récif s'arrête : ce que le fichier, jamais lu, ne saura pas se dit au journal.
    pub fn renoncer(&self) {
        if self.a_retenir() {
            signaler(format_args!(
                "Récif s'arrête sans avoir pu lire {} : {} n'ont pas suivi {} déplacement(s)",
                self.chemin.display(),
                self.quoi,
                self.nombre
            ));
        }
    }

    pub fn chemin(&self) -> &Path {
        &self.chemin
    }
}

/// Lit par `lire` après chaque délai, ou aussitôt pressé, jusqu'à y arriver ; `None` si plus personne
/// n'attend.
fn relire<T>(pressions: &Receiver<Instant>, lire: impl Fn() -> io::Result<T>) -> Option<T> {
    let mut essais = 0;
    let mut limite: Option<Instant> = None;
    loop {
        limite = limite.filter(|limite| *limite > Instant::now());
        let delai = match limite {
            Some(_) => A_L_ARRET,
            None => DELAIS[essais.min(DELAIS.len() - 1)],
        };
        match pressions.recv_timeout(delai) {
            Ok(jusque) => limite = Some(jusque),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return None,
        }
        if let Ok(lu) = lire() {
            return Some(lu);
        }
        essais += 1;
    }
}
