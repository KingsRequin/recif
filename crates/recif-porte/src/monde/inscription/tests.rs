//! L'objet est le vrai, appelé d'un autre fil à travers COM comme le ferait une autre appli ; l'inscription est fausse.
//! Le seul essai qui touche aux fenêtres du shell est ignoré, et demande [`VRAI`].

use std::cell::RefCell;
use std::mem::ManuallyDrop;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Sender, channel};
use std::thread::{self, JoinHandle};

use windows::Win32::Foundation::{DISP_E_UNKNOWNNAME, RPC_E_DISCONNECTED, RPC_E_SERVER_DIED_DNE};
use windows::Win32::System::Com::Marshal::CoMarshalInterThreadInterfaceInStream;
use windows::Win32::System::Com::StructuredStorage::CoGetInterfaceAndReleaseStream;
use windows::Win32::System::Com::{DISPATCH_PROPERTYGET, DISPPARAMS, IServiceProvider, IStream};
use windows::Win32::UI::Shell::{
    IFolderView, IShellView, IWebBrowserApp, SHOpenFolderAndSelectItems, SVSI_DESELECT,
    SVSI_DESELECTOTHERS, SVSI_SELECT, SWFO_INCLUDEPENDING,
};
use windows::core::{BSTR, GUID, Interface, PCWSTR, Result};

use super::super::VRAI;
use super::*;

const LONGTEMPS: Duration = Duration::from_secs(60);

/// Ce que fait l'autre appli de l'objet trouvé, sur son propre fil.
type Appli = fn(&IDispatch, &Path) -> Result<()>;

struct Fausse {
    dossier: PathBuf,
    appli: Option<Appli>,
    appel: RefCell<Option<JoinHandle<Result<()>>>>,
    /// Rend compte de ce qui s'inscrit et se retire.
    faits: Sender<&'static str>,
    refuse: bool,
}

impl Inscription for Fausse {
    fn inscrire(&self, vue: &IDispatch, _: HWND, _: &Objet) -> io::Result<i32> {
        if self.refuse {
            return Err(io::Error::other("en panne"));
        }
        self.faits.send("inscrite").unwrap();
        if let Some(appli) = self.appli {
            struct Passe(ManuallyDrop<IStream>);
            // SAFETY: ce flux est fait pour passer d'un fil à l'autre.
            unsafe impl Send for Passe {}
            // SAFETY: objet vivant.
            let flux = unsafe { CoMarshalInterThreadInterfaceInStream(&IDispatch::IID, vue) };
            let (flux, dossier) = (
                Passe(ManuallyDrop::new(flux.unwrap())),
                self.dossier.clone(),
            );
            *self.appel.borrow_mut() = Some(thread::spawn(move || {
                let flux = flux;
                let _com = Com::pour_ce_fil().unwrap();
                // SAFETY: le flux ne sert qu'une fois, sur ce fil ; cet appel le libère.
                let vue: IDispatch = unsafe { CoGetInterfaceAndReleaseStream(&*flux.0) }?;
                appli(&vue, &dossier)
            }));
        }
        Ok(7)
    }

    fn retirer(&self, numero: i32) {
        assert_eq!(numero, 7);
        self.faits.send("retirée").unwrap();
    }
}

struct Banc {
    dossier: tempfile::TempDir,
}

impl Banc {
    fn nouveau() -> Self {
        let dossier = tempfile::tempdir().unwrap();
        for nom in ["à moi & co 100 %.txt", "b.txt"] {
            std::fs::write(dossier.path().join(nom), "").unwrap();
        }
        Self { dossier }
    }

