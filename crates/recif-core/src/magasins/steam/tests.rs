use super::super::DOSSIERS_MAX;
use super::super::tests::{tronque_partout, utf16};
use super::super::{Lancement, Magasin, NumeroSteam, TAILLE_MAX};
use super::*;

pub(in super::super) const MANIFESTE: &str = r#""AppState"
{
	"appid"		"990010"
	"universe"		"1"
	"LauncherPath"		"C:\\Magasins\\Steam\\steam.exe"
	"name"		"Le Phare™ : L'Île d'été"
	"StateFlags"		"4"
	"installdir"		"Le Phare"
	"InstalledDepots"
	{
		"990011"
		{
			"manifest"		"123456789"
			"size"		"4096"
		}
	}
	"UserConfig"
	{
		"language"		"french"
		"name"		"pas celui-ci"
	}
}
"#;

pub(in super::super) const BIBLIOTHEQUES: &str = r#""libraryfolders"
{
	"0"
	{
		"path"		"C:\\Magasins\\Steam"
		"label"		""
		"apps"
		{
			"990010"		"4096"
		}
	}
	"1"
	{
		"path"		"D:\\Jeux\\Steam"
	}
	"2"
	{
		"path"		"E:\\"
	}
}
"#;

const STEAM: &str = r"C:\Magasins\Steam";

fn lire(texte: &str) -> Result<Jeu, Raison> {
    jeu(texte.as_bytes(), Path::new(r"D:\Jeux\Steam"))
}

/// Le manifeste où ce champ a cette valeur, écrite telle quelle.
fn avec(champ: &str, valeur: &str) -> String {
    let mut sortie = String::new();
    let mut change = false;
    for ligne in MANIFESTE.lines() {
        if !change && ligne.starts_with(&format!("\t\"{champ}\"")) {
            sortie.push_str(&format!("\t\"{champ}\" \"{valeur}\"\n"));
            change = true;
        } else {
            sortie.push_str(ligne);
            sortie.push('\n');
        }
    }
    assert!(change, "{champ}");
    sortie
}

/// Le manifeste sans la ligne de ce champ.
fn sans(champ: &str) -> String {
    let debut = format!("\t\"{champ}\"");
    let lignes = MANIFESTE.lines().filter(|l| !l.starts_with(&debut));
    lignes.collect::<Vec<_>>().join("\n")
}

#[test]
fn un_jeu_installe() {
    assert_eq!(
        lire(MANIFESTE),
        Ok(Jeu {
            source: Magasin::Steam,
            id: "990010".into(),
            nom: "Le Phare™ : L'Île d'été".into(),
            dossier: r"D:\Jeux\Steam\steamapps\common\Le Phare".into(),
            lancement: Lancement::Steam(NumeroSteam::lire("990010").unwrap()),
            programme: None,
            a_mettre_a_jour: false,
        })
    );
}

/// `StateFlags` est fait de bits : le jeu est installé si le bit 4 y est, quels que soient les autres.
#[test]
fn les_bits_de_l_etat() {
    for (etat, attendu) in [
        ("4", Some(false)),
        ("6", Some(true)),
        ("518", Some(true)),
        ("1030", Some(true)),
        ("1542", Some(true)),
        ("260", Some(true)),
        // En marche : rien à mettre à jour.
        ("68", Some(false)),
        ("0", None),
        ("2", None),
        ("1026", None),
        ("1538", None),
    ] {
        let lu = lire(&avec("StateFlags", etat));
        match attendu {
            Some(a_mettre_a_jour) => {
                assert_eq!(lu.map(|j| j.a_mettre_a_jour), Ok(a_mettre_a_jour), "{etat}");
            }
            None => assert_eq!(lu, Err(Raison::PasInstalle), "{etat}"),
        }
    }
    for etat in ["", "quatre", "-4", "4.0"] {
        let lu = lire(&avec("StateFlags", etat));
        assert_eq!(lu, Err(Raison::Refuse("StateFlags")), "{etat}");
    }
}

#[test]
fn un_champ_absent_ou_refuse() {
    assert_eq!(lire(&sans("appid")), Err(Raison::Manque("appid")));
    assert_eq!(lire(&sans("installdir")), Err(Raison::Manque("installdir")));
    assert_eq!(lire(&sans("name")).unwrap().nom, "Le Phare");
    assert_eq!(lire(&avec("name", " \\n ")).unwrap().nom, "Le Phare");
    // Sans état, seul le dossier dira si le jeu est là.
    assert!(!lire(&sans("StateFlags")).unwrap().a_mettre_a_jour);
    for hostile in [
        "1\\\" /x",
        "12 34",
        "1&x",
        "1/2",
        "1%20",
        "١٢",
        "0",
        "9500000000000000000",
    ] {
        let lu = lire(&avec("appid", hostile));
        assert_eq!(lu, Err(Raison::Refuse("appid")), "{hostile}");
    }
    for hostile in [
        "..",
        "..\\\\..\\\\Windows",
        "a/b",
        "D:\\\\Phare",
        "D:",
        "\\\\\\\\s\\\\p",
    ] {
        let lu = lire(&avec("installdir", hostile));
        assert_eq!(lu, Err(Raison::Refuse("installdir")), "{hostile}");
    }
}

