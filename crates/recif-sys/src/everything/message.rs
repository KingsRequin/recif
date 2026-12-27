//! Les messages d'Everything 1.4 (`everything_ipc.h` de son SDK) : ceux que Récif envoie, et la fenêtre
//! qui reçoit ses réponses.
//!
//! Seuls figurent ici les ordres qui lisent. D'autres nombres du même message ferment Everything,
//! refont son index ou effacent son historique : aucun nombre de plus sans relire l'en-tête.

use std::ffi::c_void;
use std::io;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use windows::Win32::Foundation::{ERROR_CLASS_ALREADY_EXISTS, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetMessageW,
    GetWindowLongPtrW, HWND_MESSAGE, MSG, PostMessageW, PostQuitMessage, RegisterClassExW,
    SetWindowLongPtrW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_COPYDATA, WM_DESTROY, WM_USER,
    WNDCLASSEXW,
};
use windows::core::{PCWSTR, w};

use super::TriIpc;
use crate::erreurs::erreur_io;

/// La classe de la fenêtre d'Everything qui reçoit ses messages (`EVERYTHING_IPC_WNDCLASS`).
pub(super) const CLASSE: &str = "EVERYTHING_TASKBAR_NOTIFICATION";
/// `EVERYTHING_WM_IPC`, et ce que Récif lui demande.
pub(super) const WM_IPC: u32 = WM_USER;
/// `EVERYTHING_IPC_IS_NTFS_DRIVE_INDEXED`, le rang du disque en `lParam` (A: = 0).
pub(super) const DISQUE_INDEXE: usize = 400;
/// `EVERYTHING_IPC_IS_DB_LOADED`.
pub(super) const INDEX_CHARGE: usize = 401;
/// `EVERYTHING_IPC_COPYDATA_QUERY2W`, le `dwData` d'une requête.
pub(super) const REQUETE: usize = 18;
/// Le chemin entier, la taille, la date de modification et les attributs
/// (`EVERYTHING_IPC_QUERY2_REQUEST_*`) : la réponse les donne dans cet ordre.
pub(super) const CHAMPS: u32 = 0x4 | 0x10 | 0x40 | 0x100;

/// Une requête (`EVERYTHING_IPC_QUERY2`), dont la réponse ira à `fenetre` sous le numéro `numero`.
pub(super) fn composer_requete(
    fenetre: HWND,
    numero: u32,
    requete: &str,
    tri: TriIpc,
    limite: u32,
) -> Vec<u8> {
    // Une poignée de fenêtre tient sur 32 bits, même en 64 bits.
    let fenetre = fenetre.0 as usize as u32;
    // Ni casse, ni mot entier, ni accents : aucune option de recherche ; depuis le premier résultat.
    let entete = [fenetre, numero, 0, 0, limite, CHAMPS, tri as u32];
    let texte = requete.encode_utf16().chain([0]);
    let entete = entete.into_iter().flat_map(u32::to_le_bytes);
    entete.chain(texte.flat_map(u16::to_le_bytes)).collect()
}

/// La réponse attendue, et celle qui est arrivée : entre le fil de la [`Boite`] et celui qui cherche.
#[derive(Default)]
struct Courrier {
    etat: Mutex<Etat>,
    arrivee: Condvar,
}

#[derive(Default)]
struct Etat {
    attendu: Option<u32>,
    recu: Option<Vec<u8>>,
}

impl Courrier {
    fn etat(&self) -> MutexGuard<'_, Etat> {
        self.etat.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// La fenêtre de messages seuls où arrivent les réponses, et le fil qui la sert, endormi le reste du temps.
pub(super) struct Boite {
    fenetre: isize,
    courrier: Arc<Courrier>,
    fil: Option<JoinHandle<()>>,
}

/// L'attente d'une réponse : à son lâcher, plus aucune n'est gardée.
pub(super) struct Attente<'a>(&'a Courrier);

impl Boite {
    pub(super) fn new() -> io::Result<Self> {
        let courrier = Arc::<Courrier>::default();
        let (envoi, reception) = mpsc::channel();
        let sien = Arc::clone(&courrier);
        let fil = thread::Builder::new()
            .name("recif-everything".into())
            .spawn(move || servir(&sien, &envoi))?;
        let fenetre = reception
            .recv()
            .unwrap_or_else(|_| Err(io::Error::other("le fil d'Everything s'est arrêté")))?;
        Ok(Self {
            fenetre,
            courrier,
            fil: Some(fil),
        })
    }

    pub(super) fn fenetre(&self) -> HWND {
        HWND(self.fenetre as *mut c_void)
    }

    /// À poser avant l'envoi de la requête `numero` : la réponse peut arriver pendant.
    pub(super) fn attendre(&self, numero: u32) -> Attente<'_> {
        *self.courrier.etat() = Etat {
            attendu: Some(numero),
            recu: None,
        };
        Attente(&self.courrier)
    }
}

impl Attente<'_> {
    /// La réponse, attendue `delai` au plus.
    pub(super) fn prendre(&self, delai: Duration) -> Option<Vec<u8>> {
        let attente = |etat: &mut Etat| etat.recu.is_none();
        let etat = self
            .0
            .arrivee
            .wait_timeout_while(self.0.etat(), delai, attente);
        etat.unwrap_or_else(PoisonError::into_inner).0.recu.take()
    }
}

