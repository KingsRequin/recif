//! Le clic, par la vraie DLL et une fausse porte.

use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::Path;
use std::time::{Duration, Instant};
use std::{fs, thread};

use recif_core::assistants::Assistant;
use recif_lien::assistants;
use windows::Win32::Foundation::S_FALSE;

use commun::{Dll, choix, texte};

mod commun;

#[test]
fn le_clic_lance_la_porte_dans_le_dossier() {
    for assistant in Assistant::TOUS {
        le_clic_lance_la_porte(assistant);
    }
}

fn le_clic_lance_la_porte(assistant: Assistant) {
    let dll = Dll::posee();
    let entree = dll.entree(assistant);
    assert_eq!(dll.peut_partir(), S_FALSE);
    // Chargée, elle ne se supprime pas, mais se déplace : la désinstallation en a besoin (`recif_lien::paquets`).
    let posee = dll.dossier.path().join("recif-menu-essai.dll");
    assert!(fs::remove_file(&posee).is_err());
    fs::rename(&posee, posee.with_extension("ailleurs")).unwrap();
    fs::rename(posee.with_extension("ailleurs"), &posee).unwrap();
    // SAFETY: appels ordinaires de COM.
    unsafe {
        assert_eq!(texte(entree.GetTitle(None).unwrap()), assistant.titre());
        let icone = texte(entree.GetIcon(None).unwrap());
        assert_eq!(icone, assistants::icone(&dll.porte()));
    }

    let racine = tempfile::tempdir().unwrap();
    // Windows rend les noms entiers ; le dossier temporaire peut se dire en noms courts.
    let entier = fs::canonicalize(racine.path()).unwrap();
    let entier = Path::new(entier.to_str().unwrap().trim_start_matches(r"\\?\"));
    let mut dossiers = vec![entier.ancestors().last().unwrap().to_owned()];
    for nom in [
        "a b",
        "a;b & calc",
        "100%",
        "%USERNAME%",
        "Été ça",
        "-d",
        "a^b, c",
    ] {
        let dossier = entier.join(nom);
        fs::create_dir(&dossier).unwrap();
        dossiers.push(dossier);
    }
    for dossier in &dossiers {
        // SAFETY: appel ordinaire de COM.
        unsafe { entree.Invoke(&choix(dossier), None) }.unwrap();
        let attendue = assistants::commande(assistant, &dll.porte(), dossier.as_os_str());
        assert_eq!(dll.ligne(), attendue);
    }
    // Un nom hors Unicode garde ses unités.
    let casse: Vec<u16> = OsStr::new("a").encode_wide().chain([0xD800]).collect();
    let casse = entier.join(OsString::from_wide(&casse));
    fs::create_dir(&casse).unwrap();
    // SAFETY: appel ordinaire de COM.
    unsafe { entree.Invoke(&choix(&casse), None) }.unwrap();
    assert_eq!(
        dll.ligne(),
        assistants::commande(assistant, &dll.porte(), casse.as_os_str())
    );

    // Sans porte : une erreur, rien d'autre.
    let limite = Instant::now() + Duration::from_secs(60);
    let ailleurs = dll.dossier.path().join("ailleurs.exe");
    while fs::rename(dll.porte(), &ailleurs).is_err() {
        assert!(Instant::now() < limite, "la fausse porte ne finit pas");
        thread::sleep(Duration::from_millis(5));
    }
    // SAFETY: appel ordinaire de COM.
    assert!(unsafe { entree.Invoke(&choix(&dossiers[1]), None) }.is_err());
    fs::rename(&ailleurs, dll.porte()).unwrap();

    drop(entree);
    dll.enlever();
}
