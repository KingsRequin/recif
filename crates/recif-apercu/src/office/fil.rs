//! Le fil « recif-office » : un appartement unique de COM, sa boucle de messages, et ses ordres un à un.

use std::any::Any;
use std::collections::VecDeque;
use std::ffi::OsStr;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoEnableCallCancellation, CoInitializeEx,
    CoUninitialize,
};
use windows::Win32::System::Threading::{CreateEventW, GetCurrentThreadId, INFINITE, SetEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE,
    PeekMessageW, QS_ALLINPUT, TranslateMessage,
};

use super::garde::{self, Garde};
use super::montage::{Commande, Montage};
use super::{Dire, EvenementOffice, Ordre, Trouver, molette, serveurs};

/// Les ordres du fil, et de quoi le réveiller.
pub(super) struct Boite {
    file: Mutex<File>,
    reveil: Reveil,
    pub garde: Arc<Garde>,
    dire: Dire,
}

#[derive(Default)]
struct File {
    ordres: VecDeque<Ordre>,
    /// L'ordre en cours est un document à montrer, qui n'a pas encore sa réponse.
    a_repondre: bool,
    /// L'appel en cours est abandonné : rien ne se montrera avant qu'il ne rende.
    coince: bool,
}

/// Un événement de Windows, qui réveille aussi une boucle de messages.
struct Reveil(HANDLE);

// SAFETY: une poignée d'événement sert depuis tous les fils.
unsafe impl Send for Reveil {}
// SAFETY: comme au-dessus.
unsafe impl Sync for Reveil {}

