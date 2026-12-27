//! Les essais d'un message Outlook inventé, avec le vrai gestionnaire de Windows, à la main :
//! `RECIF_ESSAI_REEL=1`. Le parent n'est jamais montré ; ni Word, ni Outlook ne doivent être ouverts.

use recif_sys::essais::{figer_la_fenetre_portee, jamais_au_premier_plan};
use recif_sys::fenetre_enfant::FenetreEnfant;
use tempfile::TempDir;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::TerminateProcess;
use windows::core::w;

use super::super::hotes::les_notres;
use super::super::processus::{Ouvert, processus};
use super::super::registre::service_de;
use super::reel::{attendre, enfant_de, finir};
use super::*;
use crate::com::ComDuFil;

/// Le temps laissé à un hôte pour montrer qu'il reste. Arrêté, il finit d'ordinaire en 30 ms, mais il lui a fallu
/// plus de 4 s sur un processeur saturé : son départ s'attend jusqu'à [`GARDE_FOU`].
const RESTE: Duration = Duration::from_secs(3);

struct Scene {
    hote: HoteOffice,
    recus: Receiver<EvenementOffice>,
    enfant: FenetreEnfant,
    dossier: TempDir,
    // Détruit le dernier : il porte l'enfant.
    parent: ParentCache,
}

impl Scene {
    fn nouvelle() -> Self {
        let parent = ParentCache::nouveau();
        let enfant = enfant_de(&parent);
        let (hote, recus) = hote(gestionnaire_de);
        Self {
            hote,
            recus,
            enfant,
            dossier: tempfile::tempdir().unwrap(),
            parent,
        }
    }

    #[track_caller]
    fn montrer(&self, fichier: &Path) {
        let place = self.enfant.hwnd();
        self.hote.montrer(fichier, place, PLACE, TEINTES);
        let debut = Instant::now();
        let mut evenement = attendre(&self.recus).0;
        // Le document d'avant, dont l'hôte vient d'être arrêté, puis qui s'en va.
        while matches!(evenement, EvenementOffice::Perdu | EvenementOffice::Retire) {
            println!("{evenement:?} en {:?}", debut.elapsed());
            evenement = attendre(&self.recus).0;
        }
        let nom = fichier.file_name().unwrap().display();
        println!("{nom} : {evenement:?} en {:?}", debut.elapsed());
        assert_eq!(evenement, EvenementOffice::Montre);
        jamais_au_premier_plan("un document");
    }

    /// Montre le message ; rend l'hôte qui le sert.
    #[track_caller]
    fn montrer_le_message(&self) -> (u32, Ouvert) {
        self.montrer(&fabriques::message(self.dossier.path()));
        // SAFETY: simple lecture des modules de ce processus.
        let ici = unsafe { GetModuleHandleW(w!("mssvp.dll")) };
        assert!(ici.is_err(), "sa DLL est dans Récif");
        let mut hotes = les_notres("prevhost.exe", self.enfant.hwnd());
        assert_eq!(hotes.len(), 1, "un hôte, et à nous");
        hotes.remove(0)
    }

    fn finir(self) {
        finir(self.hote, &self.recus, self.enfant);
        drop(self.parent);
    }
}

#[test]
#[ignore = "lance prevhost et Word : RECIF_ESSAI_REEL=1"]
fn essai_d_un_message_puis_d_un_word() {
    let scene = Scene::nouvelle();
    let (pid, hote) = scene.montrer_le_message();
    println!("hôte {pid}");
    scene.montrer(&fabriques::document(scene.dossier.path()));
    scene.montrer_le_message();
    // Libéré, puis demandé aussitôt : l'hôte qui s'en va ne sert pas le suivant.
    scene.hote.liberer();
    assert_eq!(attendre(&scene.recus).0, EvenementOffice::Libere);
    let (neuf, hote_neuf) = scene.montrer_le_message();
    assert_ne!(neuf, pid);
    assert!(hote.attendre(GARDE_FOU), "l'hôte {pid} reste");
    scene.finir();
    assert!(hote_neuf.attendre(GARDE_FOU), "l'hôte {neuf} reste");
}

/// L'hôte né d'un message refusé sert le suivant : il s'en va avec lui.
#[test]
#[ignore = "lance prevhost : RECIF_ESSAI_REEL=1"]
fn essai_l_hote_d_un_message_abime_s_en_va() {
    let scene = Scene::nouvelle();
    let abime = fabriques::message_abime(scene.dossier.path());
    scene
        .hote
        .montrer(&abime, scene.enfant.hwnd(), PLACE, TEINTES);
    assert_eq!(attendre(&scene.recus).0, EvenementOffice::Echec);
    let nes: Vec<u32> = processus()
        .into_iter()
        .filter(|p| p.nom == "prevhost.exe")
        .map(|p| p.pid)
        .collect();
    println!("hôtes après le refus : {nes:?}");
    let (pid, hote) = scene.montrer_le_message();
    println!("hôte du message : {pid}");
    scene.finir();
    assert!(hote.attendre(GARDE_FOU), "l'hôte {pid} reste");
}

/// Un hôte neuf à chaque fois : aucun ne finit pendant qu'il crée le gestionnaire. Une fois sur trois, sinon.
#[test]
#[ignore = "lance prevhost quinze fois : RECIF_ESSAI_REEL=1"]
fn essai_le_premier_message_se_montre_toujours() {
    for tour in 1..=15 {
        println!("tour {tour}");
        let scene = Scene::nouvelle();
        let (pid, hote) = scene.montrer_le_message();
        scene.finir();
        assert!(hote.attendre(GARDE_FOU), "l'hôte {pid} reste");
    }
}

/// Né d'une autre appli, l'hôte sert aussi le message de Récif, et lui survit.
#[test]
#[ignore = "lance prevhost : RECIF_ESSAI_REEL=1"]
fn essai_l_hote_d_une_autre_appli_reste() {
    let _com = ComDuFil::initialiser().unwrap();
    let message = gestionnaire_de(".msg").unwrap();
    let service = service_de(&message);
    let _autre = creer_gestionnaire(message, service.as_ref()).unwrap();
    let scene = Scene::nouvelle();
    let (pid, hote) = scene.montrer_le_message();
    scene.finir();
    assert!(!hote.attendre(RESTE), "l'hôte {pid} n'était pas à nous");
    // SAFETY: l'hôte né de cet essai, dont la poignée est vivante.
    unsafe { TerminateProcess(hote.poignee(), 1) }.unwrap();
}

/// L'hôte du message ne répond plus du tout : lui seul est arrêté, et les documents suivants se montrent.
#[test]
#[ignore = "lance prevhost et Word : RECIF_ESSAI_REEL=1"]
fn essai_d_un_message_coince_puis_d_un_word() {
    let scene = Scene::nouvelle();
    let (pid, hote) = scene.montrer_le_message();
    figer_la_fenetre_portee(scene.enfant.hwnd());
    // Comme l'exe.
    scene.hote.retirer();
    scene.montrer(&fabriques::document(scene.dossier.path()));
    assert!(hote.attendre(Duration::ZERO), "l'hôte coincé {pid} reste");
    let (neuf, hote_neuf) = scene.montrer_le_message();
    println!("hôte {pid}, puis {neuf}");
    assert_ne!(neuf, pid);
    scene.finir();
    assert!(hote_neuf.attendre(GARDE_FOU), "l'hôte {neuf} reste");
}
