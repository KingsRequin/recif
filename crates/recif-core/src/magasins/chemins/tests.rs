use std::path::Path;

use super::*;

#[test]
fn un_chemin_entier_se_remet_comme_windows_l_ecrit() {
    for (ecrit, attendu) in [
        (r"D:\Jeux\Phare", r"D:\Jeux\Phare"),
        ("d:/jeux/phare/", r"D:\jeux\phare"),
        (r#" "D:\Jeux\Phare\\" "#, r"D:\Jeux\Phare"),
        (r"D:\\Jeux\\Phare", r"D:\Jeux\Phare"),
        // Windows ôte lui-même les points et les espaces à la fin d'un nom.
        (r"D:\Jeux\Le Phare. \bin", r"D:\Jeux\Le Phare\bin"),
        (r"D:\Jeux\Été à l'île (™)", r"D:\Jeux\Été à l'île (™)"),
        (r"D:\", r"D:\"),
        // Mais pas les autres espaces : ce serait un autre dossier.
        ("D:\\Jeux\\Phare\u{a0}", "D:\\Jeux\\Phare\u{a0}"),
    ] {
        assert_eq!(
            chemin_entier(ecrit).as_deref().map(Path::as_os_str),
            Some(attendu.as_ref()),
            "{ecrit}"
        );
    }
}

#[test]
fn un_chemin_douteux_est_refuse() {
    let long = format!(r"D:\{}", r"a\".repeat(40_000));
    let nom_long = format!(r"D:\{}", "a".repeat(256));
    for refuse in [
        "",
        "Phare",
        r"Jeux\Phare",
        r"\Jeux\Phare",
        "D:",
        "D:Phare",
        "É:\\Phare",
        r"D:\Jeux\..\Windows",
        r"D:\Jeux\.. \Windows",
        r"D:\Jeux\.\Phare",
        r"D:\Jeux\...\Phare",
        r"\\serveur\partage\Phare",
        "//serveur/partage/Phare",
        r"\\?\D:\Jeux\Phare",
        r"\\.\D:\Jeux\Phare",
        r"\??\D:\Jeux\Phare",
        r"D:\Jeux\Phare:flux",
        r"D:\Jeux\Ph*re",
        "D:\\Jeux\\Phare\nautre",
        "D:\\Jeux\\Phare\0",
        "D:\\Jeux\\\"Phare\" /x",
        r"D:\Jeux\NUL",
        "steam://run/1",
        &long,
        &nom_long,
    ] {
        assert_eq!(chemin_entier(refuse), None, "{refuse:.60}");
    }
}

#[test]
fn la_racine_d_un_disque_n_est_pas_un_jeu() {
    assert_eq!(dossier_de_jeu(r"D:\"), None);
    assert_eq!(dossier_de_jeu("d:/"), None);
    assert_eq!(dossier_de_jeu(r"D:\Phare"), Some(r"D:\Phare".into()));
}

#[test]
fn un_chemin_relatif_ne_sort_pas() {
    assert_eq!(chemin_relatif("Jeux"), Some("Jeux".into()));
    assert_eq!(chemin_relatif(r"\Jeux/Phare\"), Some(r"Jeux\Phare".into()));
    for refuse in [
        "",
        r"\",
        "..",
        r"Jeux\..\..\Windows",
        r"D:\Jeux",
        "D:",
        r"\\?\Jeux",
    ] {
        assert_eq!(chemin_relatif(refuse), None, "{refuse}");
    }
}

#[test]
fn un_nom_simple_n_a_pas_de_barre() {
    assert_eq!(nom_simple("Le Phare"), Some("Le Phare"));
    assert_eq!(nom_simple("Le Phare..."), Some("Le Phare"));
    for refuse in [
        "",
        " ",
        ".",
        "..",
        ".. ",
        r"..\Phare",
        "a/b",
        r"a\b",
        r"D:\Phare",
        "D:",
        "AUX",
        "a\0b",
    ] {
        assert_eq!(nom_simple(refuse), None, "{refuse:?}");
    }
}
