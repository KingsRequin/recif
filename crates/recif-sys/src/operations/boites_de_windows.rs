//! Les fenêtres que Windows ouvre pendant une vraie opération, avec les drapeaux de Récif.
//!
//! Cet essai ouvre de vraies boîtes de Windows, au premier plan, puis les ferme : il ne se lance
//! qu'à la main, quand l'écran est libre. Un bureau à part (`SetThreadDesktop`) n'y change rien :
//! il ne vaut que pour le fil qui l'appelle, et Windows ouvre ses boîtes depuis un autre.
//! Un processus entier lancé sur un bureau à part (`STARTUPINFO::lpDesktop`), lui, n'y montre rien (R945).

use std::fs::{self, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::mpsc::{self, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, EnumWindows, GA_ROOTOWNER, GetAncestor,
    GetClassNameW, GetWindowThreadProcessId, IsWindowVisible, MSG, PM_REMOVE, PeekMessageW,
    PostMessageW, WM_CLOSE, WS_EX_NOACTIVATE, WS_OVERLAPPED,
};
use windows_core::{BOOL, w};

use super::reglages_d_essai::{Conflit, Reglages, pendant as pendant_les_reglages};
use super::{Annulation, Avancee, Bilan, Demande, Options, lancer};
use crate::essais::nom_long;

const GARDE_FOU: Duration = Duration::from_secs(30);
/// La fenêtre de progression de Windows.
const PROGRESSION: &str = "OperationStatusWindow";

/// Les fenêtres visibles de ce processus.
pub(super) fn fenetres() -> Vec<HWND> {
    extern "system" fn noter(fenetre: HWND, liste: LPARAM) -> BOOL {
        // SAFETY: `liste` est le vecteur de `fenetres`, vivant pendant l'énumération.
        let liste = unsafe { &mut *(liste.0 as *mut Vec<HWND>) };
        let mut processus = 0;
        // SAFETY: simples lectures ; une fenêtre fermée entre-temps se dit invisible.
        let visible = unsafe {
            GetWindowThreadProcessId(fenetre, Some(&mut processus));
            IsWindowVisible(fenetre).as_bool()
        };
        if visible && processus == std::process::id() {
            liste.push(fenetre);
        }
        true.into()
    }
    let mut liste: Vec<HWND> = Vec::new();
    // SAFETY: `noter` ne garde pas le pointeur.
    unsafe { EnumWindows(Some(noter), LPARAM(&raw mut liste as isize)) }.unwrap();
    liste
}

fn classe(fenetre: HWND) -> String {
    let mut tampon = [0u16; 128];
    // SAFETY: le tampon est à nous ; une fenêtre fermée rend 0.
    let n = unsafe { GetClassNameW(fenetre, &mut tampon) };
    String::from_utf16_lossy(&tampon[..n as usize])
}

/// Mène `demande` comme Récif, au nom de `proprietaire`. Ferme chaque question de Windows, et rend
/// les classes de celles qui sont liées à `proprietaire`. La fenêtre de progression ne doit
/// jamais se montrer.
fn mener(demande: Demande, racine: &Path, proprietaire: HWND) -> Vec<String> {
    mener_en_faisant(demande, racine, proprietaire, || {}).0
}

/// [`mener`], avec `pendant` à chaque nouvelle de l'opération, sur son fil ; rend aussi son bilan.
fn mener_en_faisant(
    demande: Demande,
    racine: &Path,
    proprietaire: HWND,
    pendant: impl Fn() + Send + 'static,
) -> (Vec<String>, Bilan) {
    let (envoi, reception) = mpsc::channel();
    let options = Options {
        racine: Some(racine.to_owned()),
        proprietaire: Some(proprietaire.0 as isize),
        ..Options::default()
    };
    let rappel = Box::new(move |avancee| {
        pendant();
        let _ = envoi.send(avancee);
    });
    let reglages = Reglages {
        conflit: Conflit::Demander,
        ..Reglages::default()
    };
    pendant_les_reglages(reglages, || {
        lancer(demande, options, Annulation::new(), rappel).unwrap();
    });
    let limite = Instant::now() + GARDE_FOU;
    let mut questions = Vec::new();
    loop {
        assert!(Instant::now() < limite, "bloquée ({questions:?})");
        let mut message = MSG::default();
        // SAFETY: la file de ce fil ; le message est à nous.
        unsafe {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
        }
        match reception.try_recv() {
            Ok(Avancee::Fin(bilan)) => return (questions, *bilan),
            Err(TryRecvError::Disconnected) => panic!("fil mort sans fin"),
            Ok(Avancee::Progression { .. }) | Err(TryRecvError::Empty) => {}
        }
        for fenetre in fenetres() {
            let classe = classe(fenetre);
            assert_ne!(classe, PROGRESSION);
            // SAFETY: une lecture, puis un message posté sans pointeur.
            unsafe {
                if GetAncestor(fenetre, GA_ROOTOWNER) == proprietaire {
                    let _ = PostMessageW(Some(fenetre), WM_CLOSE, WPARAM(0), LPARAM(0));
                    questions.push(classe);
                }
            }
        }
        thread::sleep(Duration::from_millis(2));
    }
}

/// Une fenêtre cachée de ce fil, qui porte les questions de Windows.
fn proprietaire() -> HWND {
    // SAFETY: classe de Windows, sur ce fil, qui pompe ses messages dans `mener`.
    unsafe {
        CreateWindowExW(
            WS_EX_NOACTIVATE,
            w!("STATIC"),
            w!("Récif (essai)"),
            WS_OVERLAPPED,
            0,
            0,
            300,
            200,
            None,
            None,
            None,
            None,
        )
    }
    .unwrap()
}

/// Un autre programme crée « d - Copie » alors que Récif a déjà choisi ce nom (R937). Sans le contrôle de
/// Récif, Windows y fond le dossier sans rien demander.
#[test]
#[ignore = "peut ouvrir de vraies boîtes de Windows au premier plan : à la main seulement"]
fn un_dossier_apparu_sous_le_nom_d_une_copie() {
    let dossier = tempfile::Builder::new()
        .prefix("recif-boites-")
        .tempdir()
        .unwrap();
    let racine = nom_long(dossier.path());
    let (x, d) = ("x.txt", "d");
    fs::create_dir(racine.join(d)).unwrap();
    fs::write(racine.join(x), "x").unwrap();
    fs::write(racine.join(d).join("dedans.txt"), "d").unwrap();
    let venu = racine.join("d - Copie");
    let demande = Demande::Copier {
        sources: vec![racine.join(x), racine.join(d)],
        dossier: racine.clone(),
    };
    let creer = venu.clone();
    let fenetre = proprietaire();
    let (questions, bilan) = mener_en_faisant(demande, &racine, fenetre, move || {
        let _ = fs::create_dir(&creer);
    });
    // SAFETY: la fenêtre de ce fil.
    let _ = unsafe { DestroyWindow(fenetre) };
    let fondus = fs::read_dir(&venu).unwrap().count();
    println!("questions : {questions:?}, éléments fondus : {fondus}, {bilan:?}");
    assert_eq!((questions.len(), fondus), (0, 0));
}

#[test]
#[ignore = "ouvre de vraies boîtes de Windows au premier plan : à la main seulement"]
fn les_questions_se_montrent_et_jamais_la_progression() {
    let dossier = tempfile::Builder::new()
        .prefix("recif-boites-")
        .tempdir()
        .unwrap();
    let racine = nom_long(dossier.path());
    let (a, b) = (racine.join("a"), racine.join("b"));
    fs::create_dir_all(a.join("gros")).unwrap();
    fs::create_dir(&b).unwrap();
    for i in 0..2000 {
        fs::write(a.join(format!(r"gros\{i}.txt")), "x".repeat(50_000)).unwrap();
    }
    fs::write(a.join("pris.txt"), "neuf").unwrap();
    fs::write(b.join("pris.txt"), "ancien").unwrap();
    fs::write(a.join("tenu.txt"), "tenu").unwrap();
    let fenetre = proprietaire();
    let copier = |nom: &str| Demande::Copier {
        sources: vec![a.join(nom)],
        dossier: b.clone(),
    };

    // Une longue copie : aucune fenêtre.
    assert_eq!(
        mener(copier("gros"), &racine, fenetre),
        Vec::<String>::new()
    );
    assert_eq!(fs::read_dir(b.join("gros")).unwrap().count(), 2000);
    // Un nom déjà pris : la question se montre, et rien n'est écrasé sans réponse.
    assert!(!mener(copier("pris.txt"), &racine, fenetre).is_empty());
    assert_eq!(fs::read_to_string(b.join("pris.txt")).unwrap(), "ancien");
    // Un fichier tenu par un autre programme : l'erreur se montre.
    let verrou = OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(a.join("tenu.txt"))
        .unwrap();
    assert!(!mener(copier("tenu.txt"), &racine, fenetre).is_empty());
    drop(verrou);
    // SAFETY: la fenêtre de ce fil.
    let _ = unsafe { DestroyWindow(fenetre) };
}