#[test]
fn les_outils_de_steam_ne_sont_pas_des_jeux() {
    for id in ["228980", "1070560", "1391110", "1628350", "1493710"] {
        assert_eq!(lire(&avec("appid", id)), Err(Raison::Outil), "{id}");
    }
    for nom in [
        "Autres Redistributables",
        "Proton 9.0 (Beta)",
        "Proton Experimental",
        "proton hotfix",
        "Proton EasyAntiCheat Runtime",
        "Proton BattlEye Runtime",
        "Steam Linux Runtime 3.0 (sniper)",
    ] {
        assert_eq!(lire(&avec("name", nom)), Err(Raison::Outil), "{nom}");
    }
    let manettes = avec("installdir", "Steam Controller Configs");
    assert_eq!(lire(&manettes), Err(Raison::Outil));
    // Un jeu peut porter ce mot.
    for nom in ["Proton", "Proton Rivage", "Protonique 3"] {
        assert_eq!(lire(&avec("name", nom)).unwrap().nom, nom);
    }
}

#[test]
fn un_fichier_abime_n_est_pas_un_jeu() {
    for texte in ["", "\0\0\0\0", "{", "\"AutreChose\" { \"appid\" \"1\" }"] {
        assert!(lire(texte).is_err(), "{texte:?}");
    }
    assert_eq!(lire(&"\0".repeat(2048)), Err(Raison::Illisible));
    assert_eq!(lire(&" ".repeat(TAILLE_MAX + 1)), Err(Raison::TropGros));
}

#[test]
fn un_manifeste_coupe_n_importe_ou() {
    let lire = |octets: &[u8]| jeu(octets, Path::new(r"D:\Jeux\Steam"));
    tronque_partout(MANIFESTE.as_bytes(), lire);
    tronque_partout(&utf16(MANIFESTE), lire);
}

#[test]
fn les_bibliotheques() {
    let steam = Path::new(STEAM);
    let (dossiers, ecarts) = bibliotheques(BIBLIOTHEQUES.as_bytes(), steam);
    assert_eq!(
        dossiers,
        [STEAM, r"D:\Jeux\Steam", r"E:\"].map(PathBuf::from)
    );
    assert_eq!(ecarts, []);

    // L'ancienne forme, et le dossier de Steam ajouté.
    let ancien = r#""LibraryFolders" { "TimeNextStatsReport" "12" "1" "D:\\Jeux\\Steam" }"#;
    let (dossiers, ecarts) = bibliotheques(ancien.as_bytes(), steam);
    assert_eq!(dossiers, [r"D:\Jeux\Steam", STEAM].map(PathBuf::from));
    assert_eq!(ecarts, []);
}

/// Steam s'y trouve déjà, écrit autrement : l'écriture du fichier l'emporte sur celle du registre.
#[test]
fn une_bibliotheque_ne_compte_qu_une_fois() {
    let steam = dossier("c:/magasins/STEAM").unwrap();
    let (dossiers, _) = bibliotheques(BIBLIOTHEQUES.as_bytes(), &steam);
    assert_eq!(
        dossiers,
        [STEAM, r"D:\Jeux\Steam", r"E:\"].map(PathBuf::from)
    );
}

#[test]
fn une_bibliotheque_douteuse_n_ecarte_qu_elle() {
    let texte = r#"libraryfolders { 0 { path "D:\\Bon" } 1 { path "\\\\serveur\\jeux" }
        2 { label "" } 3 { path "D:\\a\\..\\b" } autre { path "D:\\Non" } 4 { path "E:\\Bon" } }"#;
    let (dossiers, ecarts) = bibliotheques(texte.as_bytes(), Path::new(STEAM));
    assert_eq!(dossiers, [r"D:\Bon", r"E:\Bon", STEAM].map(PathBuf::from));
    let refuse = Raison::Refuse("path");
    assert_eq!(ecarts, [refuse, Raison::Manque("path"), refuse]);
}

/// Chacune se lit sur le disque : un fichier forgé n'en fait pas parcourir des milliers.
#[test]
fn trop_de_bibliotheques_s_arretent_la() {
    let forge = |chemin: fn(usize) -> String| {
        let blocs = (0..5000).map(|n| format!("{n} {{ path \"{}\" }}\n", chemin(n)));
        let texte = format!("libraryfolders {{ {} }}", blocs.collect::<String>());
        bibliotheques(texte.as_bytes(), Path::new(STEAM))
    };
    let (dossiers, ecarts) = forge(|n| format!(r"D:\\Jeux{n}"));
    assert_eq!(dossiers.len(), DOSSIERS_MAX + 1);
    assert_eq!(dossiers.last(), Some(&PathBuf::from(STEAM)));
    assert_eq!(ecarts, [Raison::TropDeDossiers]);
    let (dossiers, ecarts) = forge(|_| "..".into());
    assert_eq!(dossiers, [PathBuf::from(STEAM)]);
    assert_eq!(ecarts.len(), DOSSIERS_MAX + 1);
}

#[test]
fn des_bibliotheques_coupees_n_importe_ou_laissent_steam() {
    let entier = BIBLIOTHEQUES.as_bytes();
    let steam = Path::new(STEAM);
    let toutes = bibliotheques(entier, steam);
    assert_eq!(toutes.0.len(), 3);
    for fin in 0..entier.len() {
        let lu = bibliotheques(&entier[..fin], steam);
        assert!(
            lu == toutes || lu.0 == [PathBuf::from(STEAM)] && lu.1.len() == 1,
            "coupé à {fin} : {lu:?}"
        );
    }
}

#[test]
fn le_dossier_de_steam() {
    let lu = dossier("c:/program files (x86)/steam");
    assert_eq!(lu, Ok(r"C:\program files (x86)\steam".into()));
    assert_eq!(dossier(" "), Err(Raison::Manque("SteamPath")));
    assert_eq!(dossier(r"..\steam"), Err(Raison::Refuse("SteamPath")));
}
