//! Un fichier que l'archive ne range que comme copie d'un autre : une copie de RAR (`-oi`), un lien dur de RAR ou de tar.

use recif_core::extraction::{Borne, Bornes};

use super::extraction::{BORNES, Banc};
use super::fabriques::{Rar, entete_tar, entree_tar, pax, rar_5};
use super::*;

const COPIE: u8 = 5;
const LIEN_DUR: u8 = 4;

fn contenu(attendu: &[(&str, &[u8])]) -> Vec<(String, Vec<u8>)> {
    let attendu = attendu.iter();
    attendu
        .map(|(n, o)| ((*n).to_owned(), o.to_vec()))
        .collect()
}

#[test]
fn une_copie_a_le_contenu_de_son_modele() {
    let octets = rar_5(&[
        ("d/a.txt", Rar::Fichier(b"bonjour")),
        ("d/A.txt", Rar::Fichier(b"autre")),
        ("copie.txt", Rar::Renvoi(COPIE, "d/a.txt")),
        ("e/dur.txt", Rar::Renvoi(LIEN_DUR, r"d\a.txt")),
        ("copie de copie.txt", Rar::Renvoi(COPIE, "copie.txt")),
        ("fin.txt", Rar::Fichier(b"fin")),
    ]);
    let banc = Banc::new("a.rar", &octets);
    let extrait = banc.extraire(&BORNES, "").unwrap();
    assert_eq!(
        banc.contenu(),
        contenu(&[
            ("copie de copie.txt", b"bonjour"),
            ("copie.txt", b"bonjour"),
            ("d/", b""),
            ("d/A (2).txt", b"autre"),
            ("d/a.txt", b"bonjour"),
            ("e/", b""),
            ("e/dur.txt", b"bonjour"),
            ("fin.txt", b"fin"),
        ])
    );
    assert_eq!((extrait.fichiers, extrait.octets), (6, 36));
    assert_eq!((extrait.liens_sautes, extrait.copies_manquantes), (0, 0));
}

/// Son modèle vient de l'archive, donc de n'importe qui : il se cherche parmi ce qu'elle vient de donner, jamais sur le disque.
#[test]
fn un_modele_hors_de_l_archive_ne_se_lit_pas() {
    let ailleurs = tempfile::tempdir().unwrap();
    let secret = ailleurs.path().join("secret.txt");
    fs::write(&secret, "secret").unwrap();
    let banc = Banc::new("a.rar", b"-");
    let absolus = [&secret, &banc.archive.with_file_name("voisin.txt")];
    let absolus = absolus.map(|p| p.to_str().unwrap().to_owned());
    let mut modeles = vec![
        "../voisin.txt",
        r"..\voisin.txt",
        "d/../../voisin.txt",
        "d",
        "D/A.TXT",
        "plus tard.txt",
        "",
    ];
    modeles.extend(absolus.iter().map(String::as_str));
    for modele in modeles {
        for genre in [COPIE, LIEN_DUR] {
            let octets = rar_5(&[
                ("d/a.txt", Rar::Fichier(b"x")),
                ("copie.txt", Rar::Renvoi(genre, modele)),
                ("plus tard.txt", Rar::Fichier(b"y")),
            ]);
            fs::write(&banc.archive, octets).unwrap();
            let extrait = banc.extraire(&BORNES, "").unwrap();
            if modele.is_empty() {
                // UnRAR ne prend pas pour un renvoi celui qui n'a pas de cible.
                assert_eq!((extrait.fichiers, extrait.octets), (3, 2));
            } else {
                let compte = (extrait.copies_manquantes, extrait.liens_sautes);
                assert_eq!(compte, (1, 0), "{modele}");
                assert_eq!(banc.noms(), ["d/", "d/a.txt", "plus tard.txt"]);
            }
            banc.verifier_les_alentours();
            fs::remove_dir_all(&banc.provisoire).unwrap();
            fs::create_dir(&banc.provisoire).unwrap();
        }
    }
}

