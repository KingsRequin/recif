//! L'écrivain d'un fichier que l'appli retient (`etat.json`, `pages.json`, `recents.json`). Le fil de
//! l'interface tient la valeur en mémoire ; un ouvrier à elle l'écrit, de façon atomique, jamais le fil de
//! l'interface. L'ouvrier seul sait ce que le fichier contient : il n'écrit que ce qui en diffère, et garde ce
//! qui n'a pas pu s'écrire.

pub mod attente;
pub mod lu;

use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use recif_core::stockage::ecrire_json;
use serde::Serialize;

#[cfg(test)]
use crate::incidents::boucle_d_essai;
use crate::incidents::signaler;

/// Un fichier tenu par un autre programme (antivirus, sauvegarde) se libère d'ordinaire aussitôt :
/// l'écriture manquée est refaite, au total [`ESSAIS`] fois. Ensuite plus rien ne bat : la valeur est
/// gardée, et la prochaine demande la reprend. Le tout tient dans l'attente de la fin de session.
const ENTRE_DEUX_ESSAIS: Duration = Duration::from_millis(200);
const ESSAIS: usize = 9;

/// Ce que l'écrivain reçoit.
enum Ordre<T> {
    /// Écrire cette valeur, si elle n'est pas déjà dans le fichier.
    Ecrire(T),
    /// Dire si la dernière valeur reçue avant est écrite, une fois qu'elle l'est ou que les essais sont finis.
    Vider(Sender<bool>),
}

/// L'écrivain d'un fichier. Son `Drop` attend que la dernière valeur reçue soit écrite, ou ses essais finis.
pub struct Ecrivain<T> {
    envoi: Option<Sender<Ordre<T>>>,
    fil: Option<JoinHandle<()>>,
}

impl<T: Clone + PartialEq + Send + 'static> Ecrivain<T> {
    /// Un écrivain qui n'écrit rien.
    pub fn aucun() -> Self {
        Self {
            envoi: None,
            fil: None,
        }
    }

    /// Un écrivain vers `chemin`, d'où `lu` a été lu ; `quoi` le dit au journal (« l'état »). `en_panne`
    /// s'exécute sur son fil quand rien ne s'écrit malgré tous ses essais, une fois jusqu'à ce que cela
    /// remarche.
    pub fn demarrer(
        quoi: &'static str,
        chemin: PathBuf,
        lu: T,
        en_panne: impl Fn() + Send + 'static,
    ) -> Self
    where
        T: Serialize,
    {
        Self::avec(
            quoi,
            lu,
            move |valeur| ecrire_json(&chemin, valeur),
            en_panne,
        )
    }

    /// [`Self::demarrer`], qui écrit par `ecrire`, sur son fil ; en erreur, elle sera refaite.
    pub fn avec(
        quoi: &'static str,
        lu: T,
        ecrire: impl FnMut(&T) -> io::Result<()> + Send + 'static,
        en_panne: impl Fn() + Send + 'static,
    ) -> Self {
        let (envoi, reception) = mpsc::channel();
        let travail = move || ecrire_jusqu_a_la_fin(quoi, lu, ecrire, en_panne, &reception);
        #[cfg(test)]
        let travail = boucle_d_essai::transmise(travail);
        let fil = thread::Builder::new()
            .name("recif-ecrivain".into())
            .spawn(travail);
        match fil {
            Ok(fil) => Self {
                envoi: Some(envoi),
                fil: Some(fil),
            },
            Err(e) => {
                signaler(format_args!(
                    "Impossible de retenir {quoi}, son ouvrier n'a pas pu naître : {e}"
                ));
                Self::aucun()
            }
        }
    }

    /// Fait écrire `valeur`, si elle diffère du fichier. D'une rafale, seule la dernière s'écrit.
    pub fn ecrire(&self, valeur: &T) {
        if let Some(envoi) = &self.envoi {
            let _ = envoi.send(Ordre::Ecrire(valeur.clone()));
        }
    }

    /// Attend au plus `limite` que la dernière valeur envoyée soit écrite ; faux si elle ne l'est pas. Pour la
    /// fin de session, où le processus peut être tué dès qu'il rend la main : c'est la seule
    /// attente du fil de l'interface, et elle est bornée.
    pub fn vider(&self, limite: Duration) -> bool {
        let Some(envoi) = &self.envoi else {
            return true;
        };
        let (fait, attente) = mpsc::channel();
        envoi.send(Ordre::Vider(fait)).is_ok() && attente.recv_timeout(limite) == Ok(true)
    }
}

/// Le fil de l'écrivain : chaque rafale d'ordres reçue écrit sa dernière valeur, puis prévient
/// ceux qui attendaient ; jusqu'à ce que l'écrivain soit lâché. `ecrit` est ce que le fichier
/// contient, `reste` ce qui n'a pas pu s'y écrire.
fn ecrire_jusqu_a_la_fin<T: PartialEq>(
    quoi: &str,
    mut ecrit: T,
    mut ecrire: impl FnMut(&T) -> io::Result<()>,
    en_panne: impl Fn(),
    reception: &Receiver<Ordre<T>>,
) {
    let mut panne_dite = false;
    let mut reste: Option<T> = None;
    let mut attentes: Vec<Sender<bool>> = Vec::new();
    let mut essais = 0;
    loop {
        let recu = if essais == 0 {
            reception.recv().map_err(RecvTimeoutError::from)
        } else {
            reception.recv_timeout(ENTRE_DEUX_ESSAIS)
        };
        match recu {
            Ok(premier) => {
                for ordre in std::iter::once(premier).chain(reception.try_iter()) {
                    match ordre {
                        Ordre::Ecrire(valeur) => reste = Some(valeur).filter(|v| *v != ecrit),
                        Ordre::Vider(fait) => attentes.push(fait),
                    }
                }
                essais = ESSAIS;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) if essais == 0 => return,
            Err(RecvTimeoutError::Disconnected) => thread::sleep(ENTRE_DEUX_ESSAIS),
        }
        essais -= 1;
        if let Some(valeur) = reste.take() {
            match ecrire(&valeur) {
                Ok(()) => {
                    ecrit = valeur;
                    panne_dite = false;
                }
                Err(e) => {
                    if essais == 0 {
                        signaler(format_args!(
                            "Impossible d'écrire {quoi}, malgré {ESSAIS} essais : {e}"
                        ));
                        if !std::mem::replace(&mut panne_dite, true) {
                            en_panne();
                        }
                    }
                    reste = Some(valeur);
                }
            }
        }
        if reste.is_none() {
            essais = 0;
        }
        if essais == 0 {
            for fait in attentes.drain(..) {
                let _ = fait.send(reste.is_none());
            }
        }
    }
}

impl<T> Drop for Ecrivain<T> {
    fn drop(&mut self) {
        self.envoi.take();
        if let Some(fil) = self.fil.take() {
            let _ = fil.join();
        }
    }
}

#[cfg(test)]
mod tests;
