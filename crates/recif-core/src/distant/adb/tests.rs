use essais_par_regles::prelude::*;

use super::*;
use crate::distant::Genre;

fn chemin(texte: &str) -> CheminDistant {
    CheminDistant::new(texte).unwrap()
}

/// Un état comme le téléphone l'écrit, champ par champ.
fn ecrit(erreur: u32, mode: u32, taille: u64, modifie: i64) -> [u8; ETAT] {
    let nombres = |n: &[u32]| -> Vec<u8> { n.iter().flat_map(|n| n.to_le_bytes()).collect() };
    let octets = [
        nombres(&[erreur]),
        [7_u64.to_le_bytes(), 8_u64.to_le_bytes()].concat(),
        nombres(&[mode, 1, 1000, 100]),
        taille.to_le_bytes().to_vec(),
        [1, modifie, 3].map(i64::to_le_bytes).concat(),
    ];
    octets.concat().try_into().unwrap()
}

#[test]
fn les_octets_sont_ceux_du_protocole() {
    assert_eq!(service("host:version"), b"000chost:version");
    let dire = |geste| demande(geste, &chemin("/a é")).unwrap();
    assert_eq!(dire(Geste::Lister), b"LIS2\x05\0\0\0/a \xC3\xA9");
    assert_eq!(dire(Geste::Etat)[..4], *b"LST2");
    assert_eq!(dire(Geste::EtatSuivi)[..4], *b"STA2");
    assert_eq!(dire(Geste::Lire)[..4], *b"RECV");
    assert_eq!(longueur(*b"001A"), Some(26));
    for faux in [*b"+01a", *b"00 1", *b"zzzz", [0xC3, 0xA9, b'0', b'0']] {
        assert_eq!(longueur(faux), None);
    }
}

/// Le téléphone efface ce que vise un envoi : la demande elle-même refuse tout autre nom que celui d'un provisoire (R2210).
#[test]
fn un_envoi_ne_vise_qu_un_provisoire() {
    let provisoire = chemin("/d/.recif-0123456789abcdef.partiel");
    let dit = envoi(&provisoire, 0o100_640).unwrap();
    assert_eq!(dit[..8], *b"SEND\x28\0\0\0");
    assert_eq!(dit[8..], *b"/d/.recif-0123456789abcdef.partiel,33184");
    for autre in ["/d/photo.jpg", "/d/.recif-0123456789ABCDEF.partiel", "/"] {
        assert_eq!(envoi(&chemin(autre), 0o644), Err(Panne::Interne));
    }
    let long = format!("/{}/.recif-0123456789abcdef.partiel", "x".repeat(990));
    assert_eq!(envoi(&chemin(&long), 0o644), Err(Panne::CheminTropLong));
    assert_eq!(bloc(b"abc"), b"DATA\x03\0\0\0abc");
    assert_eq!(fin_d_envoi(258), b"DONE\x02\x01\0\0");
}

#[test]
fn une_commande_part_en_disant_sa_fin() {
    let a = chemin("/a\nb");
    let dit = commander(&Commande::Cible(&a));
    assert!(dit.starts_with(b"shell,v2,raw:'/system/bin/readlink' "));
    assert_eq!(service(&dit)[..4], *format!("{:04x}", dit.len()).as_bytes());
    assert!(dit_la_fin_d_une_commande("cmd,shell_v2"));
    assert!(!dit_la_fin_d_une_commande("cmd,shell_v22"));
    assert_eq!(volume(&ecrit(0, 0, 0, 0)), 7);
}

#[test]
fn un_chemin_trop_long_ne_part_pas() {
    let long = |n: usize| chemin(&format!("/{}", "x".repeat(n - 1)));
    for geste in [Geste::Lister, Geste::Etat, Geste::EtatSuivi, Geste::Lire] {
        assert!(demande(geste, &long(CHEMIN_MAX)).is_ok());
        let refusee = demande(geste, &long(CHEMIN_MAX + 1));
        assert_eq!(refusee, Err(Panne::CheminTropLong));
    }
}

