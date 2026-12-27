//! La garde du fil « recif-office » : un gestionnaire qui ne répond plus (une boîte de dialogue que l'on
//! ne voit pas, un document coincé) ne le tient qu'un temps. Son appel est annulé, sa boîte de dialogue
//! refermée, et, s'il s'entête, le programme que l'aperçu a fait naître est arrêté, ou l'hôte de Windows
//! qui ne sert que Récif (`office/hotes.rs`). Si rien n'y fait, le document est abandonné, et ceux qui
//! suivent aussi, jusqu'à ce que l'appel rende.

use std::io;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::System::Com::CoCancelCall;

use super::{hotes, serveurs};
use crate::com::ComDuFil;

/// Les temps laissés à un gestionnaire.
#[derive(Debug, Clone, Copy)]
pub(super) struct Delais {
    /// Quand rien d'autre n'attend : un premier Word met 2 s, un gros classeur sur un disque lent bien
    /// plus.
    pub seul: Duration,
    /// Quand un autre document, ou la fermeture, attend derrière lui.
    pub presse: Duration,
    /// Entre deux efforts pour le débloquer.
    pub entre_deux: Duration,
    /// De même, une fois le document abandonné.
    pub apres: Duration,
}

impl Default for Delais {
    fn default() -> Self {
        Self {
            seul: Duration::from_secs(20),
            presse: Duration::from_secs(3),
            entre_deux: Duration::from_secs(1),
            apres: Duration::from_secs(30),
        }
    }
}

/// Après ces efforts, le document est abandonné : son gestionnaire est dans Récif même, ou l'utilisateur
/// se sert du programme. Les essais se font alors rares.
pub(super) const EFFORTS: u32 = 5;

/// Un appel en cours au gestionnaire.
#[derive(Debug, Clone)]
pub(super) struct Appel {
    /// Le distingue du suivant.
    pub numero: u64,
    pub debut: Instant,
    /// Depuis quand un autre ordre attend.
    pub presse: Option<Instant>,
    /// Combien d'efforts pour le débloquer, et l'heure du dernier.
    pub efforts: u32,
    pub dernier: Instant,
    /// Le programme qui le sert.
    pub programme: Option<Programme>,
}

/// Le programme d'un gestionnaire, et l'heure (`FILETIME`) avant laquelle il n'est pas de nous.
#[derive(Debug, Clone)]
pub(super) struct Programme {
    pub nom: String,
    pub depuis: u64,
    /// Pour un hôte de Windows (`hotes.rs`), la fenêtre enfant où le nôtre dessine.
    pub hote_dans: Option<isize>,
}

impl Appel {
    fn nouveau(numero: u64, maintenant: Instant, presse: bool) -> Self {
        Self {
            numero,
            debut: maintenant,
            presse: presse.then_some(maintenant),
            efforts: 0,
            dernier: maintenant,
            programme: None,
        }
    }

    /// L'heure du prochain effort, ou de l'abandon, après [`EFFORTS`].
    pub fn echeance(&self, delais: &Delais) -> Instant {
        match self.efforts {
            0 => {
                let seul = self.debut + delais.seul;
                self.presse.map_or(seul, |p| seul.min(p + delais.presse))
            }
            1..=EFFORTS => self.dernier + delais.entre_deux,
            _ => self.dernier + delais.apres,
        }
    }
}

#[derive(Default)]
struct Suivi {
    appel: Option<Appel>,
    finie: bool,
}

/// L'appel que l'on peut annuler.
#[derive(Default)]
struct Annulable {
    /// Le numéro du dernier appel commencé.
    numero: u64,
    en_cours: bool,
}

/// Ce que partagent le fil gardé et sa garde.
#[derive(Default)]
pub(super) struct Garde {
    suivi: Mutex<Suivi>,
    /// Tenu pendant une annulation, dont seul le fil gardé attend la fin. À part de `suivi`, que prend celui de
    /// l'interface ; les deux ne se tiennent jamais ensemble.
    annulable: Mutex<Annulable>,
    reveil: Condvar,
    delais: Delais,
}

impl Garde {
    #[cfg(test)]
    pub fn avec(delais: Delais) -> Self {
        Self {
            delais,
            ..Self::default()
        }
    }

    /// Lance le fil de la garde. À chaque effort, `debloquer`, puis `annuler` si l'appel est encore en cours ;
    /// `abandonner` quand le document ne viendra plus.
    pub fn lancer(
        self: &Arc<Self>,
        debloquer: impl Fn(&Appel) + Send + 'static,
        annuler: impl Fn() + Send + 'static,
        abandonner: impl Fn() + Send + 'static,
    ) -> io::Result<()> {
        let garde = Arc::clone(self);
        thread::Builder::new()
            .name("recif-office-garde".into())
            .spawn(move || {
                // Annuler un appel demande COM.
                let _com = ComDuFil::initialiser();
                garde.veiller(|appel| match appel.efforts {
                    EFFORTS => abandonner(),
                    _ => {
                        debloquer(appel);
                        garde.si_en_cours(appel, &annuler);
                    }
                });
            })?;
        Ok(())
    }

