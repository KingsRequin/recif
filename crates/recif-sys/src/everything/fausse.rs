//! Une fausse fenêtre d'Everything, pour les essais : une classe à nom unique, sur son propre fil,
//! jamais montrée, qui fait de chaque requête ce que l'essai décide. Le vrai Everything n'en sait rien.
//!
//! Une panique de `repondre`, ou un message que Récif ne doit jamais envoyer, arrête la fausse fenêtre
//! (son client la dit alors absente), puis fait échouer l'essai au lâcher de [`Fausse`].

use std::any::Any;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, MSG,
    PostMessageW, PostQuitMessage, RegisterClassExW, SMTO_NORMAL, SendMessageTimeoutW,
    UnregisterClassW, WM_APP, WM_COPYDATA, WM_DESTROY, WNDCLASSEXW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::HSTRING;

use super::message::{CHAMPS, DISQUE_INDEXE, INDEX_CHARGE, REQUETE, WM_IPC, copie};
use super::{Client, Delais};

/// Contre un blocage seulement : une machine chargée ne doit pas faire échouer un essai.
pub const GARDE_FOU: Duration = Duration::from_secs(30);

/// Un client de la fausse fenêtre `classe`, qui l'attend [`GARDE_FOU`].
pub fn client(classe: &str) -> io::Result<Client> {
    let mut client = Client::pour_la_classe(classe)?;
    client.delais = Delais {
        question: GARDE_FOU,
        envoi: GARDE_FOU,
        reponse: GARDE_FOU,
    };
    Ok(client)
}

/// Comme [`client`], mais une requête acceptée sans réponse rend aussitôt [`Erreur::Muet`](super::Erreur::Muet).
pub fn client_presse(classe: &str) -> io::Result<Client> {
    let mut client = client(classe)?;
    client.delais.reponse = Duration::ZERO;
    Ok(client)
}

/// Un résultat à mettre dans une réponse.
#[derive(Debug, Clone)]
pub struct Resultat {
    /// 1 : dossier ; 2 : racine de disque.
    pub drapeaux: u32,
    pub chemin: Vec<u16>,
    pub taille: i64,
    /// Un `FILETIME`.
    pub date: u64,
    pub attributs: u32,
}

/// Une réponse, telle qu'Everything l'écrit (`EVERYTHING_IPC_LIST2`).
pub fn composer(total: u32, resultats: &[Resultat]) -> Vec<u8> {
    let nombre = resultats.len() as u32;
    let mut fiches: Vec<u8> = Vec::new();
    let mut donnees: Vec<u8> = Vec::new();
    for resultat in resultats {
        let place = 20 + 8 * nombre + donnees.len() as u32;
        fiches.extend([resultat.drapeaux, place].map(u32::to_le_bytes).concat());
        donnees.extend((resultat.chemin.len() as u32).to_le_bytes());
        let texte = resultat.chemin.iter().chain(&[0]);
        donnees.extend(texte.flat_map(|unite| unite.to_le_bytes()));
        donnees.extend(resultat.taille.to_le_bytes());
        donnees.extend(resultat.date.to_le_bytes());
        donnees.extend(resultat.attributs.to_le_bytes());
    }
    let entete = [total, nombre, 0, CHAMPS, 1].map(u32::to_le_bytes).concat();
    [entete, fiches, donnees].concat()
}

/// Une requête reçue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Demande {
    pub numero: u32,
    pub options: u32,
    pub limite: u32,
    pub champs: u32,
    pub tri: u32,
    pub texte: String,
    /// La fenêtre où répondre.
    fenetre: u32,
}

/// Une réponse à envoyer : son numéro, puis ses octets.
pub type Envoi = (usize, Vec<u8>);

/// Ce que la fausse fenêtre fait d'une requête.
#[derive(Debug, Default)]
pub struct Suite {
    /// Envoyées avant de rendre la main à qui demande.
    pub pendant: Vec<Envoi>,
    /// Refusée, elle n'a pas de réponse, sauf au feu vert : sans lui, le client lirait la première arrivée, de
    /// la réponse ou du refus.
    pub refuse: bool,
    /// Envoyées une fois la main rendue, et le feu vert reçu s'il y en a un.
    pub apres: Vec<Envoi>,
    pub feu_vert: Option<mpsc::Receiver<()>>,
    /// Prévenu quand les envois d'`apres` sont finis : Everything est libre.
    pub libre: Option<mpsc::Sender<()>>,
    /// La fenêtre se détruit ensuite.
    pub disparait: bool,
}