/// Une copie s'écrit comme un autre fichier : la place, le taux et la marque d'Internet.
#[test]
fn une_copie_a_les_memes_gardes() {
    let gros = vec![b'x'; 300_000];
    let octets = rar_5(&[("a", Rar::Fichier(&gros)), ("b", Rar::Renvoi(COPIE, "a"))]);
    let banc = Banc::new("a.rar", &octets);
    let bornes = Bornes {
        place: 500_000,
        ..BORNES
    };
    assert_eq!(banc.extraire(&bornes, ""), Err(Borne::Place.into()));

    let banc = Banc::new("a.rar", &octets);
    let flux = |p: &std::path::Path| format!("{}:Zone.Identifier", p.display());
    fs::write(flux(&banc.archive), "[ZoneTransfer]\r\nZoneId=3").unwrap();
    banc.extraire(&BORNES, "").unwrap();
    let marque = fs::read(flux(&banc.provisoire.join("b"))).unwrap();
    assert_eq!(marque, b"[ZoneTransfer]\r\nZoneId=3");

    // Un nom qui sort refuse l'archive, copie ou non.
    let octets = rar_5(&[("a", Rar::Fichier(b"x")), ("../b", Rar::Renvoi(COPIE, "a"))]);
    let banc = Banc::new("a.rar", &octets);
    assert_eq!(banc.extraire(&BORNES, ""), Err(EchecDExtraction::Hostile));
    banc.verifier_les_alentours();
}

#[test]
fn les_liens_durs_d_un_tar_ont_leur_contenu() {
    let lien = |nom: &[u8], cible: &[u8]| {
        let mut entete = ::tar::Header::from_byte_slice(&entete_tar(nom, b'1', 0)).clone();
        entete.as_mut_bytes()[157..157 + cible.len()].copy_from_slice(cible);
        entete.set_cksum();
        entete.as_bytes().to_vec()
    };
    let long = format!("{}/a.txt", "d".repeat(120));
    let octets = [
        entree_tar(b"./a.txt", b'0', b"bonjour"),
        lien(b"b.txt", b"a.txt"),
        pax(&[("path", &long)]),
        entree_tar(b"court", b'0', b"long"),
        pax(&[("linkpath", &long)]),
        lien(b"c.txt", b"court"),
        entree_tar(b"././@LongLink", b'K', long.as_bytes()),
        lien(b"d.txt", b"court"),
        lien(b"e.txt", b"absent"),
        vec![0; 1024],
    ]
    .concat();
    let banc = Banc::new("a.tar", &octets);
    let extrait = banc.extraire(&BORNES, "").unwrap();
    let lu = |nom| fs::read(banc.provisoire.join(nom)).unwrap();
    assert_eq!(lu("b.txt"), b"bonjour");
    assert_eq!((lu("c.txt"), lu("d.txt")), (b"long".into(), b"long".into()));
    assert_eq!((extrait.copies_manquantes, extrait.liens_sautes), (1, 0));
    assert_eq!(extrait.fichiers, 5);
}

/// Un antivirus a pris le modèle, ou ne le lâche pas : la copie manque, le reste s'extrait.
#[test]
fn un_modele_qui_ne_s_ouvre_plus_fait_manquer_sa_copie() {
    use std::os::windows::fs::OpenOptionsExt;
    let octets = rar_5(&[
        ("a", Rar::Fichier(b"x")),
        ("fin du modele", Rar::Fichier(b"y")),
        ("copie", Rar::Renvoi(COPIE, "a")),
        ("fin", Rar::Fichier(b"z")),
    ]);
    for pris in [true, false] {
        let banc = Banc::new("a.rar", &octets);
        let modele = banc.provisoire.join("a");
        let mut tenu = None;
        let mut avancee = |avance: Avance| {
            if avance.fichiers < 2 || tenu.is_some() {
                return;
            }
            let mut acces = fs::OpenOptions::new();
            tenu = Some(acces.read(true).share_mode(0).open(&modele).unwrap());
            if pris {
                tenu = Some(fs::File::open(&banc.archive).unwrap());
                fs::remove_file(&modele).unwrap();
            }
        };
        let extrait = banc.extraire_en_voyant(&BORNES, "", &mut avancee).unwrap();
        assert_eq!(
            (extrait.fichiers, extrait.copies_manquantes),
            (3, 1),
            "{pris}"
        );
        assert!(!banc.provisoire.join("copie").exists());
        assert!(banc.provisoire.join("fin").exists());
    }
}
