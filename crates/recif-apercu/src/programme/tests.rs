//! La fiche d'un programme et les raccourcis : lus, jamais lancés.

use std::fs;

use windows::Win32::UI::Shell::{EXP_DARWIN_ID_SIG, EXP_DARWIN_LINK};

use super::*;
use crate::com::ComDuFil;

#[test]
fn fiche_d_un_programme_de_windows() {
    let windows = std::env::var_os("SystemRoot").unwrap();
    let fiche = fiche_programme(&Path::new(&windows).join(r"System32\notepad.exe")).unwrap();
    assert!(fiche.editeur.unwrap().contains("Microsoft"));
    let version = fiche.version.unwrap();
    // À un exécutable sans manifeste, comme celui des essais, Windows dit « 6.2 » pour les
    // siens ; `recif.exe` déclare Windows 10 et lit « 10.0 ». La suite est la même.
    let nombres: Vec<u32> = version.split('.').map(|n| n.parse().unwrap()).collect();
    assert!(nombres.len() == 4 && nombres[2] >= 10_000, "{version}");
    assert!(fiche.produit.is_some() && fiche.description.is_some());
}

#[test]
fn exe_sans_version() {
    let dossier = tempfile::tempdir().unwrap();
    let exe = dossier.path().join("x.exe");
    fs::write(&exe, [0; 1024]).unwrap();
    assert_eq!(fiche_programme(&exe), None);
    assert_eq!(fiche_programme(&dossier.path().join("absent.exe")), None);
}

#[test]
fn une_valeur_binaire_a_sa_longueur_en_octets() {
    let windows = std::env::var_os("SystemRoot").unwrap();
    let ressource = Ressource::lire(&Path::new(&windows).join(r"System32\notepad.exe")).unwrap();
    let mots = |nom| ressource.binaire(nom).unwrap().len();
    assert_eq!(2 * mots(r"\"), size_of::<VS_FIXEDFILEINFO>());
    // Une langue et sa page de code.
    assert_eq!(mots(r"\VarFileInfo\Translation"), 2);
}

#[test]
fn une_version_s_ecrit_sans_zero_de_trop() {
    assert_eq!(numero(0, 0), None);
    assert_eq!(numero(1, 0).unwrap(), "0.1.0");
    assert_eq!(
        numero(10 << 16, (26100 << 16) | 7019).unwrap(),
        "10.0.26100.7019"
    );
}

#[test]
fn une_valeur_tient_sur_une_ligne() {
    assert_eq!(
        propre("  Éditeur\r\n  d'essai \0 reste"),
        Some("Éditeur d'essai".into())
    );
    assert_eq!(propre(" \0"), None);
    assert_eq!(
        propre(&"a".repeat(5000)).unwrap().chars().count(),
        VALEUR_MAX
    );
}

#[test]
fn raccourci_cree_puis_lu() {
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let t = fs::canonicalize(dossier.path()).unwrap();
    let t = Path::new(t.to_str().unwrap().trim_start_matches(r"\\?\"));
    let (lien, cible) = (t.join("lien.lnk"), t.join("cible.txt"));
    fs::write(&cible, "x").unwrap();
    creer_raccourci(&lien, &cible).unwrap();
    let lu = lire_raccourci(&lien).unwrap();
    assert_eq!(lu.cible.as_deref(), Some(cible.as_path()));
    assert_eq!(lu.adresse, None);
    // La cible partie, il se lit pareil : rien ne la cherche.
    fs::remove_file(&cible).unwrap();
    assert_eq!(lire_raccourci(&lien).unwrap(), lu);
}

/// Un raccourci annoncé par un installateur (MSI) : son chemin est celui de son icône.
#[test]
fn raccourci_d_un_installateur_sans_cible() {
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let (lien, icone) = (dossier.path().join("a.lnk"), dossier.path().join("a.exe"));
    let poser = |annonce: bool| {
        let raccourci = nouveau_lien().unwrap();
        let donnees: IShellLinkDataList = raccourci.cast().unwrap();
        // SAFETY: interfaces valides ; chemins en UTF-16 terminés, vivants pendant les appels.
        unsafe {
            raccourci
                .SetPath(&HSTRING::from(icone.as_os_str()))
                .unwrap();
            if annonce {
                let mut bloc = EXP_DARWIN_LINK::default();
                bloc.dbh.cbSize = size_of::<EXP_DARWIN_LINK>() as u32;
                bloc.dbh.dwSignature = EXP_DARWIN_ID_SIG;
                donnees.AddDataBlock((&raw const bloc).cast()).unwrap();
                let drapeaux = donnees.GetFlags().unwrap() | SLDF_HAS_DARWINID.0 as u32;
                donnees.SetFlags(drapeaux).unwrap();
            }
            let fichier: IPersistFile = raccourci.cast().unwrap();
            fichier
                .Save(&HSTRING::from(lien.as_os_str()), false)
                .unwrap();
        }
        let annonce = est_annonce(&charger(&lien).unwrap()).unwrap();
        (annonce, lire_raccourci(&lien).unwrap().cible)
    };
    assert_eq!(poser(false), (false, Some(icone.clone())));
    assert_eq!(poser(true), (true, None));
}

#[test]
fn raccourci_internet() {
    let dossier = tempfile::tempdir().unwrap();
    let url = dossier.path().join("site.url");
    let adresse = |contenu: &str| {
        fs::write(&url, contenu).unwrap();
        lire_raccourci(&url).map(|r| r.adresse)
    };
    let attendue = Ok(Some("https://exemple.fr".to_owned()));
    assert_eq!(
        adresse("[InternetShortcut]\r\nURL=https://exemple.fr\r\n"),
        attendue
    );
    // Une autre section ne compte pas, la casse non plus.
    let autre =
        "[Autre]\nURL=https://autre.fr\n[internetshortcut]\nIDList=\nurl = https://exemple.fr\n";
    assert_eq!(adresse(autre), attendue);
    assert_eq!(adresse("[InternetShortcut]\nURL=\n"), Err(Echec::Illisible));
    assert_eq!(adresse("URL=https://exemple.fr"), Err(Echec::Illisible));
}

#[test]
fn raccourci_casse_dit_illisible() {
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let lien = dossier.path().join("x.lnk");
    fs::write(&lien, b"vingt octets au plus").unwrap();
    assert_eq!(lire_raccourci(&lien), Err(Echec::Illisible));
}
