//! La classe telle que COM l'appelle, sans la DLL : les paniques, les comptes de références, et ce que montre le menu.

use std::cell::{Cell, RefCell};
use std::fs;
use std::path::Path;
use std::ptr::null_mut;
use std::sync::{Mutex, MutexGuard, PoisonError};

use windows::Win32::Foundation::E_NOINTERFACE;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, IServiceProvider};
use windows::Win32::System::Ole::IObjectWithSite;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    ECS_ENABLED, ECS_HIDDEN, FOLDERID_ComputerFolder, IFolderView, IShellItem, IShellItemArray,
    KF_FLAG_DEFAULT, SHCreateItemFromParsingName, SHCreateShellItemArrayFromIDLists,
    SHCreateShellItemArrayFromShellItem, SHGetIDListFromObject, SHGetKnownFolderItem,
};
use windows::core::HSTRING;

use recif_core::assistants::Assistants;
use recif_lien::faux::RegistreFaux;
use recif_lien::reglages::{Reglages, Simples};

use super::*;
use fenetre::Fenetre;

#[path = "../tests/commun/fenetre.rs"]
mod fenetre;

thread_local! {
    static PANIQUER: Cell<bool> = const { Cell::new(false) };
    /// Les choix de l'essai ; sans eux, ceux du départ.
    static REGLAGES: RefCell<Option<RegistreFaux>> = const { RefCell::new(None) };
}

pub fn choix_de_l_essai(assistant: Assistant) -> Option<bool> {
    REGLAGES.with_borrow(|registre| {
        let registre = registre.as_ref()?;
        Some(Reglages(registre).montre(assistant).unwrap())
    })
}

pub fn paniquer_si_demande() {
    assert!(!PANIQUER.get(), "panique demandée par l'essai");
}

/// Un essai à la fois : ils partagent le compte des objets en vie. COM reste ouvert sur le fil de l'essai.
fn seul() -> MutexGuard<'static, ()> {
    static SEUL: Mutex<()> = Mutex::new(());
    let seul = SEUL.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: sans pointeur ; jamais rendu, le fil de l'essai finit avec lui.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.unwrap();
    seul
}

fn classe<T: Interface>(classe: &GUID) -> Result<T> {
    let mut rendu = null_mut();
    // SAFETY: pointeurs locaux ; l'interface rendue est celle demandée, et à nous.
    unsafe {
        DllGetClassObject(classe, &T::IID, &mut rendu).ok()?;
        Ok(T::from_raw(rendu))
    }
}

fn entree() -> IExplorerCommand {
    entree_de(Assistant::ClaudeCode)
}

fn entree_de(assistant: Assistant) -> IExplorerCommand {
    let fabrique: IClassFactory = classe(&classe_de(assistant)).unwrap();
    // SAFETY: appel ordinaire de COM.
    unsafe { fabrique.CreateInstance(None) }.unwrap()
}

fn element(chemin: &Path) -> IShellItem {
    // SAFETY: chaîne terminée par 0.
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(chemin), None) }.unwrap()
}

fn choix(elements: &[IShellItem]) -> IShellItemArray {
    // SAFETY: objets valides ; chaque liste d'identifiants vit jusqu'à la fin de l'essai, qui ne la rend pas.
    unsafe {
        let listes = elements.iter().map(|e| SHGetIDListFromObject(e).unwrap());
        let listes: Vec<_> = listes.map(<*mut ITEMIDLIST>::cast_const).collect();
        SHCreateShellItemArrayFromIDLists(&listes).unwrap()
    }
}

fn etat(entree: &IExplorerCommand, choix: Option<&IShellItemArray>) -> u32 {
    // SAFETY: appel ordinaire de COM.
    unsafe { entree.GetState(choix, false) }.unwrap()
}

