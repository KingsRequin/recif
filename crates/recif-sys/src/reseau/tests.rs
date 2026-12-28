use super::*;
use windows::Win32::Storage::FileSystem::{STYPE_IPC, STYPE_PRINTQ};

#[test]
fn seuls_les_ordinateurs_du_dossier_reseau() {
    for chemin in [r"\\serveur", r"\\boite.local", r"\\ma-box"] {
        assert!(est_ordinateur(Path::new(chemin)));
    }
    for chemin in [
        r"::{ordinateur}",
        r"C:\",
        r"\\",
        r"\\.",
        r"\\..",
        r"\\?",
        r"\\?\UNC\serveur",
        r"\\serveur\disque",
        r"\\serveur/disque",
        r"\\serveur@80",
        "\\\\serveur\0autre",
    ] {
        assert!(partages(Path::new(chemin)).is_err());
        assert!(!est_ordinateur(Path::new(chemin)));
    }
}

#[test]
fn uniquement_les_disques_publics_sous_le_meme_ordinateur() {
    let visible = |genre, nom: &str| disque_visible(genre, OsStr::new(nom));
    assert!(visible(STYPE_DISKTREE, "Photos d’été"));
    for genre in [STYPE_IPC, STYPE_PRINTQ, STYPE_SPECIAL] {
        assert!(!visible(genre, "Photos"));
    }
    for nom in [
        "",
        "C$",
        "secret$",
        ".",
        "..",
        "C:",
        r"\\autre\disque",
        "a/b",
        r"a\b",
    ] {
        assert!(!visible(STYPE_DISKTREE, nom));
    }
}

#[test]
fn les_raccourcis_ne_retiennent_que_des_dossiers_sur_un_partage() {
    for chemin in [r"\\boite\Photos", r"\\boite\Photos\été"] {
        assert!(sur_un_partage(Path::new(chemin)));
    }
    for chemin in [
        r"C:\Photos",
        r"\\boite",
        r"\\boite\C$",
        r"\\boite\d\..\C$",
        r"\\?\C:\Photos",
    ] {
        assert!(!sur_un_partage(Path::new(chemin)));
    }
}

#[test]
#[ignore = "lit le réseau de Windows et les disques de la box choisie"]
fn disques_du_reseau() {
    let cible = std::env::var_os("RECIF_ESSAI_BOX").expect("choisir la box à essayer");
    let machines = ordinateurs().unwrap();
    eprintln!("Ordinateurs trouvés : {}", machines.len());
    let machine = machines
        .iter()
        .find(|p| p.as_os_str().eq_ignore_ascii_case(&cible))
        .expect("box absente");
    let disques = partages(machine).unwrap();
    eprintln!("Disques visibles : {}", disques.len());
    assert!(!disques.is_empty());
    assert!(disques.iter().all(|p| sur_un_partage(p)));
    eprintln!("Raccourcis : {}", raccourcis().unwrap().len());
}
