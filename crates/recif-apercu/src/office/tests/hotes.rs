//! Un gestionnaire servi par un hôte de Windows : le reconnaître au registre, ne jamais le charger dans
//! Récif, et n'arrêter que le nôtre.

use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::Mutex;

use recif_sys::fenetre_enfant::FenetreEnfant;
use windows::Win32::Foundation::{E_FAIL, RPC_E_CALL_CANCELED};
use windows::Win32::System::Com::{
    CLSCTX_ACTIVATE_64_BIT_SERVER, CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER,
};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

use windows::core::HRESULT;

use super::super::hotes::{
    Demandes, arreter, attendre_le_depart, choisir, oublier_une_fois_arrete, retenir_le_partant,
};
use super::super::montage::{APPEL_ANNULE, essayer};
use super::super::processus::{Ouvert, ProcessusVu};
use super::super::registre::{Bits, Service, service_selon};
use super::*;

const CLASSE: &str = r"CLSID\{00000000-0000-0000-0000-00000000E551}";
const APPID: &str = "{00000000-0000-0000-0000-0000000A9910}";
const HOTE_32: &str = r"C:\Windows\SysWOW64\prevhost.exe";

/// Ce qui sert [`INVENTE`] dans un registre qui n'a que ces valeurs : partie, clé, nom, texte.
fn service(registre: &[(Bits, &str, &str, &str)]) -> Option<Service> {
    service_selon(&INVENTE, |bits, cle, nom| {
        let la = registre
            .iter()
            .find(|v| (v.0, v.1, v.2) == (bits, cle, nom));
        la.map(|v| v.3.to_owned())
    })
}

fn hote_de_windows(nom: &str) -> Option<Service> {
    Some(Service::Hote(nom.into()))
}

#[test]
fn l_hote_d_un_gestionnaire_se_lit_au_registre() {
    let cle = format!(r"AppID\{APPID}");
    for bits in [Bits::B64, Bits::B32] {
        let lu = |hote| {
            service(&[
                (bits, CLASSE, "AppID", APPID),
                (bits, &cle, "DllSurrogate", hote),
            ])
        };
        assert_eq!(lu(HOTE_32), hote_de_windows("prevhost.exe"), "{bits:?}");
        // Vide : celui que Windows prend d'office.
        assert_eq!(lu(""), hote_de_windows("dllhost.exe"), "{bits:?}");
    }
    // Une DLL sans hôte, ou un `AppID` qui n'en est pas un.
    assert_eq!(service(&[]), None);
    assert_eq!(service(&[(Bits::B64, CLASSE, "AppID", APPID)]), None);
    let faux = [
        (Bits::B64, CLASSE, "AppID", r"..\ailleurs"),
        (Bits::B64, r"AppID\..\ailleurs", "DllSurrogate", HOTE_32),
    ];
    assert_eq!(service(&faux), None);
}

#[test]
fn le_programme_d_un_gestionnaire_passe_avant_un_hote() {
    let programme = format!(r"{CLASSE}\LocalServer32");
    let cle = format!(r"AppID\{APPID}");
    for bits in [Bits::B64, Bits::B32] {
        for commande in [
            r#""C:\Office\WINWORD.EXE" /Embedding"#,
            r"C:\Program Files\Office\WINWORD.EXE /Embedding",
        ] {
            let lu = service(&[
                (bits, &programme, "", commande),
                (bits, CLASSE, "AppID", APPID),
                (bits, &cle, "DllSurrogate", HOTE_32),
            ]);
            assert_eq!(lu, Some(Service::Programme("winword.exe".into())));
        }
    }
}

#[test]
fn une_classe_qui_a_un_hote_ne_se_charge_jamais_dans_recif() {
    let hote = contextes(hote_de_windows("prevhost.exe").as_ref());
    let word = contextes(Some(&Service::Programme("winword.exe".into())));
    for contexte in hote.iter().chain(word) {
        assert!(!contexte.contains(CLSCTX_INPROC_SERVER));
    }
    // L'hôte inscrit d'abord, puis celui de 64 bits : avec un Office de 64 bits, le premier échoue.
    let en_64 = CLSCTX_LOCAL_SERVER | CLSCTX_ACTIVATE_64_BIT_SERVER;
    assert_eq!(hote, [CLSCTX_LOCAL_SERVER, en_64]);
    // Sans hôte, il n'y a que Récif.
    assert_eq!(contextes(None).last(), Some(&CLSCTX_INPROC_SERVER));
}

