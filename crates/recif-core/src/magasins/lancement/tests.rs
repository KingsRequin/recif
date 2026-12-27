use super::*;

/// Aucun champ de lancement n'accepte l'un d'eux.
const HOSTILES: [&str; 24] = [
    "",
    " ",
    "12 34",
    " 12",
    "12\n",
    "12\r\nHost: x",
    "12\0",
    "12\"",
    "12' --x",
    "12&action=install",
    "12?x=1",
    "12#x",
    "12/../install/34",
    r"12\34",
    "12%2F34",
    "12;34",
    "12|calc",
    "12$(calc)",
    "-12",
    "/12",
    "١٢٣",
    "１２",
    "é12",
    "12\u{202e}34",
];

fn adresse(lancement: Lancement) -> String {
    match lancement.cible() {
        Cible::Adresse(adresse) => adresse,
        autre => panic!("pas une adresse : {autre:?}"),
    }
}

#[test]
fn un_identifiant_hostile_est_refuse_partout() {
    let long = "1".repeat(5000);
    for hostile in HOSTILES.into_iter().chain([long.as_str()]) {
        assert_eq!(Numero::lire(hostile), None, "numéro {hostile:?}");
        assert_eq!(NumeroSteam::lire(hostile), None, "Steam {hostile:?}");
        assert_eq!(ContenuEa::lire(hostile), None, "EA {hostile:?}");
        assert_eq!(ArticleEpic::lire(hostile, "a", "b"), None, "{hostile:?}");
        assert_eq!(ArticleEpic::lire("a", hostile, "b"), None, "{hostile:?}");
        assert_eq!(ArticleEpic::lire("a", "b", hostile), None, "{hostile:?}");
        assert_eq!(
            LogicielXbox::lire(hostile, "CN=x", "Jeu"),
            None,
            "{hostile:?}"
        );
        assert_eq!(
            LogicielXbox::lire("Studio.Jeu", "CN=x", hostile),
            None,
            "{hostile:?}"
        );
    }
    // Ce que l'un permet, l'autre non.
    assert_eq!(ArticleEpic::lire("a:b", "c", "d"), None);
    assert_eq!(LogicielXbox::lire("Studio!Jeu", "CN=x", "Jeu"), None);
    assert_eq!(LogicielXbox::lire("Studio.Jeu", "", "Jeu"), None);
}

#[test]
fn un_numero_n_a_que_des_chiffres() {
    for refuse in [
        "0",
        "000",
        "+12",
        "1e3",
        "0x12",
        "1.5",
        "18446744073709551616",
    ] {
        assert_eq!(Numero::lire(refuse), None, "{refuse}");
    }
    let numero = Numero::lire("0012").unwrap();
    assert_eq!(adresse(Lancement::Ubisoft(numero)), "uplay://launch/12/0");
    assert!(Numero::lire("18446744073709551615").is_some());
}

/// Au-delà de 32 bits, `steam://rungameid/` lance un raccourci « non Steam » : n'importe quel programme.
#[test]
fn un_jeu_de_steam_tient_sur_32_bits() {
    for refuse in [
        "0",
        "+12",
        "4294967296",
        "9500000000000000000",
        "18446744073709551616",
    ] {
        assert_eq!(NumeroSteam::lire(refuse), None, "{refuse}");
    }
    let numero = NumeroSteam::lire("0012").unwrap();
    assert_eq!(adresse(Lancement::Steam(numero)), "steam://rungameid/12");
    assert!(NumeroSteam::lire("4294967295").is_some());
}

#[test]
fn chaque_magasin_a_son_adresse() {
    let de_steam = NumeroSteam::lire("4321").unwrap();
    assert_eq!(
        adresse(Lancement::Steam(de_steam)),
        "steam://rungameid/4321"
    );
    let numero = Numero::lire("4321").unwrap();
    assert_eq!(adresse(Lancement::Ubisoft(numero)), "uplay://launch/4321/0");
    let article = ArticleEpic::lire("espace-1", "0a1b", "Nom_de.Code").unwrap();
    assert_eq!(
        adresse(Lancement::Epic(article)),
        "com.epicgames.launcher://apps/espace-1%3A0a1b%3ANom_de.Code?action=launch&silent=true"
    );
    for contenu in ["1234567", "OFB-EAST:1234", "Origin.OFR.50.0001"] {
        let lancement = Lancement::Ea(ContenuEa::lire(contenu).unwrap());
        let attendue = format!("origin2://game/launch?offerIds={contenu}");
        assert_eq!(adresse(lancement), attendue);
    }
}

/// L'éditeur de la Calculatrice de Windows, dont la famille est connue de tous.
#[test]
fn la_famille_xbox_est_celle_de_windows() {
    let editeur =
        "CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US";
    let logiciel = LogicielXbox::lire("Microsoft.WindowsCalculator", editeur, "App").unwrap();
    assert_eq!(
        logiciel.famille(),
        "Microsoft.WindowsCalculator_8wekyb3d8bbwe"
    );
    assert_eq!(
        Lancement::Xbox(logiciel).cible(),
        Cible::Application("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App".into())
    );
}

#[test]
fn un_programme_gog_reste_dans_le_dossier_du_jeu() {
    let dossier = Path::new(r"D:\Jeux\Phare");
    let programme = ProgrammeGog::lire("d:/jeux/PHARE/bin/phare.EXE", dossier).unwrap();
    assert_eq!(
        Lancement::Gog(programme).cible(),
        Cible::Programme {
            programme: r"D:\jeux\PHARE\bin\phare.EXE".into(),
            arguments: vec![],
            dossier: r"D:\jeux\PHARE\bin".into(),
        }
    );
    for refuse in [
        "",
        "phare.exe",
        r"D:\Jeux\Phare",
        r"D:\Jeux\Phare\phare.bat",
        r"D:\Jeux\Phare\phare.exe /x",
        r"D:\Jeux\Phare\..\autre.exe",
        r"D:\Jeux\Phare2\phare.exe",
        r"D:\Jeux\autre.exe",
        r"\\serveur\Jeux\Phare\phare.exe",
        r"\\?\D:\Jeux\Phare\phare.exe",
    ] {
        assert_eq!(ProgrammeGog::lire(refuse, dossier), None, "{refuse}");
    }
    // Un dossier nommé comme un programme n'est pas son propre programme.
    let piege = r"D:\Jeux\phare.exe";
    assert_eq!(ProgrammeGog::lire(piege, Path::new(piege)), None);
}

#[test]
fn galaxy_recoit_ses_arguments_un_par_un() {
    let jeu = Numero::lire("77").unwrap();
    let client = r"C:\Magasins\GalaxyClient.exe";
    let galaxy = Galaxy::lire(client, jeu, r"D:\Jeux\Le Phare\").unwrap();
    assert_eq!(
        Lancement::Galaxy(galaxy).cible(),
        Cible::Programme {
            programme: client.into(),
            arguments: vec![
                "/launchViaAutostart".into(),
                "/gameId=77".into(),
                "/command=runGame".into(),
                r"/path=D:\Jeux\Le Phare".into(),
            ],
            dossier: r"C:\Magasins".into(),
        }
    );
    assert_eq!(
        Galaxy::lire(r"C:\Magasins\autre.exe", jeu, r"D:\Jeux\Phare"),
        None
    );
    assert_eq!(Galaxy::lire(client, jeu, r#"D:\Jeux\Phare" /x"#), None);
}
