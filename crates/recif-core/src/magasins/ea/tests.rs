use super::super::tests::{tronque_partout, utf16};
use super::super::{ContenuEa, Lancement, Magasin, XML_MAX};
use super::*;

pub(in super::super) const PHARE: Entree<'static> = Entree {
    cle: "{0A1B2C3D-0000-0000-0000-000000000000}",
    nom: "Le Phare™",
    editeur: "Electronic Arts, Inc.",
    dossier: r"D:\Jeux\EA\Le Phare\",
    icone: r"D:\Jeux\EA\Le Phare\phare.exe,0",
};

pub(in super::super) const DESCRIPTION: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<DiPManifest version="4.0">
  <contentIDs>
    <contentID> 990010 </contentID>
    <contentID>OFB-EAST:990011</contentID>
  </contentIDs>
  <gameTitles><gameTitle locale="fr_FR">Le Phare</gameTitle></gameTitles>
</DiPManifest>
"#;

#[test]
fn un_jeu_installe() {
    let attendu = Jeu {
        source: Magasin::Ea,
        id: "990010".into(),
        nom: "Le Phare™".into(),
        dossier: r"D:\Jeux\EA\Le Phare".into(),
        lancement: Lancement::Ea(ContenuEa::lire("990010").unwrap()),
        programme: Some(r"D:\Jeux\EA\Le Phare\phare.exe".into()),
        a_mettre_a_jour: false,
    };
    assert_eq!(jeu(PHARE, DESCRIPTION.as_bytes()), Ok(attendu));
}

/// Le registre écrit une icône de plusieurs façons ; une autre que celle du jeu n'en est pas une.
#[test]
fn le_programme_de_l_icone() {
    let programme = |icone| {
        let entree = Entree { icone, ..PHARE };
        jeu(entree, DESCRIPTION.as_bytes()).unwrap().programme
    };
    let phare = Some(r"D:\Jeux\EA\Le Phare\phare.exe".into());
    for icone in [
        r"D:\Jeux\EA\Le Phare\phare.exe",
        r"D:\Jeux\EA\Le Phare\phare.exe,0",
        r"D:\Jeux\EA\Le Phare\phare.exe,-101",
        r#""D:\Jeux\EA\Le Phare\phare.exe",0"#,
    ] {
        assert_eq!(programme(icone), phare, "{icone}");
    }
    for icone in [
        "",
        r"D:\Jeux\EA\Le Phare",
        r"D:\Jeux\EA\Le Phare\phare.ico",
        r"C:\Windows\explorer.exe",
        r"D:\Jeux\EA\Le Phare\..\autre.exe",
        r"\\serveur\p\phare.exe",
    ] {
        assert_eq!(programme(icone), None, "{icone}");
    }
}

#[test]
fn seuls_les_programmes_d_ea_sont_lus() {
    let fichier = r"D:\Jeux\EA\Le Phare\__Installer\installerdata.xml";
    assert_eq!(description(PHARE), Some(Ok(fichier.into())));
    let autre = Entree {
        editeur: "Studio d'essai",
        ..PHARE
    };
    assert_eq!(description(autre), None);
    let de_steam = Entree {
        cle: "Steam App 990010",
        ..PHARE
    };
    assert_eq!(description(de_steam), None);
    // Le magasin d'EA lui-même n'a pas de dossier, ou pas de description.
    let sans_dossier = Entree {
        dossier: "",
        ..PHARE
    };
    let manque = Raison::Manque("InstallLocation");
    assert_eq!(description(sans_dossier), Some(Err(manque)));
    let hostile = Entree {
        dossier: r"D:\Jeux\..\..\Windows",
        ..PHARE
    };
    let refuse = Raison::Refuse("InstallLocation");
    assert_eq!(description(hostile), Some(Err(refuse)));
    assert_eq!(jeu(hostile, DESCRIPTION.as_bytes()), Err(refuse));
}

#[test]
fn un_champ_absent_ou_refuse() {
    let remplace = |ancien: &str, nouveau: &str| {
        assert!(DESCRIPTION.contains(ancien), "{ancien}");
        jeu(PHARE, DESCRIPTION.replace(ancien, nouveau).as_bytes())
    };
    assert_eq!(
        remplace("contentID>", "autre>"),
        Err(Raison::Manque("contentID"))
    );
    assert_eq!(remplace(" 990010 ", " "), Err(Raison::Manque("contentID")));
    for hostile in ["12 34", "12&amp;x=1", "12\"", "12/34", "é"] {
        let lu = remplace("990010", hostile);
        assert_eq!(lu, Err(Raison::Refuse("contentID")), "{hostile}");
    }
    let sans_nom = Entree { nom: "", ..PHARE };
    assert_eq!(
        jeu(sans_nom, DESCRIPTION.as_bytes()).unwrap().nom,
        "Le Phare"
    );
}

#[test]
fn une_description_abimee_ou_coupee_n_importe_ou() {
    let lire = |octets: &[u8]| jeu(PHARE, octets);
    assert_eq!(lire(b""), Err(Raison::Illisible));
    assert_eq!(lire(&vec![b' '; XML_MAX + 1]), Err(Raison::TropGros));
    tronque_partout(DESCRIPTION.as_bytes(), lire);
    tronque_partout(&utf16(DESCRIPTION), lire);
}