    /// Le choix reçu, ce qui s'est inscrit et retiré, et ce qu'a reçu l'appli.
    fn attendre(
        &self,
        appli: Option<Appli>,
        duree: Duration,
    ) -> (Option<OsString>, Vec<&'static str>, Option<Result<()>>) {
        let dossier = self.dossier.path().to_owned();
        let (faits, notes) = channel();
        let (fil, chez_l_appli) = channel();
        let rendu = thread::spawn(move || {
            let fausse = Fausse {
                dossier: dossier.clone(),
                appli,
                appel: RefCell::default(),
                faits,
                refuse: false,
            };
            let appel = std::rc::Rc::new(fausse);
            let rendu = attendre(|| Ok(Partagee(appel.clone())), &dossier, duree).unwrap();
            let _ = fil.send(appel.appel.take());
            rendu
        });
        let rendu = rendu.join().unwrap();
        let appel = chez_l_appli.recv().unwrap();
        let appel = appel.map(|appel| appel.join().unwrap());
        (rendu, notes.try_iter().collect(), appel)
    }
}

struct Partagee(std::rc::Rc<Fausse>);

impl Inscription for Partagee {
    fn inscrire(&self, vue: &IDispatch, fenetre: HWND, lieu: &Objet) -> io::Result<i32> {
        self.0.inscrire(vue, fenetre, lieu)
    }

    fn retirer(&self, numero: i32) {
        self.0.retirer(numero);
    }
}

/// Le chemin du shell : le document, puis la vue. La liste des dossiers, qu'il demande d'abord, n'y est pas.
fn vue(objet: &IDispatch) -> Result<IShellView> {
    // SAFETY: objets vivants.
    unsafe {
        let document = objet.cast::<IWebBrowserApp>()?.Document()?;
        let services: IServiceProvider = document.cast()?;
        let sans = services.QueryService::<IFolderView>(&IFolderView::IID);
        assert!(sans.is_err());
        services.QueryService(&IShellView::IID)
    }
}

fn choisir(objet: &IDispatch, element: &Path, gestes: i32) -> Result<()> {
    let element = Objet::nomme(element.as_os_str()).unwrap();
    // SAFETY: liste vivante ; son dernier identifiant est l'élément dans son dossier.
    unsafe {
        let seul = windows::Win32::UI::Shell::ILFindLastID(element.liste());
        vue(objet)?.SelectItem(seul, gestes as u32)
    }
}

#[test]
fn le_nom_choisi_arrive_et_tout_se_retire() {
    let banc = Banc::nouveau();
    let appli: Appli = |objet, dossier| {
        // Un geste qui ne choisit rien, puis l'élément.
        choisir(objet, &dossier.join("b.txt"), SVSI_DESELECT.0)?;
        choisir(objet, &dossier.join("à moi & co 100 %.txt"), SVSI_SELECT.0)
    };
    let (choix, faits, appel) = banc.attendre(Some(appli), LONGTEMPS);
    assert_eq!(choix.unwrap(), "à moi & co 100 %.txt");
    assert_eq!(faits, ["inscrite", "retirée"]);
    appel.unwrap().unwrap();
}

/// Ce qu'un script lit de `nom`, par son nom, comme `(New-Object -Com Shell.Application).Windows() | % LocationURL`.
fn lire(objet: &IDispatch, nom: PCWSTR) -> Result<VARIANT> {
    let (mut numero, mut valeur) = (0, VARIANT::default());
    let rien = DISPPARAMS::default();
    // SAFETY: nom terminé par 0 ; variables locales.
    unsafe {
        objet.GetIDsOfNames(&GUID::zeroed(), &nom, 1, 0, &mut numero)?;
        let lire = DISPATCH_PROPERTYGET;
        objet.Invoke(
            numero,
            &GUID::zeroed(),
            0,
            lire,
            &rien,
            Some(&mut valeur),
            None,
            None,
        )?;
    }
    Ok(valeur)
}