impl Drop for Reveil {
    fn drop(&mut self) {
        // SAFETY: notre poignée, fermée une fois.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

impl Ordre {
    /// Il retire le document montré, ou en train de l'être.
    fn remplace(&self) -> bool {
        matches!(
            self,
            Ordre::Montrer { .. } | Ordre::Retirer | Ordre::Liberer | Ordre::Finir
        )
    }
}

impl Boite {
    pub fn nouvelle(dire: Dire) -> io::Result<Self> {
        Self::avec(dire, Garde::default())
    }

    pub fn avec(dire: Dire, garde: Garde) -> io::Result<Self> {
        // SAFETY: sans pointeur ; réarmé à chaque réveil.
        let reveil = unsafe { CreateEventW(None, false, false, None) }.map_err(io::Error::from)?;
        Ok(Self {
            file: Mutex::default(),
            reveil: Reveil(reveil),
            garde: Arc::new(garde),
            dire,
        })
    }

    pub fn poster(&self, ordre: Ordre) {
        let presse = ordre.remplace();
        {
            let mut file = self.file();
            if file.coince && matches!(ordre, Ordre::Montrer { .. }) {
                drop(file);
                (self.dire)(EvenementOffice::Echec);
                return;
            }
            file.ordres.push_back(ordre);
        }
        if presse {
            self.garde.presser();
        }
        // SAFETY: notre poignée, vivante.
        let _ = unsafe { SetEvent(self.reveil.0) };
    }

    fn file(&self) -> MutexGuard<'_, File> {
        self.file.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Le prochain ordre, et s'il est déjà dépassé par un suivant.
    pub fn prendre(&self) -> Option<(Ordre, bool)> {
        let mut file = self.file();
        let ordre = file.ordres.pop_front()?;
        file.a_repondre = matches!(ordre, Ordre::Montrer { .. });
        let ordres = &file.ordres;
        let depasse = match &ordre {
            Ordre::Montrer { .. } => ordres.iter().any(Ordre::remplace),
            Ordre::Deplacer(_) => ordres
                .iter()
                .any(|o| o.remplace() || matches!(o, Ordre::Deplacer(_))),
            Ordre::Teindre(_) => ordres
                .iter()
                .any(|o| o.remplace() || matches!(o, Ordre::Teindre(_))),
            Ordre::Defiler(_) => ordres.iter().any(Ordre::remplace),
            Ordre::Retirer | Ordre::Liberer | Ordre::Finir => false,
        };
        Some((ordre, depasse))
    }

    fn presse(&self) -> bool {
        self.file().ordres.iter().any(Ordre::remplace)
    }

    /// Fait un appel au gestionnaire sous la garde ; `None` s'il a paniqué.
    pub fn appeler<T>(&self, appel: impl FnOnce() -> T) -> Option<T> {
        self.garde.commencer(self.presse());
        let rendu = catch_unwind(AssertUnwindSafe(appel));
        self.garde.terminer();
        self.file().coince = false;
        rendu.map_err(drop::<Box<dyn Any + Send>>).ok()
    }

    /// Vrai si le document en cours attend encore sa réponse.
    fn attend(&self) -> bool {
        self.file().a_repondre
    }

    /// Répond au document en cours ; faux s'il a déjà été abandonné.
    pub fn repondre(&self, evenement: EvenementOffice) -> bool {
        let attendait = std::mem::take(&mut self.file().a_repondre);
        if attendait {
            (self.dire)(evenement);
        }
        attendait
    }

    /// L'appel en cours ne rendra pas : son document échoue, et tous ceux qui attendent derrière lui.
    pub fn abandonner(&self) {
        let echecs = {
            let mut file = self.file();
            if !self.garde.est_abandonne() {
                return;
            }
            file.coince = true;
            let avant = file.ordres.len();
            file.ordres.retain(|o| !matches!(o, Ordre::Montrer { .. }));
            let en_cours = usize::from(std::mem::take(&mut file.a_repondre));
            en_cours + avant - file.ordres.len()
        };
        for _ in 0..echecs {
            (self.dire)(EvenementOffice::Echec);
        }
    }
}

/// Lance le fil ; `fin` est lâché quand il a fini.
pub(super) fn lancer(boite: Arc<Boite>, trouver: Trouver, fin: Sender<()>) -> io::Result<()> {
    thread::Builder::new()
        .name("recif-office".into())
        .spawn(move || {
            let _fin = fin;
            let garde = Arc::clone(&boite.garde);
            // SAFETY: sans pointeur.
            let fil = unsafe { GetCurrentThreadId() };
            // Sans elle, un gestionnaire coincé le reste : les documents suivants attendent.
            let a_abandonner = Arc::clone(&boite);
            let _ = garde.lancer(
                garde::debloquer,
                move || garde::annuler(fil),
                move || a_abandonner.abandonner(),
            );
            // SAFETY: équilibré par `CoUninitialize`, sur ce fil, plus rien de COM n'y vivant.
            let com =
                unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
            // SAFETY: sans pointeur ; refusé, la garde n'annulera rien.
            let _ = unsafe { CoEnableCallCancellation(None) };
            Fil {
                boite,
                trouver,
                monte: None,
            }
            .tourner();
            garde.finir();
            if com.is_ok() {
                // SAFETY: voir plus haut.
                unsafe { CoUninitialize() };
            }
        })
        .map(drop)
}

struct Fil {
    boite: Arc<Boite>,
    trouver: Trouver,
    monte: Option<Montage>,
}

impl Fil {
    fn tourner(mut self) {
        loop {
            while let Some((ordre, depasse)) = self.boite.prendre() {
                if matches!(ordre, Ordre::Finir) {
                    self.liberer();
                    return;
                }
                self.suivre(ordre, depasse);
            }
            attendre(&self.boite.reveil);
        }
    }

    fn suivre(&mut self, ordre: Ordre, depasse: bool) {
        match ordre {
            Ordre::Montrer { .. } if depasse => {
                self.boite.repondre(EvenementOffice::Echec);
            }
            _ if depasse => {}
            Ordre::Montrer {
                chemin,
                hwnd,
                rect,
                teintes,
            } => {
                self.retirer();
                let commande = Commande {
                    chemin: &chemin,
                    hwnd,
                    rect,
                    teintes,
                };
                if !self.boite.attend() {
                    return;
                }
                let suite = self.monter(&commande);
                if !self.boite.repondre(suite) {
                    // Trop tard : son échec est dit.
                    self.retirer();
                }
                if self.monte.is_none() {
                    serveurs::guetter_les_vides();
                }
            }
            Ordre::Deplacer(rect) => self.au_document(|monte| monte.deplacer(rect)),
            Ordre::Teindre(teintes) => self.au_document(|monte| monte.teindre(teintes)),
            Ordre::Defiler(defilement) => {
                if let Some(monte) = &self.monte {
                    molette::defiler(monte.hwnd, defilement);
                }
            }
            Ordre::Retirer => {
                self.retirer();
                (self.boite.dire)(EvenementOffice::Retire);
            }
            Ordre::Liberer | Ordre::Finir => {
                self.liberer();
                (self.boite.dire)(EvenementOffice::Libere);
            }
        }
    }

    /// Fait un appel au gestionnaire du document montré, s'il y en a un.
    fn au_document(&self, appel: impl FnOnce(&Montage)) {
        if let Some(monte) = &self.monte {
            let garde = &self.boite.garde;
            self.boite.appeler(|| {
                garde.servi_par(monte.hote.clone());
                appel(monte);
            });
        }
    }

    fn monter(&mut self, commande: &Commande) -> EvenementOffice {
        let extension = commande.chemin.extension().and_then(OsStr::to_str);
        let extension = extension.map(|e| format!(".{}", e.to_lowercase()));
        let Some(clsid) = extension.as_deref().and_then(self.trouver) else {
            return EvenementOffice::Aucun;
        };
        let (garde, dire) = (&self.boite.garde, &self.boite.dire);
        let monte = self
            .boite
            .appeler(|| Montage::nouveau(clsid, commande, garde, dire));
        match monte {
            Some(Ok(monte)) => {
                self.monte = Some(monte);
                EvenementOffice::Montre
            }
            _ => EvenementOffice::Echec,
        }
    }

    fn retirer(&mut self) {
        if let Some(monte) = self.monte.take() {
            let garde = &self.boite.garde;
            self.boite.appeler(|| {
                garde.servi_par(monte.hote.clone());
                drop(monte);
            });
        }
    }

    fn liberer(&mut self) {
        self.retirer();
        serveurs::congedier();
    }
}

/// Attend un ordre en servant les messages du fil : COM y passe, et les fenêtres d'un gestionnaire qui
/// vit dans Récif.
fn attendre(reveil: &Reveil) {
    let mut message = MSG::default();
    // SAFETY: poignée vivante ; message local.
    unsafe {
        MsgWaitForMultipleObjectsEx(
            Some(&[reveil.0]),
            INFINITE,
            QS_ALLINPUT,
            MWMO_INPUTAVAILABLE,
        );
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}