/// Comment répond une fausse fenêtre.
pub struct Reglages {
    pub charge: bool,
    /// Les disques de son index.
    pub disques: &'static str,
    pub repondre: Box<dyn FnMut(&Demande) -> Suite + Send>,
}

pub struct Fausse {
    classe: String,
    fenetre: isize,
    fil: Option<JoinHandle<()>>,
}

const SUITE: u32 = WM_APP;
const ARRET: u32 = WM_APP + 1;

thread_local! {
    static REGLAGES: RefCell<Option<Reglages>> = const { RefCell::new(None) };
    /// Ce qui reste à envoyer, à la fenêtre donnée.
    static RESTE: RefCell<VecDeque<(u32, Suite)>> = const { RefCell::new(VecDeque::new()) };
    /// La panique qui a arrêté la fenêtre.
    static FAUTE: RefCell<Option<Box<dyn Any + Send>>> = const { RefCell::new(None) };
}

/// Une classe à nom unique, dont aucune fenêtre n'existe encore.
pub fn nouvelle_classe() -> String {
    static NUMERO: AtomicU32 = AtomicU32::new(0);
    let numero = NUMERO.fetch_add(1, Ordering::Relaxed);
    format!("Recif.FauxEverything.{}.{numero}", std::process::id())
}

impl Fausse {
    pub fn new(reglages: Reglages) -> Self {
        Self::sous_la_classe(nouvelle_classe(), reglages)
    }

    /// Celle que trouveront les clients de `classe`, absente jusque-là : Everything se lance.
    pub fn sous_la_classe(classe: String, reglages: Reglages) -> Self {
        let nom = HSTRING::from(&classe);
        let (envoi, reception) = mpsc::channel();
        let fil = thread::spawn(move || {
            REGLAGES.set(Some(reglages));
            let _ = envoi.send(creer(&nom).0 as isize);
            let mut message = MSG::default();
            // SAFETY: pompe ordinaire de ce fil ; puis sa classe, dont la fenêtre est détruite.
            unsafe {
                while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                    DispatchMessageW(&message);
                }
                let _ = UnregisterClassW(&nom, None);
            }
            if let Some(faute) = FAUTE.take() {
                resume_unwind(faute);
            }
        });
        Self {
            classe,
            fenetre: reception.recv().expect("la fausse fenêtre"),
            fil: Some(fil),
        }
    }

    pub fn classe(&self) -> &str {
        &self.classe
    }
}

impl Drop for Fausse {
    fn drop(&mut self) {
        let fenetre = HWND(self.fenetre as *mut c_void);
        // SAFETY: message sans pointeur ; la fenêtre a pu déjà disparaître, et son fil avec elle.
        let _ = unsafe { PostMessageW(Some(fenetre), ARRET, WPARAM(0), LPARAM(0)) };
        if let Some(fil) = self.fil.take()
            && let Err(faute) = fil.join()
            && !thread::panicking()
        {
            resume_unwind(faute);
        }
    }
}

fn creer(classe: &HSTRING) -> HWND {
    // SAFETY: structure complète, chaînes vivantes pendant les appels. De premier niveau, pour que
    // `FindWindowW` la trouve ; jamais montrée.
    unsafe {
        let module = GetModuleHandleW(None).expect("module");
        let inscription = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(procedure),
            hInstance: module.into(),
            lpszClassName: windows::core::PCWSTR(classe.as_ptr()),
            ..Default::default()
        };
        assert_ne!(RegisterClassExW(&inscription), 0, "classe {classe}");
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            classe,
            &HSTRING::new(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(module.into()),
            None,
        )
        .expect("fausse fenêtre")
    }
}

