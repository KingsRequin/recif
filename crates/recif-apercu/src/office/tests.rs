//! L'hôte des documents Office (R279), sans Office : aucun gestionnaire ne se crée ici, sauf dans les
//! essais `#[ignore]` de `tests/reel.rs`. Ce qu'un lecteur sait d'un document est dans
//! `tests/marques.rs`.

use std::panic::catch_unwind;
use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;

use recif_sys::essais::ParentCache;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_NULL};

use super::garde::{Appel, Delais, Garde};
use super::molette::lignes;
use super::montage::{contextes, creer_gestionnaire};
use super::registre::lire_guid;
use super::*;

mod coince;
mod fabriques;
mod filet;
mod formats;
mod hotes;
mod marques;
mod message;
mod reel;

/// Le garde-fou de chaque attente : jamais atteint quand tout va bien.
const GARDE_FOU: Duration = Duration::from_secs(30);
const INVENTE: GUID = GUID::from_u128(0xE551);
const PLACE: RectPx = (0, 0, 300, 200);
const TEINTES: Teintes = Teintes {
    fond: 0x10_1113,
    texte: 0xE1_E5EA,
};

/// Une garde qui n'attend pas entre deux efforts, et n'essaie plus après l'abandon.
const TOUT_DE_SUITE: Delais = Delais {
    seul: GARDE_FOU,
    presse: Duration::ZERO,
    entre_deux: Duration::ZERO,
    apres: GARDE_FOU,
};

/// Un hôte, et ce qu'il annonce.
fn hote(trouver: Trouver) -> (HoteOffice, Receiver<EvenementOffice>) {
    let (envoi, recus) = mpsc::channel();
    let envoi = Mutex::new(envoi);
    let dire = Box::new(move |evenement| {
        let _ = envoi.lock().unwrap().send(evenement);
    });
    (HoteOffice::avec(dire, trouver).unwrap(), recus)
}

#[test]
fn gestionnaire_inconnu_pour_une_extension_inventee() {
    assert_eq!(gestionnaire_de(".recif-essai-inexistant"), None);
    // Un nom qui sortirait de sa clé.
    assert_eq!(gestionnaire_de(r".docx\OpenWithProgids"), None);
    assert_eq!(gestionnaire_de(""), None);
}

#[test]
fn identifiant_d_un_gestionnaire() {
    let word = GUID::from_u128(0x84F6_6100_FF7C_4FB4_B0C0_02CD_7FB6_68FE);
    assert_eq!(
        lire_guid("{84F66100-FF7C-4fb4-B0C0-02CD7FB668FE}"),
        Some(word)
    );
    for faux in [
        "",
        "{}",
        "84F66100-FF7C-4fb4-B0C0-02CD7FB668FE",
        "{84F66100FF7C4fb4B0C002CD7FB668FE}",
    ] {
        assert_eq!(lire_guid(faux), None, "{faux}");
    }
}

#[test]
fn garde_refuse_un_gestionnaire_reel_en_test() {
    if std::env::var_os("RECIF_ESSAI_REEL").is_some() {
        return;
    }
    assert!(catch_unwind(|| creer_gestionnaire(INVENTE, None)).is_err());
    let (hote, recus) = hote(|_| Some(INVENTE));
    // Sa panique ne tue pas le fil : le document suivant a sa réponse.
    for _ in 0..2 {
        hote.montrer(Path::new(r"D:\essai\compte rendu.docx"), 0, PLACE, TEINTES);
        assert_eq!(recus.recv_timeout(GARDE_FOU), Ok(EvenementOffice::Echec));
    }
    assert!(hote.finir(GARDE_FOU));
}

#[test]
fn chaque_document_a_sa_reponse_meme_depasse() {
    let (hote, recus) = hote(|_| None);
    for i in 0..100 {
        hote.montrer(Path::new(&format!("{i}.docx")), 0, PLACE, TEINTES);
    }
    let reponses: Vec<_> = (0..100)
        .map(|_| recus.recv_timeout(GARDE_FOU).unwrap())
        .collect();
    assert!(reponses[..99].iter().all(|r| *r != EvenementOffice::Montre));
    assert_eq!(
        reponses[99],
        EvenementOffice::Aucun,
        "le dernier, pour de bon"
    );
    hote.liberer();
    assert_eq!(recus.recv_timeout(GARDE_FOU), Ok(EvenementOffice::Libere));
    drop(hote);
    // Le fil fini lâche de quoi parler : rien d'autre ne vient.
    assert_eq!(
        recus.recv_timeout(GARDE_FOU),
        Err(mpsc::RecvTimeoutError::Disconnected)
    );
}

#[test]
fn seules_les_dernieres_teintes_vont_au_document() {
    let boite = Boite::nouvelle(Arc::new(|_| {})).unwrap();
    let clair = Teintes {
        fond: 0xFF_FFFF,
        texte: 0x1B_1D21,
    };
    for ordre in [
        Ordre::Teindre(clair),
        Ordre::Deplacer(PLACE),
        Ordre::Teindre(TEINTES),
        Ordre::Defiler(Defilement {
            delta: 120,
            en_largeur: false,
            point: (0, 0),
        }),
        Ordre::Teindre(clair),
        Ordre::Retirer,
    ] {
        boite.poster(ordre);
    }
    let depasses: Vec<_> = std::iter::from_fn(|| boite.prendre())
        .map(|(_, depasse)| depasse)
        .collect();
    assert_eq!(depasses, [true, true, true, true, true, false]);
    boite.poster(Ordre::Teindre(clair));
    boite.poster(Ordre::Deplacer(PLACE));
    let pris = boite.prendre().unwrap();
    assert!(matches!(pris, (Ordre::Teindre(t), false) if t == clair));
}

