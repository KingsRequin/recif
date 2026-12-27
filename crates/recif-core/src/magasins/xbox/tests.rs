use super::super::DOSSIERS_MAX;
use super::super::tests::{tronque_partout, utf16};
use super::super::{Lancement, LogicielXbox, Magasin, TAILLE_MAX, XML_MAX};
use super::*;

pub(in super::super) const DESCRIPTION: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<Game configVersion="1">
  <Identity Name="Studio.LePhare" Publisher="CN=Studio d'essai, C=FR" Version="1.0.0.0" />
  <ExecutableList>
    <Executable Name="console.exe" TargetDeviceFamily="Scarlett" Id="Console" />
    <Executable Name="outil.exe" TargetDeviceFamily="PC" Id="Outil" IsDevOnly="true" />
    <Executable Name="gamelaunchhelper.exe" TargetDeviceFamily="PC" Id="Phare" />
    <Executable Name="bin\phare.exe" TargetDeviceFamily="PC" Id="Second" />
  </ExecutableList>
  <ShellVisuals DefaultDisplayName="Le Phare &amp; l'Île" StoreLogo="logo.png" />
</Game>
"#;

const DOSSIER: &str = r"D:\XboxGames\Le Phare";

fn lire(texte: &str) -> Result<Jeu, Raison> {
    jeu(texte.as_bytes(), Path::new(DOSSIER))
}

fn remplace(ancien: &str, nouveau: &str) -> Result<Jeu, Raison> {
    assert!(DESCRIPTION.contains(ancien), "{ancien}");
    lire(&DESCRIPTION.replace(ancien, nouveau))
}

/// Un `.GamingRoot` qui annonce ce nombre de dossiers et contient ceux-ci.
pub(in super::super) fn racine(nombre: u32, dossiers: &[&str]) -> Vec<u8> {
    let mut octets = b"RGBX".to_vec();
    octets.extend(nombre.to_le_bytes());
    for dossier in dossiers {
        let unites = dossier.encode_utf16().chain([0]);
        octets.extend(unites.flat_map(u16::to_le_bytes));
    }
    octets
}