/// Lit une requête comme Everything.
fn lire(octets: &[u8]) -> Demande {
    let nombre =
        |rang: usize| u32::from_le_bytes(octets[4 * rang..4 * rang + 4].try_into().unwrap());
    let unites: Vec<u16> = octets[28..]
        .as_chunks()
        .0
        .iter()
        .map(|&unite| u16::from_le_bytes(unite))
        .collect();
    let (zero, texte) = unites.split_last().expect("un texte et son zéro");
    assert_eq!(*zero, 0);
    assert_eq!(nombre(3), 0, "depuis le premier résultat");
    Demande {
        fenetre: nombre(0),
        numero: nombre(1),
        options: nombre(2),
        limite: nombre(4),
        champs: nombre(5),
        tri: nombre(6),
        texte: String::from_utf16(texte).unwrap(),
    }
}

fn envoyer(fenetre: u32, envois: &[Envoi]) {
    for (numero, octets) in envois {
        let copie = copie(*numero, octets);
        // SAFETY: la structure et ses octets vivent pendant l'envoi, que le délai borne.
        unsafe {
            SendMessageTimeoutW(
                HWND(fenetre as usize as *mut c_void),
                WM_COPYDATA,
                WPARAM(0),
                LPARAM(&raw const copie as isize),
                // Même à un fil qui ne sert plus ses messages : l'essai verrait l'attente entière.
                SMTO_NORMAL,
                2 * GARDE_FOU.as_millis() as u32,
                None,
            );
        }
    }
}

/// [`traiter`], dont une panique ne peut pas sortir vers Windows : elle arrêterait tout le processus.
unsafe extern "system" fn procedure(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: les arguments reçus de Windows, tels quels.
    let traite = catch_unwind(AssertUnwindSafe(|| unsafe {
        traiter(hwnd, msg, wparam, lparam)
    }));
    traite.unwrap_or_else(|faute| {
        FAUTE.set(Some(faute));
        // SAFETY: notre fenêtre, sur son fil.
        let _ = unsafe { DestroyWindow(hwnd) };
        LRESULT(0)
    })
}

/// # Safety
/// Les arguments d'un message que Windows remet à notre fenêtre.
unsafe fn traiter(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let regle = |lire: &dyn Fn(&mut Reglages) -> bool| {
        REGLAGES.with_borrow_mut(|r| LRESULT(r.as_mut().is_some_and(lire).into()))
    };
    match msg {
        WM_IPC => match wparam.0 {
            INDEX_CHARGE => regle(&|r| r.charge),
            DISQUE_INDEXE => regle(&|r| {
                let lettre = char::from(b'A' + lparam.0 as u8);
                r.disques.contains(lettre)
            }),
            autre => panic!("message {autre} : Récif ne doit jamais l'envoyer"),
        },
        WM_COPYDATA => {
            // SAFETY: Windows recopie la structure et ses octets pour la durée du message.
            let octets = unsafe {
                let copie = &*(lparam.0 as *const COPYDATASTRUCT);
                assert_eq!(copie.dwData, REQUETE);
                std::slice::from_raw_parts(copie.lpData as *const u8, copie.cbData as usize)
            };
            let demande = lire(octets);
            let suite = REGLAGES.with_borrow_mut(|r| (r.as_mut().unwrap().repondre)(&demande));
            assert!(
                !suite.refuse || suite.apres.is_empty() || suite.feu_vert.is_some(),
                "une requête refusée, et une réponse qui court contre son refus"
            );
            envoyer(demande.fenetre, &suite.pendant);
            let accepte = !suite.refuse;
            RESTE.with_borrow_mut(|reste| reste.push_back((demande.fenetre, suite)));
            // SAFETY: message à notre fenêtre, sans pointeur.
            let _ = unsafe { PostMessageW(Some(hwnd), SUITE, WPARAM(0), LPARAM(0)) };
            LRESULT(accepte.into())
        }
        SUITE => {
            if let Some((fenetre, suite)) = RESTE.with_borrow_mut(VecDeque::pop_front) {
                if let Some(feu_vert) = &suite.feu_vert {
                    let _ = feu_vert.recv();
                }
                envoyer(fenetre, &suite.apres);
                if let Some(libre) = &suite.libre {
                    let _ = libre.send(());
                }
                if suite.disparait {
                    // SAFETY: notre fenêtre, sur son fil.
                    let _ = unsafe { DestroyWindow(hwnd) };
                }
            }
            LRESULT(0)
        }
        ARRET => {
            // SAFETY: notre fenêtre, sur son fil.
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            // SAFETY: arrête la pompe de ce fil.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        // SAFETY: procédure par défaut, arguments reçus de Windows.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
