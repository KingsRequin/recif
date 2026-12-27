//! L'étage de chaque élément, et ce qui n'est jamais rendu.

use super::*;

#[test]
fn les_caches_suivent_l_option_les_proteges_jamais() {
    let voulue = recherche("a", Portee::Partout, &[]);
    let protege = attr::CACHE | attr::SYSTEME;
    for (voir_caches, attributs, vu) in [
        (false, attr::SYSTEME, true),
        (false, attr::CACHE, false),
        (false, protege, false),
        (true, attr::CACHE, true),
        (true, protege, false),
    ] {
        let etages = etages(&voulue, Path::new(DOSSIER), voir_caches);
        assert_eq!(
            endroit_de(&etages, r"E:\a", attributs).is_some(),
            vu,
            "{attributs}"
        );
    }
}

#[test]
fn la_corbeille_et_les_racines_ne_sont_jamais_rendues() {
    for texte in ["c", "*", "?:", r"\"] {
        let ignores = [
            r"C:",
            r"C:\$Recycle.Bin\S-1\c",
            r"C:\System Volume Information\c",
        ];
        verifier(texte, Portee::Partout, &[], &ignores);
    }
    // Ces mêmes mots trouvent les autres éléments.
    for texte in ["c", "*", r"\"] {
        verifier(texte, Portee::Partout, &[r"E:\c"], &[]);
    }
}

#[test]
fn les_enfants_directs_sont_au_dossier() {
    for dossier in [
        r"D:\",
        r"D:\Travail",
        r"D:\Travail\",
        r"\\?\D:\Travail",
        r"D:\Été (1) [x] !y & <z>",
        r"D:\target\release",
    ] {
        let etages = etages(&recherche("a", Portee::Ici, &[]), Path::new(dossier), false);
        assert_eq!(etages[0].requete, "", "{dossier}");
        let base = dossier.trim_start_matches(r"\\?\").trim_end_matches('\\');
        let rendu = |suite: &str| endroit_de(&etages, &format!(r"{base}\{suite}"), 0);
        assert_eq!(rendu("a"), None, "{dossier}");
        assert_eq!(rendu(r"a\"), None, "{dossier}");
        assert_eq!(rendu(r"b\a"), Some(Endroit::SousDossiers), "{dossier}");
        assert_eq!(rendu(r"b\c\a"), Some(Endroit::SousDossiers), "{dossier}");
        assert_eq!(endroit_de(&etages, r"E:\b\a", 0), None, "{dossier}");
    }
    // Un dossier voisin, au même début ou à un accent près, n'est pas le dossier montré.
    verifier(
        "a",
        Portee::Ici,
        &[],
        &[r"D:\Travail 2\b\a", r"D:\Trâvail\b\a"],
    );
}

#[test]
fn un_dossier_montre_deja_technique_n_a_pas_de_groupe_technique() {
    let ici = |dossier| etages(&recherche("a", Portee::Ici, &[]), Path::new(dossier), false);
    let etages = ici(r"C:\Windows\System32");
    assert_eq!(etages.len(), 2);
    let chemin = r"C:\Windows\System32\target\a";
    assert_eq!(endroit_de(&etages, chemin, 0), Some(Endroit::SousDossiers));
    assert_eq!(ici(r"C:\Windows").len(), 2);
    let etages = ici(r"C:\Users");
    let chemin = r"C:\Users\x\AppData\a";
    assert_eq!(endroit_de(&etages, chemin, 0), Some(Endroit::Technique));
}

#[test]
fn un_dossier_que_rien_ne_peut_ecrire_n_a_que_lui_meme() {
    let voulue = recherche("a", Portee::Ici, &[]);
    for dossier in ["", "Travail", r"\Travail", "D:"] {
        let etages = etages(&voulue, Path::new(dossier), false);
        assert_eq!(etages.len(), 1, "{dossier}");
        assert_eq!(etages[0].endroit, Endroit::Dossier);
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStringExt;
        let mut unites: Vec<u16> = r"D:\a".encode_utf16().collect();
        unites.push(0xD800);
        let casse = std::ffi::OsString::from_wide(&unites);
        assert_eq!(etages(&voulue, Path::new(&casse), false).len(), 1);
    }
}

#[test]
fn ce_qui_est_technique() {
    for chemin in [
        r"C:\Windows",
        r"c:\WINDOWS\notepad.exe",
        r"\\?\C:\Windows\notepad.exe",
        r"C:\Program Files\x",
        r"D:\Program Files (x86)\x",
        r"C:\ProgramData\x",
        r"C:\Users\x\AppData\Local",
        r"D:\projet\target\debug",
        r"D:\projet\.git\config",
        r"D:\projet\node_modules",
        r"\\serveur\partage\.git\config",
    ] {
        assert!(est_technique(Path::new(chemin)), "{chemin}");
    }
    for chemin in [
        r"C:\",
        r"C:\Users\x",
        r"D:\Sauvegarde\Windows\a",
        r"C:\Windows.old\a",
        r"D:\target2\a",
        r"D:\projet\.gitignore",
        r"\\serveur\Windows\a",
    ] {
        assert!(!est_technique(Path::new(chemin)), "{chemin}");
    }
}

#[test]
fn ce_qui_n_est_jamais_rendu() {
    for nom in ["$RECYCLE.BIN", "System Volume Information"] {
        assert!(est_a_jamais_exclu(nom), "{nom}");
    }
    assert!(!est_a_jamais_exclu("System"));
}