    /// Un appel commence ; `presse`, d'autres ordres attendent déjà.
    pub fn commencer(&self, presse: bool) {
        let numero = {
            let mut annulable = self.annulable();
            annulable.numero += 1;
            annulable.en_cours = true;
            annulable.numero
        };
        self.suivi().appel = Some(Appel::nouveau(numero, Instant::now(), presse));
        self.reveil.notify_all();
    }

    /// L'appel en cours se fait dans ce programme.
    pub fn servi_par(&self, programme: Option<Programme>) {
        if let Some(appel) = &mut self.suivi().appel {
            appel.programme = programme;
        }
    }

    /// Un autre ordre attend la fin de l'appel en cours.
    pub fn presser(&self) {
        if let Some(appel) = &mut self.suivi().appel {
            appel.presse.get_or_insert_with(Instant::now);
            self.reveil.notify_all();
        }
    }

    /// L'appel a rendu ; vrai s'il a fallu le débloquer.
    pub fn terminer(&self) -> bool {
        self.annulable().en_cours = false;
        let appel = self.suivi().appel.take();
        self.reveil.notify_all();
        appel.is_some_and(|a| a.efforts > 0)
    }

    /// Fait `geste` si `appel` est encore celui en cours, qui ne peut finir avant lui : arrêter un programme
    /// le débloque déjà, et l'annulation tomberait sur le document suivant.
    fn si_en_cours(&self, appel: &Appel, geste: impl FnOnce()) {
        let annulable = self.annulable();
        if annulable.en_cours && annulable.numero == appel.numero {
            geste();
        }
    }

    /// Vrai si l'appel en cours est abandonné : trop d'efforts, et il n'a pas rendu.
    pub fn est_abandonne(&self) -> bool {
        let suivi = self.suivi();
        suivi.appel.as_ref().is_some_and(|a| a.efforts > EFFORTS)
    }

    pub fn finir(&self) {
        self.suivi().finie = true;
        self.reveil.notify_all();
    }

    fn suivi(&self) -> MutexGuard<'_, Suivi> {
        self.suivi.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn annulable(&self) -> MutexGuard<'_, Annulable> {
        self.annulable
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Vrai pendant une annulation.
    #[cfg(test)]
    pub fn est_retenue(&self) -> bool {
        self.annulable.try_lock().is_err()
    }

    /// Dort tant qu'aucun appel ne dure trop ; `debloquer` est appelé hors du verrou.
    pub(super) fn veiller(&self, debloquer: impl Fn(&Appel)) {
        let mut suivi = self.suivi();
        while !suivi.finie {
            let echeance = suivi.appel.as_ref().map(|a| a.echeance(&self.delais));
            let Some(echeance) = echeance else {
                suivi = self
                    .reveil
                    .wait(suivi)
                    .unwrap_or_else(PoisonError::into_inner);
                continue;
            };
            let maintenant = Instant::now();
            if maintenant < echeance {
                let attente = self.reveil.wait_timeout(suivi, echeance - maintenant);
                suivi = attente.unwrap_or_else(PoisonError::into_inner).0;
                continue;
            }
            let Some(appel) = &mut suivi.appel else {
                continue;
            };
            let vu = appel.clone();
            appel.efforts += 1;
            appel.dernier = maintenant;
            drop(suivi);
            debloquer(&vu);
            suivi = self.suivi();
        }
    }
}

/// Annule l'appel de COM en cours sur le fil Windows `fil`.
pub(super) fn annuler(fil: u32) {
    // SAFETY: sans pointeur ; sans appel à annuler, une erreur sans suite.
    let _ = unsafe { CoCancelCall(fil, 0) };
}

/// Un effort pour rendre la main au fil tenu par `appel`, qui sera ensuite annulé : d'abord doucement, puis en
/// arrêtant le programme.
pub(super) fn debloquer(appel: &Appel) {
    if let Some(programme) = &appel.programme {
        let insiste = appel.efforts > 0;
        match programme.hote_dans {
            Some(enfant) if insiste => hotes::arreter(&programme.nom, enfant),
            Some(_) => {}
            None => {
                serveurs::reperer(programme);
                serveurs::fermer_les_boites(&programme.nom);
                if insiste {
                    serveurs::arreter(&programme.nom);
                }
            }
        }
    }
}