#[test]
fn chaque_telephone_a_son_etat() {
    let texte = "\
        SERIE0001              device product:essai model:Essai_10_Pro device:essai transport_id:1\n\
        192.0.2.7:5555         offline transport_id:2\n\
        SERIE0002              unauthorized usb:1-2 transport_id:3\n\
        adb-ESSAI (2)._adb-tls-connect._tcp device product:e model:Essai device:e transport_id:4\n\
        un device de trop      recovery transport_id:5\n\
        SERIE0003              authorizing transport_id:6\n\
        \n\
        SERIE0004              hibernating usb:1-3 transport_id:7\n\
        un device de trop      hibernating model:M transport_id:8\n\
        une ligne sans rien de connu\n";
    let lus = appareils(texte);
    let lus: Vec<_> = (lus.iter())
        .map(|a| (a.serie.texte(), a.modele.as_deref(), a.panne))
        .collect();
    assert_eq!(
        lus,
        [
            ("SERIE0001", Some("Essai 10 Pro"), None),
            ("192.0.2.7:5555", None, Some(Panne::HorsLigne)),
            ("SERIE0002", None, Some(Panne::NonAutorise)),
            ("adb-ESSAI (2)._adb-tls-connect._tcp", Some("Essai"), None),
            ("un device de trop", None, Some(Panne::ConnexionEchouee)),
            ("SERIE0003", None, Some(Panne::ConnexionEchouee)),
            // Un état qu'une version future ajouterait : le téléphone se montre quand même.
            ("SERIE0004", None, Some(Panne::ConnexionEchouee)),
            (
                "un device de trop",
                Some("M"),
                Some(Panne::ConnexionEchouee)
            ),
        ]
    );
    let numeros: Vec<_> = appareils(texte).iter().map(|a| a.transport).collect();
    assert_eq!(numeros, [1, 2, 3, 4, 5, 6, 7, 8].map(Some));
    let montre = format!("{:?}", appareils(texte));
    assert!(!montre.contains("SERIE") && !montre.contains("Essai"));
}

/// Le chemin d'un câble se dit juste après l'état, et peut n'avoir aucun « : » : ce n'est pas lui l'état.
#[test]
fn le_chemin_d_un_cable_n_est_pas_un_etat() {
    let texte = "\
        SERIE0001              device 3-1.2 product:p model:M device:d transport_id:1\n\
        un device de trop      unauthorized 3-1 transport_id:2\n\
        un device de trop      hibernating transport_id:3\n";
    let lus = appareils(texte);
    let lus: Vec<_> = lus.iter().map(|a| (a.serie.texte(), a.panne)).collect();
    assert_eq!(
        lus,
        [
            ("SERIE0001", None),
            ("un device de trop", Some(Panne::NonAutorise)),
            ("un device de trop", Some(Panne::ConnexionEchouee)),
        ]
    );
}

/// Ce que répond `host:track-devices-proto-text`, un numéro de série hostile compris.
#[test]
fn chaque_transport_a_son_lien() {
    let texte = "\
        device {\n  serial: \"A\\n  transport_id: 9\"\n  state: DEVICE\n  connection_type: USB\n  transport_id: 4\n}\n\
        device {\n  serial: \"B\"\n  connection_type: SOCKET\n  max_speed: 5000\n  transport_id: 21\n}\n\
        device {\n  serial: \"C\"\n  connection_type: PIGEON\n  transport_id: 22\n}\n\
        device {\n  transport_id: 23\n}\n";
    let attendus = [(4, Liaison::Cable), (21, Liaison::Reseau)];
    assert_eq!(liaisons(texte), attendus);
    assert!(liaisons("").is_empty());
}

#[test]
fn un_telephone_se_presente() {
    const DEMARRAGE: &str = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0";
    let dit = |texte: &str| {
        let Presentation { nom, demarrage } = presentation(texte.as_bytes());
        (nom, demarrage.is_some())
    };
    let nom = |nom: &str| Some(nom.to_owned());
    assert_eq!(
        dit(&format!("Essai 9\n{DEMARRAGE}\n")),
        (nom("Essai 9"), true)
    );
    assert_eq!(dit(&format!("\r\n{DEMARRAGE}\r\n")), (None, true));
    // Il ne dit pas tout, ou autre chose.
    for rate in [
        "",
        "cat: /proc/x: Permission denied\n",
        "0f1e2d3c",
        &"-".repeat(36),
    ] {
        assert_eq!(dit(&format!("Essai 9\n{rate}")), (nom("Essai 9"), false));
    }
    assert_eq!(dit(""), (None, false));
    let un = presentation(format!("A\n{DEMARRAGE}").as_bytes());
    let autre = presentation(format!("B\n{DEMARRAGE}\n").as_bytes());
    assert_eq!(un.demarrage, autre.demarrage);
    assert!(!format!("{un:?}").contains("0f1e"));
}

