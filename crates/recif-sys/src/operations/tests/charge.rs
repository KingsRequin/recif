//! Essai de charge, à la main : des opérations sur des dossiers menées en même temps, dans un
//! processus à part que le plantage de l'extension de copie de WinSCP peut emporter (R934).
//!
//! Un nom à la fois, environ trois minutes chacun (`charge_` seul lancerait les trois ensemble) :
//! `cargo test -p recif-sys -j 1 --lib -- --ignored --nocapture charge_comme_recif`, puis `charge_melee` ;
//! `charge_avec` fait tomber des processus d'essai.
//!
//! Le processus d'essai n'appelle pas Windows Error Reporting (`SEM_NOGPFAULTERRORBOX`) : aucune photo
//! mémoire n'est écrite, et aucune n'en chasse une autre du dossier de l'utilisateur. Il guette la boîte
//! d'erreur de l'extension et finit aussitôt. Rien n'y passe par la corbeille.

use std::process::{Command, Stdio};
use std::sync::{Barrier, Mutex};
use std::thread;

use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::Diagnostics::Debug::{
    EXCEPTION_POINTERS, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode,
    SetUnhandledExceptionFilter,
};
use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    GetModuleFileNameW, GetModuleHandleExW, GetModuleHandleW,
};
use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
use windows_core::{PCWSTR, w};

use super::super::boites_de_windows::fenetres;
use super::*;

/// Le régime demandé au processus d'essai.
const REGIME: &str = "RECIF_ESSAI_CHARGE";
/// Toutes les opérations avec les extensions, en même temps : Récif avant R934.
const AVANT: &str = "avant";
/// Toutes comme celles de Récif : sans les extensions, en même temps.
const RECIF: &str = "recif";
/// Une opération sur deux avec les extensions, celles-là l'une après l'autre ; les autres en même temps.
const MELE: &str = "mele";

/// Autant d'opérations à la fois, la moitié des cœurs au plus.
fn fils() -> usize {
    thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(2, 6))
}

/// Les opérations de chaque fil. Peu : c'est au premier usage des extensions, quand le shell les crée,
/// que le processus tombe ; en mener plus dans le même n'y ajoute rien (0 chute en 3 000 opérations).
const OPERATIONS: usize = 4;
const PLANTAGE: u32 = 0xC000_0005;
const BOITE: u32 = 0x0BAD_B0B0;

/// Dit où le processus est tombé, puis le finit.
unsafe extern "system" fn dire_la_chute(infos: *const EXCEPTION_POINTERS) -> i32 {
    // SAFETY: Windows donne une exception valide ; le tampon est à nous.
    unsafe {
        let exception = &*(*infos).ExceptionRecord;
        let adresse = exception.ExceptionAddress;
        let mut module = HMODULE::default();
        let _ = GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(adresse.cast()),
            &mut module,
        );
        let mut nom = [0u16; 260];
        let n = GetModuleFileNameW(Some(module), &mut nom) as usize;
        let nom = String::from_utf16_lossy(&nom[..n]);
        let decalage = adresse as usize - module.0 as usize;
        let code = exception.ExceptionCode.0;
        eprintln!("chute {code:#x} dans {nom} + {decalage:#x}");
        let _ = TerminateProcess(GetCurrentProcess(), PLANTAGE);
    }
    0
}

/// Finit le processus dès qu'une boîte s'y montre : l'extension y attendrait un clic.
fn guetter_les_boites() {
    thread::spawn(|| {
        loop {
            if !fenetres().is_empty() {
                eprintln!("chute : une boîte s'est ouverte");
                // SAFETY: ce processus, qui n'a que ses dossiers temporaires.
                let _ = unsafe { TerminateProcess(GetCurrentProcess(), BOITE) };
            }
            thread::sleep(Duration::from_millis(20));
        }
    });
}

#[test]
#[ignore = "le processus de l'essai de charge : lancé par `charge_`"]
fn processus_de_charge() {
    let Ok(regime) = std::env::var(REGIME) else {
        return;
    };
    // SAFETY: réglages de ce processus, à part, avant toute opération.
    unsafe {
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
        SetUnhandledExceptionFilter(Some(dire_la_chute));
    }
    guetter_les_boites();
    let t = essai();
    let un_a_la_fois = Mutex::new(());
    let depart = Barrier::new(fils());
    thread::scope(|portee| {
        for fil in 0..fils() {
            let (t, regime, un_a_la_fois, depart) = (&t, regime.as_str(), &un_a_la_fois, &depart);
            portee.spawn(move || {
                let faire = |rang: usize, demande| {
                    let extensions =
                        regime == AVANT || (regime == MELE && (fil + rang).is_multiple_of(2));
                    let _tour = (regime == MELE && extensions).then(|| un_a_la_fois.lock());
                    faire(t, demande, extensions);
                };
                depart.wait();
                mener_les_operations(t, &fil.to_string(), faire);
            });
        }
    });
    // SAFETY: simple question, sans prendre de référence.
    let chargee = unsafe { GetModuleHandleW(w!("DragExt64.dll")) }.is_ok();
    println!("fini, extension de WinSCP chargée : {chargee}");
}