fn lus(octets: &[u8]) -> (Vec<PathBuf>, Vec<Raison>) {
    dossiers_de_jeux(Some(octets), Path::new(r"D:\"))
}

#[test]
fn un_jeu_installe() {
    let logiciel =
        LogicielXbox::lire("Studio.LePhare", "CN=Studio d'essai, C=FR", "Phare").unwrap();
    assert_eq!(
        lire(DESCRIPTION),
        Ok(Jeu {
            source: Magasin::Xbox,
            id: logiciel.famille().into(),
            nom: "Le Phare & l'Île".into(),
            dossier: DOSSIER.into(),
            lancement: Lancement::Xbox(logiciel),
            // `gamelaunchhelper.exe` est le même pour tous les jeux.
            programme: None,
            a_mettre_a_jour: false,
        })
    );
}

#[test]
fn le_programme_du_jeu_est_sous_content() {
    let lu = remplace("gamelaunchhelper.exe", r"bin\phare.exe").unwrap();
    let attendu = Path::new(DOSSIER).join(r"Content\bin\phare.exe");
    assert_eq!(lu.programme, Some(attendu));
    for douteux in [r"..\..\autre.exe", r"C:\autre.exe", "phare.dll"] {
        let lu = remplace("gamelaunchhelper.exe", douteux).unwrap();
        assert_eq!(lu.programme, None, "{douteux}");
    }
}

#[test]
fn un_nom_traduit_ailleurs_laisse_celui_du_dossier() {
    let lu = remplace("Le Phare &amp; l'Île", "ms-resource:NomDuJeu");
    assert_eq!(lu.unwrap().nom, "Le Phare");
}

#[test]
fn un_programme_sans_identifiant_a_celui_de_microsoft() {
    let logiciel = LogicielXbox::lire("Studio.LePhare", "CN=Studio d'essai, C=FR", "Game");
    let lu = remplace(" Id=\"Phare\"", "").unwrap();
    assert_eq!(lu.lancement, Lancement::Xbox(logiciel.unwrap()));
}

#[test]
fn un_champ_absent_ou_refuse() {
    let manque = |champ| Err(Raison::Manque(champ));
    assert_eq!(remplace("<Identity ", "<Autre "), manque("Identity"));
    assert_eq!(remplace(" Name=\"Studio.LePhare\"", ""), manque("Identity"));
    assert_eq!(
        remplace("Publisher=\"CN=Studio d'essai, C=FR\"", ""),
        manque("Identity")
    );
    assert_eq!(remplace("\"PC\"", "\"XboxOne\""), manque("Executable"));
    let refuse = Err(Raison::Refuse("Identity"));
    assert_eq!(remplace("Studio.LePhare", "Studio!Le Phare"), refuse);
    assert_eq!(remplace("\"Phare\"", "\"Phare&quot; /x\""), refuse);
}

#[test]
fn un_fichier_abime_n_est_pas_un_jeu() {
    for texte in [
        "",
        "<Game>",
        "{}",
        "\0\0",
        "<!DOCTYPE a [<!ENTITY b \"c\">]><a>&b;</a>",
    ] {
        assert_eq!(lire(texte), Err(Raison::Illisible), "{texte}");
    }
    // Lire du XML forgé prend un temps qui croît comme le carré de sa taille.
    assert_eq!(lire(&" ".repeat(XML_MAX + 1)), Err(Raison::TropGros));
    // Autant d'imbrications qu'un fichier peut en contenir : la pile tient.
    let n = XML_MAX / 7;
    let imbrique = format!("{}{}", "<a>".repeat(n), "</a>".repeat(n));
    assert_eq!(lire(&imbrique), Err(Raison::Manque("Identity")));
}

#[test]
fn une_description_coupee_n_importe_ou() {
    let lire = |octets: &[u8]| jeu(octets, Path::new(DOSSIER));
    tronque_partout(DESCRIPTION.as_bytes(), lire);
    tronque_partout(&utf16(DESCRIPTION), lire);
}

#[test]
fn les_dossiers_d_un_disque() {
    let (dossiers, ecarts) = lus(&racine(2, &["Jeux", r"Autres\Xbox"]));
    assert_eq!(dossiers, [r"D:\Jeux", r"D:\Autres\Xbox"].map(PathBuf::from));
    assert_eq!(ecarts, []);
    // Rien de plus que le nombre annoncé.
    assert_eq!(
        lus(&racine(1, &["Jeux", "Reste"])).0,
        [PathBuf::from(r"D:\Jeux")]
    );
    // Sans fichier, le dossier de départ de Xbox.
    let (dossiers, ecarts) = dossiers_de_jeux(None, Path::new(r"E:\"));
    assert_eq!(dossiers, [PathBuf::from(r"E:\XboxGames")]);
    assert_eq!(ecarts, []);
}

#[test]
fn un_dossier_douteux_n_ecarte_que_lui() {
    let refuse = Raison::Refuse(".GamingRoot");
    let (dossiers, ecarts) = lus(&racine(4, &["Jeux", r"..\Windows", r"C:\Windows", ""]));
    assert_eq!(dossiers, [PathBuf::from(r"D:\Jeux")]);
    assert_eq!(ecarts, [refuse; 3]);
    // Un nombre fou ne fait rien attendre ni réserver.
    let (dossiers, ecarts) = lus(&racine(u32::MAX, &["Jeux"]));
    assert_eq!(dossiers, [PathBuf::from(r"D:\Jeux")]);
    assert_eq!(ecarts, [Raison::Illisible]);
    // Une moitié de caractère ne se remplace pas par un autre nom.
    let mut casse = racine(1, &["Jeux"]);
    casse[9] = 0xD8;
    assert_eq!(lus(&casse).1, [refuse]);
    let gros = lus(&vec![0; TAILLE_MAX + 1]);
    assert_eq!(
        gros,
        (vec![PathBuf::from(r"D:\XboxGames")], vec![Raison::TropGros])
    );
}

/// Chacun se lit sur le disque : un fichier forgé n'en fait pas parcourir des milliers.
#[test]
fn trop_de_dossiers_s_arretent_la() {
    let noms: Vec<String> = (0..5000).map(|n| format!("Jeux{n}")).collect();
    let noms: Vec<&str> = noms.iter().map(String::as_str).collect();
    let (dossiers, ecarts) = lus(&racine(5000, &noms));
    assert_eq!(dossiers.len(), DOSSIERS_MAX);
    assert_eq!(ecarts, [Raison::TropDeDossiers]);
    let (dossiers, ecarts) = lus(&racine(5000, &[".."; 5000]));
    assert_eq!(dossiers, [PathBuf::from(r"D:\XboxGames")]);
    assert_eq!(ecarts.len(), DOSSIERS_MAX + 1);
}

/// Un nom coupé (« Jeu » pour « Jeux ») n'est pas un dossier de jeux.
#[test]
fn un_gaming_root_coupe_n_importe_ou() {
    let noms = ["Jeux", r"Autres\Xbox"];
    let entier = racine(2, &noms);
    let tous = lus(&entier).0;
    assert_eq!(tous.len(), 2);
    for fin in 0..entier.len() {
        let (dossiers, ecarts) = lus(&entier[..fin]);
        let vide = dossiers == [PathBuf::from(r"D:\XboxGames")];
        assert!(
            vide || dossiers == tous[..1],
            "coupé à {fin} : {dossiers:?}"
        );
        assert_eq!(ecarts, [Raison::Illisible], "coupé à {fin}");
    }
}