#[test]
fn un_refus_dit_sa_cause_ou_n_accuse_personne() {
    for (phrase, panne) in [
        ("device 'SERIE' not found", Panne::TelephoneParti),
        ("no devices/emulators found", Panne::AucunAppareil),
        (
            "device unauthorized.\nThis adb server's $ADB_VENDOR_KEYS is not set",
            Panne::NonAutorise,
        ),
        ("device offline", Panne::HorsLigne),
        ("device offline (transport offline)", Panne::HorsLigne),
        ("device still connecting", Panne::ConnexionEchouee),
        ("device still authorizing", Panne::ConnexionEchouee),
        ("closed", Panne::ConnexionEchouee),
        ("", Panne::ConnexionEchouee),
    ] {
        assert_eq!(refus(phrase.as_bytes()), panne, "{phrase}");
    }
    for (phrase, panne) in [
        ("open failed: Permission denied", Panne::DroitRefuse),
        ("open failed: Operation not permitted", Panne::DroitRefuse),
        ("open failed: No such file or directory", Panne::Introuvable),
        ("read failed: Is a directory", Panne::PasUnFichier),
        ("mv: '/a' is a directory\n", Panne::PasUnFichier),
        ("read failed: I/O error", Panne::Autre),
        ("mv: '/a' to '/b': Directory not empty\n", Panne::PasVide),
        ("mkdir: '/a': File exists\n", Panne::NomPris),
        ("write failed: No space left on device", Panne::PlacePleine),
        (
            "couldn't create file: Read-only file system",
            Panne::DroitRefuse,
        ),
        ("rmdir: '/a': Not a directory\n", Panne::PasUnDossier),
        ("couldn't create file: Invalid argument", Panne::NomRefuse),
        ("\u{FFFD}", Panne::Autre),
    ] {
        assert_eq!(refus_d_un_geste(phrase.as_bytes()), panne, "{phrase}");
    }
}

#[test]
fn il_faut_les_grandes_tailles() {
    assert!(dit_les_grandes_tailles("shell_v2,cmd,stat_v2,ls_v2,apex"));
    for incomplet in ["", "shell_v2,cmd", "stat_v2", "ls_v2", "stat_v2,ls_v22"] {
        assert!(!dit_les_grandes_tailles(incomplet), "{incomplet}");
    }
}

#[test]
fn un_etat_dit_tout() {
    let attendu = Etat {
        genre: Genre::Fichier,
        taille: 5 << 32,
        modifie: Some(5_000_000_000),
        droits: Some(0o660),
        proprietaire: Some(1000),
        groupe: Some(100),
    };
    let lu = etat(&ecrit(0, 0o100_660, 5 << 32, 5_000_000_000));
    assert_eq!(lu, Ok(attendu));
    let vieux = etat(&ecrit(0, 0o040_771, 0, -1)).unwrap();
    assert_eq!((vieux.genre, vieux.modifie), (Genre::Dossier, Some(-1)));
}

#[test]
fn un_etat_absent_dit_pourquoi() {
    for (erreur, panne) in [
        (1, Panne::DroitRefuse),
        (2, Panne::Introuvable),
        (13, Panne::DroitRefuse),
        (20, Panne::PasUnDossier),
        (36, Panne::NomRefuse),
        (40, Panne::LienSansFin),
        (5, Panne::Autre),
        (u32::MAX, Panne::Autre),
    ] {
        assert_eq!(etat(&ecrit(erreur, 0, 0, 0)), Err(panne), "{erreur}");
    }
}

proptest! {
    #![proptest_config(reglages(1000))]

    #[test]
    fn une_ligne_quelconque_ne_panique_pas(texte in "[ a-c:é_\\n]{0,40}( device| offline)?.{0,20}") {
        for vu in appareils(&texte) {
            prop_assert!(!vu.serie.texte().trim().is_empty());
        }
        let _ = (refus(texte.as_bytes()), refus_d_un_geste(texte.as_bytes()));
        let _ = (liaisons(&texte), presentation(texte.as_bytes()));
    }

    /// Un numéro de série revient entier, espaces compris.
    #[test]
    fn un_numero_de_serie_revient_entier(serie in "[a-zA-Z0-9():._-]([ a-zA-Z0-9():._-]{0,30}[a-zA-Z0-9)._-])?") {
        let ligne = format!("{serie:<22} device product:p model:m device:d transport_id:9\n");
        let lus = appareils(&ligne);
        prop_assert_eq!(lus.len(), 1);
        prop_assert_eq!(lus[0].serie.texte(), &serie);
    }
}