fn faire(t: &Essai, demande: Demande, avec_extensions: bool) {
    let options = Options {
        avec_extensions,
        ..t.options()
    };
    let (envoi, reception) = mpsc::channel();
    let rappel = Box::new(move |a| drop(envoi.send(a)));
    lancer(demande, options, Annulation::new(), rappel).unwrap();
    let bilan = recevoir_la_fin(&reception);
    assert_eq!(bilan.erreurs, Vec::<String>::new());
}

/// Copie, déplace, renomme puis supprime un dossier par `faire`, et vérifie chaque effet.
fn mener_les_operations(t: &Essai, nom: &str, faire: impl Fn(usize, Demande)) {
    t.fichier(&format!(r"{nom}\a\d\x.txt"), "x");
    let ici = |fin: &str| t.chemin(nom).join(fin);
    fs::create_dir(ici("b")).unwrap();
    fs::create_dir(ici("c")).unwrap();
    faire(0, copier(vec![ici(r"a\d")], &ici("b")));
    let deplacer = Demande::Deplacer {
        sources: vec![ici(r"b\d")],
        dossier: ici("c"),
    };
    faire(1, deplacer);
    let renommer = Demande::Renommer {
        chemin: ici(r"c\d"),
        nom: "e".into(),
    };
    faire(2, renommer);
    assert_eq!(fs::read_to_string(ici(r"c\e\x.txt")).unwrap(), "x");
    assert!(!ici(r"b\d").exists() && !ici(r"c\d").exists());
    let cibles = vec![ici(r"c\e")];
    faire(OPERATIONS - 1, Demande::Supprimer { cibles });
    assert!(!ici(r"c\e").exists() && ici(r"a\d\x.txt").exists());
}

/// Lance `processus` fois le régime ; combien sont tombés, et combien des
/// autres ont chargé l'extension de WinSCP. Tout autre échec arrête l'essai.
fn compter_les_chutes(regime: &str, processus: usize) -> (usize, usize) {
    let debut = Instant::now();
    let (mut chutes, mut chargees) = (0, 0);
    for numero in 1..=processus {
        // Son dossier à lui : une chute y laisse ce qu'elle faisait.
        let temporaire = tempfile::tempdir().unwrap();
        let sortie = Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "--nocapture"])
            .arg("operations::tests::charge::processus_de_charge")
            .env(REGIME, regime)
            .env("TEMP", temporaire.path())
            .env("TMP", temporaire.path())
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let textes = [&sortie.stdout, &sortie.stderr].map(|t| String::from_utf8_lossy(t));
        let [dit, erreurs] = textes;
        let code = sortie.status.code().unwrap_or_default() as u32;
        if sortie.status.success() {
            assert!(dit.contains("fini, extension"), "{dit}{erreurs}");
            chargees += usize::from(dit.contains("chargée : true"));
        } else {
            // L'extension fige aussi l'appelant, sans boîte ni plantage.
            let dite = |l: &&str| l.contains("chute") || l.contains("opération bloquée");
            let chute = erreurs.lines().find(dite);
            let connue = [PLANTAGE, BOITE].contains(&code);
            assert!(connue || chute.is_some(), "code {code:#x} : {dit}{erreurs}");
            println!("{regime} {numero}/{processus} : code {code:#x}, {chute:?}");
            chutes += 1;
        }
    }
    println!(
        "{regime} : {chutes} chutes sur {processus} processus ({} opérations chacun, {} à la fois), extension de WinSCP chargée dans {chargees}, {:?}",
        fils() * OPERATIONS,
        fils(),
        debut.elapsed()
    );
    (chutes, chargees)
}

/// Combien de processus lancer : `RECIF_ESSAI_PROCESSUS`, sinon 300 (trois minutes).
fn combien() -> usize {
    let demande = std::env::var("RECIF_ESSAI_PROCESSUS").ok();
    demande.map_or(300, |n| n.parse().unwrap())
}

/// Mesure, sans rien exiger : le plantage ne se voit que si WinSCP est installé.
#[test]
#[ignore = "fait planter des processus d'essai : à la main"]
fn charge_avec_les_extensions_a_la_fois() {
    compter_les_chutes(AVANT, combien());
}

#[test]
#[ignore = "long : à la main"]
fn charge_comme_recif() {
    assert_eq!(compter_les_chutes(RECIF, combien()), (0, 0));
}

#[test]
#[ignore = "long : à la main"]
fn charge_melee_les_extensions_chacune_leur_tour() {
    assert_eq!(compter_les_chutes(MELE, combien()).0, 0);
}