#[test]
fn un_script_qui_enumere_les_fenetres_lit_une_fenetre_vide() {
    let appli: Appli = |objet, dossier| {
        assert!(BSTR::try_from(&lire(objet, w!("LocationURL"))?)?.is_empty());
        assert_eq!(BSTR::try_from(&lire(objet, w!("Name"))?)?, "Récif");
        assert!(!bool::try_from(&lire(objet, w!("Visible"))?)?);
        // Un nom que n'a aucune fenêtre : l'erreur que rend toute fenêtre.
        let inconnu = lire(objet, w!("Inconnue")).unwrap_err();
        assert_eq!(inconnu.code(), DISP_E_UNKNOWNNAME);
        choisir(objet, &dossier.join("b.txt"), SVSI_SELECT.0)
    };
    let (choix, _, appel) = Banc::nouveau().attendre(Some(appli), LONGTEMPS);
    appel.unwrap().unwrap();
    assert_eq!(choix.unwrap(), "b.txt");
}

#[test]
fn tout_deselectionner_se_fait_sans_element() {
    let appli: Appli = |objet, dossier| {
        let vue = vue(objet)?;
        // SAFETY: sans élément, comme le veut ce geste.
        unsafe { vue.SelectItem(std::ptr::null(), SVSI_DESELECTOTHERS.0 as u32) }?;
        choisir(objet, &dossier.join("b.txt"), SVSI_SELECT.0)
    };
    let (choix, _, appel) = Banc::nouveau().attendre(Some(appli), LONGTEMPS);
    appel.unwrap().unwrap();
    assert_eq!(choix.unwrap(), "b.txt");
}

#[test]
fn sans_choix_tout_se_retire_a_la_fin_du_delai() {
    let (choix, faits, _) = Banc::nouveau().attendre(None, Duration::ZERO);
    assert_eq!(choix, None);
    assert_eq!(faits, ["inscrite", "retirée"]);
}

/// L'appli garde l'objet après la fin : elle reçoit une erreur, au lieu d'attendre.
#[test]
fn partie_la_porte_ne_retient_pas_l_appli() {
    let appli: Appli = |objet, dossier| {
        let vue = vue(objet)?;
        choisir(objet, &dossier.join("b.txt"), SVSI_SELECT.0)?;
        // SAFETY: objet vivant, tant que la porte ne l'a pas déconnecté.
        while unsafe { vue.Refresh() }.is_ok() {
            thread::sleep(Duration::from_millis(5));
        }
        // SAFETY: l'objet de ce fil ; la porte est partie.
        unsafe { vue.Refresh() }
    };
    let (choix, _, appel) = Banc::nouveau().attendre(Some(appli), LONGTEMPS);
    assert_eq!(choix.unwrap(), "b.txt");
    let code = appel.unwrap().unwrap_err().code();
    assert!(
        [RPC_E_SERVER_DIED_DNE, RPC_E_DISCONNECTED].contains(&code),
        "{code:?}"
    );
}

#[test]
fn une_inscription_refusee_ne_laisse_rien() {
    let banc = Banc::nouveau();
    let (faits, notes) = channel();
    let refusee = Fausse {
        dossier: PathBuf::new(),
        appli: None,
        appel: RefCell::default(),
        faits,
        refuse: true,
    };
    let dossier = banc.dossier.path();
    thread::scope(|fils| {
        let rendu = fils.spawn(|| {
            let refusee = refusee;
            attendre(|| Ok(refusee), dossier, LONGTEMPS).is_err()
        });
        assert!(rendu.join().unwrap());
    });
    assert_eq!(notes.try_iter().count(), 0);
}

