//! « Afficher dans le dossier » : `SHOpenFolderAndSelectItems` ouvre le dossier par nos clés, puis cherche sa fenêtre
//! parmi celles du shell (`IShellWindows`) pour y choisir l'élément. La porte s'y inscrit un court instant, une fois le
//! dossier montré, et passe le nom à Récif. Elle, et non Récif : occupé, en panique ou arrêté, il figerait l'appli qui
//! demande. Tout se retire à la fin du fil, même en panique ; la porte finit ensuite.

use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoDisconnectObject, IDispatch};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::System::Variant::{InitVariantFromBuffer, VARIANT};
use windows::Win32::UI::Shell::{
    ILGetSize, IShellWindows, IWebBrowserApp, SWC_BROWSER, ShellWindows,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, MSG, MWMO_INPUTAVAILABLE,
    MsgWaitForMultipleObjectsEx, PM_REMOVE, PeekMessageW, QS_ALLINPUT, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::w;

use super::shell::{Com, Objet};
use super::vue::Vue;

/// Combien de temps le choix est attendu. Pendant ce temps, une autre appli qui montre un élément du même dossier passe
/// par cette inscription, sans rouvrir le dossier : court.
pub const DUREE: Duration = Duration::from_secs(5);
/// Le temps, une fois le choix reçu, de répondre à l'appelant, qui peut avoir plusieurs éléments à choisir.
const FIN_DE_L_APPEL: Duration = Duration::from_millis(100);

/// Les fenêtres du shell, partagées avec l'Explorateur.
pub trait Inscription {
    /// Inscrit `vue` comme une fenêtre, `fenetre` de ce fil, qui montre `lieu`. Rien ne reste d'un échec.
    fn inscrire(&self, vue: &IDispatch, fenetre: HWND, lieu: &Objet) -> io::Result<i32>;
    fn retirer(&self, numero: i32);
}

/// La vraie. Un essai n'y touche pas.
pub struct FenetresDuShell(IShellWindows);

impl FenetresDuShell {
    pub fn ouvrir() -> io::Result<Self> {
        super::garde_du_shell();
        // SAFETY: COM est ouvert sur ce fil.
        Ok(Self(unsafe {
            CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)
        }?))
    }
}

impl Inscription for FenetresDuShell {
    fn inscrire(&self, vue: &IDispatch, fenetre: HWND, lieu: &Objet) -> io::Result<i32> {
        let lieu = variante(lieu)?;
        let vide = VARIANT::default();
        // `RegisterPending` prend le lieu, `Register` l'objet : le même fil en fait une seule inscription. La
        // documentation veut un `VT_VARIANT | VT_BYREF` ; Windows prend les octets de la liste.
        // SAFETY: variantes et objet vivants pendant les appels ; la fenêtre est de ce fil.
        unsafe {
            let fil = GetCurrentThreadId() as i32;
            let attendue = (self.0).RegisterPending(fil, &lieu, &vide, SWC_BROWSER)?;
            let inscrite = (self.0).Register(vue, fenetre.0 as isize as i32, SWC_BROWSER);
            if inscrite.as_ref().ok() != Some(&attendue) {
                self.retirer(attendue);
            }
            let inscrite = inscrite?;
            if let Err(erreur) = (self.0).OnNavigate(inscrite, &lieu) {
                self.retirer(inscrite);
                return Err(erreur.into());
            }
            Ok(inscrite)
        }
    }

    fn retirer(&self, numero: i32) {
        // SAFETY: un numéro qui n'est plus inscrit ne retire rien.
        let _ = unsafe { self.0.Revoke(numero) };
    }
}

fn variante(lieu: &Objet) -> io::Result<VARIANT> {
    // SAFETY: liste vivante, lue sur sa longueur.
    Ok(unsafe { InitVariantFromBuffer(lieu.liste().cast(), ILGetSize(Some(lieu.liste()))) }?)
}

struct Fenetre(HWND);

impl Fenetre {
    /// Jamais montrée, sans taille, hors de la barre des tâches.
    fn cachee() -> io::Result<Self> {
        let style = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        // SAFETY: classe de Windows ; aucune fenêtre mère, aucun menu.
        let fenetre = unsafe {
            CreateWindowExW(
                style,
                w!("STATIC"),
                None,
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )
        }?;
        Ok(Self(fenetre))
    }
}

impl Drop for Fenetre {
    fn drop(&mut self) {
        // SAFETY: créée par ce fil, détruite une fois.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

/// Une inscription et son objet, retirés ensemble.
struct Inscrite<'a> {
    inscription: &'a dyn Inscription,
    numero: Option<i32>,
    vue: IDispatch,
}

impl Inscrite<'_> {
    /// Plus personne ne la trouve ; qui la tient peut finir son appel.
    fn retirer(&mut self) {
        if let Some(numero) = self.numero.take() {
            self.inscription.retirer(numero);
        }
    }
}

impl Drop for Inscrite<'_> {
    fn drop(&mut self) {
        self.retirer();
        // Qui la tient encore reçoit une erreur aussitôt, au lieu d'attendre une porte partie.
        // SAFETY: objet vivant, de ce fil.
        let _ = unsafe { CoDisconnectObject(&self.vue, None) };
    }
}

/// Le nom de l'élément qu'une autre appli choisit dans `dossier` avant `duree`, vide s'il est illisible. Sur un fil neuf.
pub fn attendre<I: Inscription>(
    ouvrir: impl FnOnce() -> io::Result<I>,
    dossier: &Path,
    duree: Duration,
) -> io::Result<Option<OsString>> {
    let _com = Com::pour_ce_fil()?;
    let lieu = Objet::nomme(dossier.as_os_str())?;
    let fenetre = Fenetre::cachee()?;
    let inscription = ouvrir()?;
    let (choisis, recus) = channel();
    let vue: IWebBrowserApp = Vue {
        fenetre: fenetre.0,
        choisis,
    }
    .into();
    let vue: IDispatch = vue.into();
    let mut inscrite = Inscrite {
        numero: Some(inscription.inscrire(&vue, fenetre.0, &lieu)?),
        inscription: &inscription,
        vue,
    };
    let recu = servir(duree, Some(&recus));
    inscrite.retirer();
    if recu.is_some() {
        servir(FIN_DE_L_APPEL, None);
    }
    // Avant de lire le nom : le shell peut y mettre du temps, et ce fil ne sert plus personne.
    drop(inscrite);
    Ok(recu.map(|element| {
        let element = lieu.element(&element);
        element.and_then(|e| e.nom_seul()).unwrap_or_default()
    }))
}

/// Sert les appels des autres applis pendant `duree`, ou jusqu'au premier élément reçu.
fn servir(duree: Duration, recus: Option<&Receiver<Vec<u8>>>) -> Option<Vec<u8>> {
    let fin = Instant::now() + duree;
    loop {
        let mut message = MSG::default();
        // SAFETY: messages de ce fil, structure locale. COM y livre ses appels.
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            // SAFETY: le message lu à l'instant.
            unsafe { DispatchMessageW(&message) };
        }
        if let Some(recu) = recus.and_then(|recus| recus.try_recv().ok()) {
            return Some(recu);
        }
        let reste = fin.saturating_duration_since(Instant::now());
        if reste.is_zero() {
            return None;
        }
        let ms = reste.as_millis() as u32 + 1;
        // SAFETY: aucune poignée attendue, seulement les messages.
        unsafe { MsgWaitForMultipleObjectsEx(None, ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
    }
}

#[cfg(test)]
mod tests;