#[test]
fn un_gestionnaire_a_20_s_ou_3_s_si_un_autre_attend() {
    let debut = Instant::now();
    let s = Duration::from_secs;
    let mut appel = Appel {
        numero: 1,
        debut,
        presse: None,
        efforts: 0,
        dernier: debut,
        programme: None,
    };
    assert_eq!(appel.echeance(&Delais::default()), debut + s(20));
    appel.presse = Some(debut + s(5));
    assert_eq!(appel.echeance(&Delais::default()), debut + s(8));
    appel.presse = Some(debut + s(19));
    assert_eq!(appel.echeance(&Delais::default()), debut + s(20));
    // Débloqué une fois sans effet, on insiste.
    (appel.efforts, appel.dernier) = (1, debut + s(8));
    assert_eq!(appel.echeance(&Delais::default()), debut + s(9));
    // Abandonné, on n'essaie plus que de loin en loin.
    appel.efforts = 6;
    assert_eq!(appel.echeance(&Delais::default()), debut + s(38));
}

#[test]
fn la_garde_debloque_un_appel_qui_dure() {
    let garde = Arc::new(Garde::avec(TOUT_DE_SUITE));
    let (effort, efforts) = mpsc::channel();
    let veille = {
        let garde = Arc::clone(&garde);
        thread::spawn(move || {
            garde.veiller(|appel| {
                let _ = effort.send(appel.efforts);
            });
        })
    };
    // Un autre document attend : on insiste cinq fois, puis on l'abandonne.
    garde.commencer(false);
    garde.presser();
    let vus: Vec<_> = (0..6)
        .map(|_| efforts.recv_timeout(GARDE_FOU).unwrap())
        .collect();
    assert_eq!(vus, [0, 1, 2, 3, 4, 5]);
    assert!(garde.terminer(), "il a fallu le débloquer");
    // Un appel qui rend tout de suite ne l'est pas.
    garde.commencer(false);
    assert!(!garde.terminer());
    garde.finir();
    veille.join().unwrap();
    assert!(efforts.try_recv().is_err());
}

/// Par le vrai fil de la garde. L'annulation est inventée : une vraie demande un appel de COM en cours.
#[test]
fn l_annulation_d_un_appel_fini_ne_touche_pas_le_suivant() {
    let garde = Arc::new(Garde::avec(TOUT_DE_SUITE));
    let (annule, annules) = mpsc::channel();
    let debloquer = {
        let garde = Arc::clone(&garde);
        move |appel: &Appel| {
            if appel.efforts == 1 {
                // Son programme arrêté, il rend, et le document suivant commence.
                garde.terminer();
                garde.commencer(false);
                garde.finir();
            }
        }
    };
    let annuler = move || {
        let _ = annule.send(());
    };
    garde.lancer(debloquer, annuler, || {}).unwrap();
    garde.commencer(true);
    assert_eq!(annules.recv_timeout(GARDE_FOU), Ok(()), "le premier effort");
    // Le fil fini lâche `annuler`.
    let suite = annules.recv_timeout(GARDE_FOU);
    assert_eq!(suite, Err(mpsc::RecvTimeoutError::Disconnected));
}

#[test]
fn une_annulation_retient_l_appel_mais_pas_l_interface() {
    let garde = Arc::new(Garde::avec(TOUT_DE_SUITE));
    let (annule, annules) = mpsc::channel();
    let annuler = {
        let garde = Arc::clone(&garde);
        move || {
            let (fait, faits) = mpsc::channel();
            let interface = Arc::clone(&garde);
            thread::spawn(move || {
                // Un ordre se poste.
                interface.presser();
                let _ = fait.send(());
            });
            let presse = faits.recv_timeout(GARDE_FOU).is_ok();
            // L'appel qui rend, et le suivant, attendent ce verrou.
            let _ = annule.send((presse, garde.est_retenue()));
        }
    };
    garde.lancer(|_| {}, annuler, || {}).unwrap();
    garde.commencer(true);
    assert_eq!(annules.recv_timeout(GARDE_FOU), Ok((true, true)));
    garde.terminer();
    garde.finir();
}

#[test]
fn un_cran_fait_trois_lignes() {
    assert_eq!([lignes(120), lignes(-240)], [3, -6]);
    // Un pavé tactile envoie de petits bouts.
    assert_eq!([lignes(8), lignes(-8), lignes(0)], [1, -1, 0]);
    assert_eq!(lignes(i32::MIN), -30);
}

#[test]
fn la_fin_se_laisse_parler_a_ses_fenetres() {
    // Comme `Unload` : le document qui part envoie un message à la fenêtre, et attend sa réponse.
    let parent = ParentCache::nouveau();
    let (fin, fini) = mpsc::channel::<()>();
    let hwnd = parent.hwnd();
    let part = thread::spawn(move || {
        let _fin = fin;
        // SAFETY: message sans effet à une fenêtre de l'essai.
        unsafe { SendMessageW(HWND(hwnd as *mut _), WM_NULL, None, None) };
    });
    let finie = attendre_la_fin(&fini, Duration::from_secs(10));
    drop(parent);
    part.join().unwrap();
    assert!(finie);
}