/// Sur les vraies fenêtres du shell : l'Explorateur les partage. Si l'inscription ne se trouve pas, l'Explorateur ouvre
/// le dossier d'essai. Il dit ce qu'il voit.
#[test]
#[ignore = "s'inscrit parmi les vraies fenêtres du shell : le contrôleur seul"]
fn essai_reel_afficher_dans_le_dossier() {
    if std::env::var_os(VRAI).is_none() {
        println!("rien de fait : {VRAI} manque");
        return;
    }
    let banc = Banc::nouveau();
    let _com = Com::pour_ce_fil().unwrap();
    let lui = banc.dossier.path().to_owned();
    let avant = compter();

    let porte = thread::spawn(move || {
        let debut = Instant::now();
        let choix = attendre(FenetresDuShell::ouvrir, &lui, Duration::from_secs(5));
        (choix, debut.elapsed())
    });
    let inscrite = jusqu_a(|| trouvee(banc.dossier.path()));
    println!("inscrite et trouvée : {inscrite}");
    if inscrite {
        let (ouvert, duree) = afficher(banc.dossier.path());
        println!("SHOpenFolderAndSelectItems : {ouvert:?} en {duree:?}");
    }
    let (choix, duree) = porte.join().unwrap();
    println!("choix reçu : {choix:?} en {duree:?}");
    println!("fenêtres du shell : {avant} avant, {} après", compter());
    let choix = choix.unwrap();
    assert_eq!(choix.as_deref(), Some("b.txt".as_ref()));
}

/// Une porte tuée ne se retire pas : que reste-t-il ? À lancer en dernier. Elle est jouée par ce même essai, relancé.
#[test]
#[ignore = "s'inscrit parmi les vraies fenêtres du shell, et n'en sort pas : le contrôleur seul"]
fn essai_reel_une_porte_tuee() {
    if std::env::var_os(VRAI).is_none() {
        println!("rien de fait : {VRAI} manque");
        return;
    }
    if let Some(dossier) = std::env::var_os("RECIF_ESSAI_TUE") {
        let _ = attendre(FenetresDuShell::ouvrir, Path::new(&dossier), LONGTEMPS);
        return;
    }
    let banc = Banc::nouveau();
    let _com = Com::pour_ce_fil().unwrap();
    println!("fenêtres du shell avant : {}", compter());
    let mut tuee = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact"])
        .arg("monde::inscription::tests::essai_reel_une_porte_tuee")
        .env("RECIF_ESSAI_TUE", banc.dossier.path())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let inscrite = jusqu_a(|| trouvee(banc.dossier.path()));
    tuee.kill().unwrap();
    tuee.wait().unwrap();
    println!("porte tuée, inscrite avant : {inscrite}");
    println!("trouvée juste après : {}", trouvee(banc.dossier.path()));
    thread::sleep(Duration::from_secs(1));
    println!("trouvée 1 s après : {}", trouvee(banc.dossier.path()));
    println!("fenêtres du shell après : {}", compter());
    assert!(inscrite);
}

fn compter() -> i32 {
    let fenetres = FenetresDuShell::ouvrir().unwrap();
    // SAFETY: lecture seule.
    unsafe { fenetres.0.Count() }.unwrap()
}

fn trouvee(dossier: &Path) -> bool {
    let fenetres = FenetresDuShell::ouvrir().unwrap();
    let lieu = variante(&Objet::nomme(dossier.as_os_str()).unwrap()).unwrap();
    let (vide, mut fenetre) = (VARIANT::default(), 0);
    // SAFETY: lecture seule ; variantes et poignée locales. L'objet absent se lit comme une erreur, la poignée compte.
    unsafe {
        let _ =
            (fenetres.0).FindWindowSW(&lieu, &vide, SWC_BROWSER, &mut fenetre, SWFO_INCLUDEPENDING);
    }
    fenetre != 0
}

fn afficher(dossier: &Path) -> (Result<()>, Duration) {
    let lieu = Objet::nomme(dossier.as_os_str()).unwrap();
    let element = Objet::nomme(dossier.join("b.txt").as_os_str()).unwrap();
    let debut = Instant::now();
    // SAFETY: listes vivantes, comme les donne Chromium.
    let ouvert = unsafe { SHOpenFolderAndSelectItems(lieu.liste(), Some(&[element.liste()]), 0) };
    (ouvert, debut.elapsed())
}

fn jusqu_a(condition: impl Fn() -> bool) -> bool {
    let debut = Instant::now();
    while !condition() {
        if debut.elapsed() > Duration::from_secs(5) {
            return false;
        }
        thread::sleep(Duration::from_millis(20));
    }
    true
}