#[test]
fn une_panique_devient_une_erreur() {
    let _seul = seul();
    let fabrique: IClassFactory = classe(&classe_de(Assistant::ClaudeCode)).unwrap();
    let entree = entree();
    let a_site: IObjectWithSite = entree.cast().unwrap();
    PANIQUER.set(true);
    // SAFETY: appels ordinaires de COM.
    let codes = unsafe {
        [
            classe::<IClassFactory>(&classe_de(Assistant::ClaudeCode)).err(),
            fabrique.LockServer(true).err(),
            entree.GetToolTip(None).err(),
            entree.GetCanonicalName().err(),
            entree.GetFlags().err(),
            entree.EnumSubCommands().err(),
            fabrique.CreateInstance::<_, IExplorerCommand>(None).err(),
            entree.GetTitle(None).err(),
            entree.GetIcon(None).err(),
            entree.GetState(None, true).err(),
            entree.Invoke(None, None).err(),
            a_site.SetSite(&fabrique).err(),
            a_site.GetSite::<IUnknown>().err(),
        ]
    };
    PANIQUER.set(false);
    let codes = codes.map(|erreur| erreur.map(|e| e.code()));
    assert_eq!(codes, [Some(E_UNEXPECTED); 13]);
    // L'objet sert encore après.
    assert_eq!(etat(&entree, None), ECS_HIDDEN.0 as u32);
}

#[test]
fn la_dll_peut_partir_quand_plus_rien_ne_vit() {
    let _seul = seul();
    assert_eq!(DllCanUnloadNow(), S_OK);
    // Dans le doute, elle reste.
    PANIQUER.set(true);
    let en_panique = DllCanUnloadNow();
    PANIQUER.set(false);
    assert_eq!(en_panique, S_FALSE);
    let fabrique: IClassFactory = classe(&classe_de(Assistant::ClaudeCode)).unwrap();
    assert_eq!(DllCanUnloadNow(), S_FALSE);
    let entree = entree();
    drop(fabrique);
    assert_eq!(DllCanUnloadNow(), S_FALSE);
    let encore = entree.clone();
    drop(entree);
    assert_eq!(DllCanUnloadNow(), S_FALSE);
    drop(encore);
    assert_eq!(DllCanUnloadNow(), S_OK);

    // Le verrou de Windows compte aussi, et un refus ne laisse rien en vie.
    let fabrique: IClassFactory = classe(&classe_de(Assistant::ClaudeCode)).unwrap();
    // SAFETY: appels ordinaires de COM.
    unsafe {
        fabrique.LockServer(true).unwrap();
        let refus = fabrique.CreateInstance::<_, IFolderView>(None);
        assert_eq!(refus.unwrap_err().code(), E_NOINTERFACE);
        let englobe = fabrique.CreateInstance::<_, IUnknown>(&fabrique);
        assert_eq!(englobe.unwrap_err().code(), CLASS_E_NOAGGREGATION);
    }
    drop(fabrique);
    assert_eq!(DllCanUnloadNow(), S_FALSE);
    let fabrique: IClassFactory = classe(&classe_de(Assistant::ClaudeCode)).unwrap();
    // SAFETY: appel ordinaire de COM.
    unsafe { fabrique.LockServer(false) }.unwrap();
    drop(fabrique);
    assert_eq!(DllCanUnloadNow(), S_OK);
}

#[test]
fn une_autre_classe_est_refusee() {
    let _seul = seul();
    let refus = classe::<IClassFactory>(&GUID::zeroed()).unwrap_err();
    assert_eq!(refus.code(), CLASS_E_CLASSNOTAVAILABLE);
    // SAFETY: les pointeurs nuls sont ce qui s'essaie.
    let nuls = unsafe {
        DllGetClassObject(
            &classe_de(Assistant::ClaudeCode),
            &IClassFactory::IID,
            null_mut(),
        )
    };
    assert_eq!(nuls, E_POINTER);
    assert_eq!(DllCanUnloadNow(), S_OK);
}