impl Drop for Attente<'_> {
    fn drop(&mut self) {
        *self.0.etat() = Etat::default();
    }
}

impl Drop for Boite {
    fn drop(&mut self) {
        // SAFETY: message posté à notre fenêtre, sans pointeur.
        let poste = unsafe { PostMessageW(Some(self.fenetre()), ARRET, WPARAM(0), LPARAM(0)) };
        // Sans `ARRET`, le fil ne finirait pas : il est laissé à lui-même plutôt qu'attendu sans fin.
        if let Some(fil) = self.fil.take()
            && poste.is_ok()
        {
            let _ = fil.join();
        }
    }
}

/// Le message qui arrête le fil d'une [`Boite`].
const ARRET: u32 = WM_APP;

/// Le fil d'une [`Boite`] : sa fenêtre, annoncée par `pret`, puis ses messages jusqu'à [`ARRET`].
fn servir(courrier: &Courrier, pret: &mpsc::Sender<io::Result<isize>>) {
    let fenetre = match creer_fenetre() {
        Ok(fenetre) => fenetre,
        Err(e) => {
            let _ = pret.send(Err(e));
            return;
        }
    };
    // SAFETY: notre fenêtre, sur son fil. Elle est détruite avant la fin de la pompe, que `courrier`
    // couvre.
    unsafe { SetWindowLongPtrW(fenetre, GWLP_USERDATA, &raw const *courrier as isize) };
    let _ = pret.send(Ok(fenetre.0 as isize));
    let mut message = MSG::default();
    // SAFETY: pompe ordinaire des messages de ce fil, structure locale. Elle finit par `WM_QUIT`, posté
    // à la destruction de la fenêtre.
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            DispatchMessageW(&message);
        }
    }
}

const CLASSE_DE_LA_BOITE: PCWSTR = w!("Recif.Everything");

fn creer_fenetre() -> io::Result<HWND> {
    // SAFETY: le module de l'exe, qui vit autant que le processus.
    let module = unsafe { GetModuleHandleW(None) }.map_err(erreur_io)?;
    let classe = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(procedure),
        hInstance: module.into(),
        lpszClassName: CLASSE_DE_LA_BOITE,
        ..Default::default()
    };
    // SAFETY: structure complète ; le nom est une chaîne statique.
    if unsafe { RegisterClassExW(&classe) } == 0 {
        let erreur = windows::core::Error::from_thread();
        // Inscrite par un client d'avant, avec la même procédure.
        if erreur.code() != ERROR_CLASS_ALREADY_EXISTS.to_hresult() {
            return Err(erreur_io(erreur));
        }
    }
    // SAFETY: classe inscrite pour ce module ; une fenêtre de messages seuls ne se montre jamais.
    unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASSE_DE_LA_BOITE,
            w!("Récif — Everything"),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(module.into()),
            None,
        )
    }
    .map_err(erreur_io)
}

unsafe extern "system" fn procedure(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_COPYDATA {
        // SAFETY: posé par [`servir`], 0 avant ; le courrier vit autant que la fenêtre.
        let courrier =
            unsafe { (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Courrier).as_ref() };
        // SAFETY: Windows recopie la structure et ses données dans notre mémoire pour la durée du
        // message, même venu d'un autre programme.
        let copie = unsafe { (lparam.0 as *const COPYDATASTRUCT).as_ref() };
        let (Some(courrier), Some(copie)) = (courrier, copie) else {
            return LRESULT(0);
        };
        let mut etat = courrier.etat();
        if etat
            .attendu
            .is_none_or(|numero| numero as usize != copie.dwData)
        {
            // Une réponse périmée ou abandonnée, ou d'un autre programme.
            return LRESULT(0);
        }
        let octets = if copie.lpData.is_null() {
            Vec::new()
        } else {
            // SAFETY: `cbData` octets, recopiés par Windows (ci-dessus).
            unsafe { std::slice::from_raw_parts(copie.lpData as *const u8, copie.cbData as usize) }
                .to_vec()
        };
        *etat = Etat {
            attendu: None,
            recu: Some(octets),
        };
        courrier.arrivee.notify_all();
        return LRESULT(1);
    }
    if msg == ARRET {
        // SAFETY: notre fenêtre, sur son fil.
        let _ = unsafe { DestroyWindow(hwnd) };
        return LRESULT(0);
    }
    if msg == WM_DESTROY {
        // SAFETY: arrête la pompe de ce fil.
        unsafe { PostQuitMessage(0) };
        return LRESULT(0);
    }
    // SAFETY: procédure par défaut, arguments reçus de Windows.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// La structure d'un envoi de `octets`, qui doivent lui survivre.
pub(super) fn copie(genre: usize, octets: &[u8]) -> COPYDATASTRUCT {
    COPYDATASTRUCT {
        dwData: genre,
        cbData: octets.len() as u32,
        lpData: octets.as_ptr() as *mut c_void,
    }
}
