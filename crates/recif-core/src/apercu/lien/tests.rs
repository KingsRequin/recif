use super::*;

const DOCUMENT: &str = r"E:\x\lisez-moi.md";

fn cible(lien: &str) -> Option<Lien> {
    cible_du_lien(Path::new(DOCUMENT), lien)
}

fn ouvrir(chemin: &str) -> Option<Lien> {
    Some(Lien::Ouvrir(chemin.into()))
}

fn montrer(chemin: &str) -> Option<Lien> {
    Some(Lien::Montrer(chemin.into()))
}

#[test]
fn adresses_web_et_courriel() {
    for lien in [
        "https://exemple.fr/a?b=c#d",
        "HTTP://exemple.fr",
        "mailto:a@exemple.fr",
    ] {
        assert_eq!(cible(lien), Some(Lien::Adresse(lien.into())));
    }
}

#[test]
fn autres_protocoles_ignores() {
    for lien in [
        "file:///C:/Windows/System32/calc.exe",
        "javascript:alert(1)",
        "ms-settings:display",
        "search-ms:query=x",
        r"C:\Windows\System32\calc.exe",
        "c:calc.exe",
        "guide.md:flux",
        "guide.md%3Aflux",
        "https:exemple.fr",
    ] {
        assert_eq!(cible(lien), None, "{lien}");
    }
}

#[test]
fn chemins_absolus_et_autres_ordinateurs_ignores() {
    // Un chemin UNC enverrait les identifiants de Windows à un serveur choisi par le fichier.
    for lien in [
        r"\\serveur\partage\a.md",
        "//serveur/partage/a.md",
        "/a.md",
        "%5C%5Cserveur%5Cpartage%5Ca.md",
        "",
        "#ancre",
        "?q",
    ] {
        assert_eq!(cible(lien), None, "{lien}");
    }
}

#[test]
fn documents_relatifs_ouverts() {
    assert_eq!(cible("docs/guide.md"), ouvrir(r"E:\x\docs\guide.md"));
    assert_eq!(
        cible("./docs/guide.md#debut"),
        ouvrir(r"E:\x\docs\guide.md")
    );
    assert_eq!(
        cible("../photo%20d'%C3%A9t%C3%A9.jpg"),
        ouvrir(r"E:\photo d'été.jpg")
    );
    assert_eq!(cible("plan.pdf"), ouvrir(r"E:\x\plan.pdf"));
    assert_eq!(cible("../../../a.md"), None, "au-dessus de la racine");
}

#[test]
fn programmes_et_scripts_montres_jamais_ouverts() {
    for nom in [
        "installer.exe",
        "a.EXE",
        "a.bat",
        "a.cmd",
        "a.ps1",
        "a.lnk",
        "a.msi",
        "a.com",
        "a.scr",
        "a.pif",
        "a.vbs",
        "a.js",
        "a.jse",
        "a.wsf",
        "a.hta",
        "a.reg",
        "a.cpl",
        "a.url",
        "a.py",
        "a.jar",
        "a.chm",
        "a.html",
        "a.docm",
        ".docm",
        ".xls",
        "a.xlsm",
        "a.iso",
        "a.zip",
        "sans-extension",
    ] {
        assert_eq!(cible(nom), montrer(&format!(r"E:\x\{nom}")), "{nom}");
    }
}

#[test]
fn points_et_espaces_de_fin_ne_cachent_pas_un_programme() {
    // Windows les retire à l'ouverture : « a.exe. » est « a.exe ».
    assert_eq!(cible("a.exe."), montrer(r"E:\x\a.exe"));
    assert_eq!(cible("a.exe%20"), montrer(r"E:\x\a.exe"));
    assert_eq!(cible("a.md%00.exe"), None);
}

#[test]
fn peripheriques_ignores() {
    for nom in ["nul", "CON.txt", "com1.md", "LPT9"] {
        assert_eq!(cible(nom), None, "{nom}");
    }
    assert_eq!(cible("comte.md"), ouvrir(r"E:\x\comte.md"));
}

#[test]
fn dossier_montre() {
    assert_eq!(cible("docs/"), montrer(r"E:\x\docs"));
    assert_eq!(cible("."), None);
}

#[test]
fn une_adresse_part_sans_guillemet_ni_espace() {
    // Windows en ferait des arguments du navigateur.
    assert_eq!(
        cible("https://x\" --option <a>\\\u{7}é%20"),
        Some(Lien::Adresse(
            "https://x%22%20--option%20%3Ca%3E%5C%07é%20".into()
        ))
    );
    assert_eq!(cible("a\u{7}.md"), None, "un chemin n'en a pas");
}

#[test]
fn seule_une_adresse_du_web_ou_de_courriel_se_suit() {
    let suivie = |adresse| adresse_suivie(adresse);
    assert_eq!(
        suivie("https://exemple.fr/a b").unwrap(),
        "https://exemple.fr/a%20b"
    );
    assert_eq!(
        suivie("MAILTO:a@exemple.fr").unwrap(),
        "MAILTO:a@exemple.fr"
    );
    for autre in [
        "steam://rungameid/1",
        "file:///C:/a.exe",
        r"C:\a.exe",
        "exemple.fr",
        "",
    ] {
        assert_eq!(suivie(autre), None, "{autre}");
    }
}

/// Ouvert, un `.reg` proposerait de changer le Registre : un clic ne fait que le montrer.
#[test]
fn un_fichier_du_registre_ne_s_ouvre_pas_d_un_clic() {
    let document = Path::new(r"C:\Essai\lisez-moi.md");
    assert_eq!(
        cible_du_lien(document, "reglage.reg"),
        Some(Lien::Montrer(r"C:\Essai\reglage.reg".into()))
    );
}