#[test]
fn l_entree_ne_se_montre_que_sur_un_seul_dossier() {
    let _seul = seul();
    let racine = tempfile::tempdir().unwrap();
    let (a, b) = (racine.path().join("a"), racine.path().join("b"));
    fs::create_dir(&a).unwrap();
    fs::create_dir(&b).unwrap();
    let texte = racine.path().join("texte.txt");
    fs::write(&texte, "texte").unwrap();
    // Une archive vide : la fin de répertoire seule.
    let archive = racine.path().join("archive.zip");
    let mut fin = b"PK\x05\x06".to_vec();
    fin.resize(22, 0);
    fs::write(&archive, fin).unwrap();
    let disque = racine.path().ancestors().last().unwrap();
    // SAFETY: appel sans pointeur ; un élément que rien n'attache au disque.
    let ce_pc: IShellItem =
        unsafe { SHGetKnownFolderItem(&FOLDERID_ComputerFolder, KF_FLAG_DEFAULT, None) }.unwrap();

    let entree = entree();
    let (montree, cachee) = (ECS_ENABLED.0 as u32, ECS_HIDDEN.0 as u32);
    for (cas, elements, attendu) in [
        ("un dossier", vec![element(&a)], montree),
        ("un disque", vec![element(disque)], montree),
        ("deux dossiers", vec![element(&a), element(&b)], cachee),
        ("un fichier", vec![element(&texte)], cachee),
        ("une archive", vec![element(&archive)], cachee),
        ("ce PC", vec![ce_pc.clone()], cachee),
    ] {
        let choisis = choix(&elements);
        assert_eq!(etat(&entree, Some(&choisis)), attendu, "{cas}");
        if attendu == cachee {
            // SAFETY: appel ordinaire de COM.
            let refus = unsafe { entree.Invoke(&choisis, None) };
            assert_eq!(refus.unwrap_err().code().0, 0x8007_0057_u32 as i32, "{cas}");
        }
    }

    // Sans choix : le dossier que montre la fenêtre, s'il y en a une.
    assert_eq!(etat(&entree, None), cachee);
    let a_site: IObjectWithSite = entree.cast().unwrap();
    for (montre, attendu) in [(element(&a), montree), (ce_pc, cachee)] {
        let fenetre: IServiceProvider = Fenetre(montre).into();
        // SAFETY: appels ordinaires de COM.
        unsafe {
            a_site.SetSite(&fenetre).unwrap();
            assert_eq!(
                a_site.GetSite::<IUnknown>().unwrap(),
                fenetre.cast().unwrap()
            );
        }
        assert_eq!(etat(&entree, None), attendu);
    }
    // Un choix l'emporte sur la fenêtre, et la fenêtre partie s'oublie.
    // SAFETY: appels ordinaires de COM.
    let un: IShellItemArray = unsafe { SHCreateShellItemArrayFromShellItem(&element(&a)) }.unwrap();
    assert_eq!(etat(&entree, Some(&un)), montree);
    // SAFETY: de même.
    unsafe { a_site.SetSite(None) }.unwrap();
    assert_eq!(etat(&entree, None), cachee);
}

/// Les quatre combinaisons, relues à chaque clic droit par les mêmes objets.
#[test]
fn chaque_entree_suit_le_choix_de_l_utilisateur() {
    let _seul = seul();
    let racine = tempfile::tempdir().unwrap();
    let dossier = choix(&[element(racine.path())]);
    let entrees = Assistant::TOUS.map(|assistant| (assistant, entree_de(assistant)));
    let montrees = || {
        let montree = |entree| etat(entree, Some(&dossier)) == ECS_ENABLED.0 as u32;
        Assistants {
            claude_code: montree(&entrees[0].1),
            codex: montree(&entrees[1].1),
        }
    };
    // SAFETY: appels ordinaires de COM.
    let classes = entrees
        .each_ref()
        .map(|(_, e)| unsafe { e.GetCanonicalName() }.unwrap());
    assert_eq!(classes, Assistant::TOUS.map(classe_de));
    assert_ne!(classes[0], classes[1]);

    assert_eq!(montrees(), Assistants::TOUS);
    for (claude_code, codex) in [(true, true), (true, false), (false, true), (false, false)] {
        let registre = RegistreFaux::default();
        let voulus = Assistants { claude_code, codex };
        for assistant in Assistant::TOUS {
            recif_lien::clic_droit::ClicDroit {
                classes: &registre,
                reglages: Reglages(&registre),
                dossier: racine.path(),
            }
            .choisir(assistant, voulus.a(assistant))
            .unwrap();
        }
        REGLAGES.set(Some(registre));
        assert_eq!(montrees(), voulus);
    }
    // Voulu, mais pas installé.
    let registre = RegistreFaux::default();
    let clic = recif_lien::clic_droit::ClicDroit {
        classes: &registre,
        reglages: Reglages(&registre),
        dossier: racine.path(),
    };
    clic.placer(Assistant::Codex, Simples::Aucune, false)
        .unwrap();
    REGLAGES.set(Some(registre));
    let installes = Assistants::TOUS.avec(Assistant::Codex, false);
    assert_eq!(montrees(), installes);
    REGLAGES.set(None);
}