#[test]
fn seul_un_hote_qui_ne_sert_que_nous_est_a_nous() {
    const NOUS: u32 = 20;
    const EXPLORATEUR: u32 = 30;
    let vu = |pid, nom: &str| ProcessusVu {
        pid,
        parent: 1,
        nom: nom.into(),
    };
    let vus = [
        vu(10, "prevhost.exe"),
        vu(11, "prevhost.exe"),
        vu(12, "winword.exe"),
        // Une DLL chargée dans Récif : lui-même.
        vu(NOUS, "prevhost.exe"),
    ];
    let choisis = |dans: &[u32], porteurs: &[u32]| {
        choisir("prevhost.exe", NOUS, &vus, dans, |_| porteurs.to_vec())
    };
    // Le nôtre, dans une fenêtre de Récif ou deux ; ni Word, ni Récif, ni l'hôte qui n'est pas dans la nôtre.
    assert_eq!(choisis(&[12, 10, NOUS], &[NOUS]), [10]);
    assert_eq!(choisis(&[10, 10], &[NOUS, NOUS]), [10]);
    // Celui qui sert aussi à l'Explorateur, et celui qui n'a pas encore de fenêtre.
    assert!(choisis(&[10], &[NOUS, EXPLORATEUR]).is_empty());
    assert!(choisis(&[], &[]).is_empty());
}

#[test]
fn un_hote_est_ne_de_la_premiere_demande_depuis_le_dernier_conge() {
    let mut demandes = Demandes::default();
    assert_eq!(demandes.demander("prevhost.exe", 100), 100);
    // Un message refusé à 100 a fait naître l'hôte, qui sert celui de 500.
    assert_eq!(demandes.demander("prevhost.exe", 500), 100);
    assert_eq!(demandes.demander("dllhost.exe", 600), 600);
    demandes.oublier("prevhost.exe");
    assert_eq!(demandes.demander("prevhost.exe", 700), 700);
    assert_eq!(demandes.demander("dllhost.exe", 700), 600);
}

#[test]
fn un_hote_arrete_fait_oublier_sa_demande() {
    let demandes = Mutex::new(Demandes::default());
    let demander = |heure| demandes.lock().unwrap().demander("prevhost.exe", heure);
    assert_eq!(demander(100), 100);
    // Un arrêt refusé : l'hôte de 100 sert encore.
    assert!(!oublier_une_fois_arrete(&demandes, "prevhost.exe", || {
        false
    }));
    assert_eq!(demander(500), 100);
    // Arrêté : un hôte né entre 100 et 700 n'est plus de l'aperçu.
    assert!(oublier_une_fois_arrete(&demandes, "prevhost.exe", || true));
    assert_eq!(demander(700), 700);
}

#[test]
fn le_message_suivant_attend_l_hote_arrete_qui_tarde() {
    // Il vit tant que son entrée est ouverte.
    let mut partant = Command::new("cmd")
        .arg("/k")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn()
        .unwrap();
    let nom = "hôte qui tarde.exe";
    retenir_le_partant(nom, Ouvert::nouveau(partant.id()).unwrap());
    // Celui d'un autre nom ne retient personne.
    attendre_le_depart("autre hôte.exe", GARDE_FOU);
    assert!(partant.try_wait().unwrap().is_none());
    let entree = partant.stdin.take();
    let fin = thread::spawn(move || {
        thread::sleep(Duration::from_millis(100));
        drop(entree);
    });
    attendre_le_depart(nom, GARDE_FOU);
    assert!(partant.try_wait().unwrap().is_some(), "il vit encore");
    fin.join().unwrap();
}

#[test]
fn une_creation_annulee_n_essaie_pas_l_hote_suivant() {
    let contextes = contextes(hote_de_windows("prevhost.exe").as_ref());
    let essais = |erreur: HRESULT| {
        let mut essais = 0;
        let rendu: windows::core::Result<()> = essayer(contextes, |_| {
            essais += 1;
            Err(erreur.into())
        });
        assert_eq!(rendu.unwrap_err().code(), erreur);
        essais
    };
    assert_eq!(essais(E_FAIL), 2);
    assert_eq!(essais(RPC_E_CALL_CANCELED), 1);
    assert_eq!(essais(APPEL_ANNULE), 1);
}

#[test]
fn recif_ne_s_arrete_pas_lui_meme() {
    let parent = ParentCache::nouveau();
    let enfant = FenetreEnfant::creer(parent.hwnd(), 0x10_1113).unwrap();
    // Une fenêtre de ce processus-ci, dans la fenêtre enfant.
    let _dedans = FenetreEnfant::creer(enfant.hwnd(), 0x10_1113).unwrap();
    let ici = std::env::current_exe().unwrap();
    let ici = ici.file_name().unwrap().to_string_lossy().to_lowercase();
    assert!(super::super::hotes::les_notres(&ici, enfant.hwnd()).is_empty());
    arreter(&ici, enfant.hwnd());
}
