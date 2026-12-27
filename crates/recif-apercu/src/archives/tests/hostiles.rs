//! Des archives faites pour nuire : rien ne s'écrit hors du provisoire, ni au-delà des bornes, et rien ne panique.

use essais_par_regles::prelude::*;
use recif_core::extraction::{Borne, Bornes, Taux};

use super::extraction::{BORNES, Banc, partout};
use super::fabriques::{entree_tar, pax, tar_plein, zip_plein};
use super::*;

proptest! {
    #![proptest_config(reglages(60))]

    #[test]
    fn aucun_nom_ne_sort_du_dossier(
        noms in vec(vec(prop_oneof![
            Just(".."), Just("/"), Just("\\"), Just("C:"), Just(r"\\?\"), Just(":"), Just("CON"),
            Just(" "), Just("."), Just("a"), Just("a"), Just("/"), Just("voisin.txt"),
        ], 1..6), 1..5),
    ) {
        let noms: Vec<String> = noms.iter().map(|n| n.concat()).collect();
        let elements: Vec<(&str, &[u8])> = noms.iter().map(|n| (n.as_str(), &b"x"[..])).collect();
        for (nom, octets) in partout(&elements) {
            let banc = Banc::new(nom, &octets);
            let extrait = banc.extraire(&BORNES, "");
            banc.verifier_les_alentours();
            match extrait {
                Ok(extrait) => {
                    let fichiers = banc.noms().iter().filter(|n| !n.ends_with('/')).count();
                    prop_assert_eq!(fichiers as u64, extrait.fichiers, "{} : {:?}", nom, noms);
                }
                Err(echec) => prop_assert_eq!(echec, EchecDExtraction::Hostile, "{} : {:?}", nom, noms),
            }
        }
    }
}

/// Une seule entrée qui sort refuse toute l'archive, dans chaque format.
#[test]
fn une_entree_qui_sort_refuse_l_archive() {
    for mauvais in [
        "../dehors.txt",
        "C:/dehors.txt",
        "/dehors.txt",
        r"d\..\..\x",
    ] {
        for (nom, octets) in partout(&[("a", b"x"), (mauvais, b"x")]) {
            let banc = Banc::new(nom, &octets);
            assert_eq!(
                banc.extraire(&BORNES, ""),
                Err(EchecDExtraction::Hostile),
                "{nom}, {mauvais}"
            );
            banc.verifier_les_alentours();
        }
    }
}

#[test]
fn un_lien_puis_un_fichier_au_travers() {
    // Symbolique, dur (son modèle n'est pas dans l'archive), puis un fichier spécial.
    let lien = |genre: u8, cible: &[u8]| {
        let mut entete = ::tar::Header::new_gnu();
        entete.as_mut_bytes()[..1].copy_from_slice(b"d");
        entete.as_mut_bytes()[157..157 + cible.len()].copy_from_slice(cible);
        entete.set_entry_type(::tar::EntryType::new(genre));
        entete.set_size(0);
        entete.set_cksum();
        entete.as_bytes().to_vec()
    };
    let octets = [
        lien(b'2', b".."),
        lien(b'1', b"../voisin.txt"),
        lien(b'3', b""),
        entree_tar(b"d/voisin.txt", b'0', b"mechant"),
        vec![0; 1024],
    ]
    .concat();
    let banc = Banc::new("a.tar", &octets);
    let extrait = banc.extraire(&BORNES, "").unwrap();
    assert_eq!((extrait.liens_sautes, extrait.fichiers), (2, 1));
    assert_eq!(extrait.copies_manquantes, 1);
    assert_eq!(banc.noms(), ["d/", "d/voisin.txt"]);
    banc.verifier_les_alentours();

    // Le lien d'un zip, celui d'un 7z.
    let mut archive = ::zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = ::zip::write::SimpleFileOptions::default();
    archive.add_symlink("d", "..", options).unwrap();
    let banc = Banc::new("a.zip", &archive.finish().unwrap().into_inner());
    assert_eq!(banc.extraire(&BORNES, "").unwrap().liens_sautes, 1);
    assert!(banc.noms().is_empty());

    // Un point d'analyse de Windows, puis un lien d'Unix.
    for attributs in [0x400, 0xA1FF_8000] {
        let mut entree = sevenz_rust2::ArchiveEntry::new_file("d");
        entree.has_windows_attributes = true;
        entree.windows_attributes = attributs;
        let sortie = std::io::Cursor::new(Vec::new());
        let mut archive = sevenz_rust2::ArchiveWriter::new(sortie).unwrap();
        archive
            .push_archive_entry(entree, Some(&b".."[..]))
            .unwrap();
        let banc = Banc::new("a.7z", &archive.finish().unwrap().into_inner());
        assert_eq!(banc.extraire(&BORNES, "").unwrap().liens_sautes, 1);
        assert!(banc.noms().is_empty());
    }
}

/// Un dossier du provisoire remplacé par une jonction pendant l'extraction ne se traverse pas.
#[test]
fn une_jonction_glissee_pendant_l_extraction_ne_se_traverse_pas() {
    let banc = Banc::new("a.zip", b"");
    let dehors = tempfile::tempdir().unwrap();
    let mut rien = |_| {};
    let jeton = jeton();
    let ecrivain = Ecrivain::new(&banc.archive, &banc.provisoire, &BORNES, &jeton, &mut rien);
    let mut ecrivain = ecrivain.unwrap_or_else(|e| panic!("{e:?}"));
    let entete = |nom: &str, genre| Entete {
        nom: nom.to_owned(),
        genre,
        modifie: None,
    };
    ecrivain.entree(&entete("d", Genre::Dossier)).unwrap();
    let dossier = banc.provisoire.join("d");
    fs::remove_dir(&dossier).unwrap();
    recif_sys::essais::jonction(&dossier, dehors.path());
    for (nom, genre) in [("d/a", Genre::Fichier), ("d/e", Genre::Dossier)] {
        let echec = ecrivain.entree(&entete(nom, genre)).unwrap_err();
        assert!(
            matches!(echec, EchecDExtraction::Disque(_)),
            "{nom} : {echec:?}"
        );
    }
    assert_eq!(fs::read_dir(dehors.path()).unwrap().count(), 0);
    drop(ecrivain);

    // Ni un provisoire qui est lui-même une jonction, ni un provisoire déjà habité.
    let lien = banc.dossier.path().join("lien");
    recif_sys::essais::jonction(&lien, dehors.path());
    for mauvais in [&lien, banc.dossier.path()] {
        let mut rien = |_| {};
        assert!(Ecrivain::new(&banc.archive, mauvais, &BORNES, &jeton, &mut rien).is_err());
    }
}

/// Les octets écrits dans le provisoire.
fn ecrits(banc: &Banc) -> u64 {
    banc.contenu().iter().map(|(_, o)| o.len() as u64).sum()
}

#[test]
fn une_bombe_s_arrete_a_sa_borne() {
    let gros = vec![0; 1 << 20];
    let cas = [
        (Borne::Place, 300_000, None),
        (
            Borne::Taux,
            1 << 30,
            Some(Taux {
                a_partir_de: 300_000,
                fois: 1,
            }),
        ),
    ];
    for (borne, place, taux) in cas {
        let bornes = Bornes {
            place,
            taux,
            ..BORNES
        };
        for (nom, octets) in partout(&[("a", &gros), ("b", &gros)]) {
            // Le tar nu pèse son contenu : il n'a pas de taux.
            if nom == "a.tar" && borne == Borne::Taux {
                continue;
            }
            let banc = Banc::new(nom, &octets);
            assert_eq!(banc.extraire(&bornes, ""), Err(borne.into()), "{nom}");
            assert!(ecrits(&banc) <= 300_000, "{nom} : {}", ecrits(&banc));
        }
    }
    // Le taux levé, elle passe.
    let bornes = Bornes {
        place: 4 << 20,
        ..cas_du_taux()
    }
    .sans_taux();
    for (nom, octets) in partout(&[("a", &gros)]) {
        assert!(
            Banc::new(nom, &octets).extraire(&bornes, "").is_ok(),
            "{nom}"
        );
    }
}

fn cas_du_taux() -> Bornes {
    let taux = Some(Taux {
        a_partir_de: 1,
        fois: 1,
    });
    Bornes { taux, ..BORNES }
}

/// Des dossiers vides aux longs noms ne remplissent pas la mémoire.
#[test]
fn trop_de_noms_gardes_arretent() {
    let bornes = Bornes {
        noms: 20_000,
        ..BORNES
    };
    let noms: Vec<String> = (0..100)
        .map(|i| format!("{i:03}{}/", "d".repeat(100)))
        .collect();
    let plats: Vec<(&str, &[u8])> = noms.iter().map(|n| (n.as_str(), &b""[..])).collect();
    let fichiers: Vec<(&str, &[u8])> = noms.iter().map(|n| (&n[..103], &b""[..])).collect();
    // Les mêmes, l'un dans l'autre.
    let emboites: Vec<String> = (0..2).map(|i| noms[50 * i..50 * i + 50].concat()).collect();
    let emboites: Vec<(&str, &[u8])> = emboites.iter().map(|n| (n.as_str(), &b""[..])).collect();
    for elements in [&plats, &fichiers, &emboites] {
        for (nom, octets) in partout(elements) {
            let banc = Banc::new(nom, &octets);
            assert_eq!(
                banc.extraire(&bornes, ""),
                Err(Borne::Memoire.into()),
                "{nom}"
            );
            assert!(
                Banc::new(nom, &octets).extraire(&BORNES, "").is_ok(),
                "{nom}"
            );
        }
    }
}

/// Ce qui se décompresse pour rien compte dans le taux : le contenu d'un lien, d'un dossier, des attributs communs.
#[test]
fn ce_qui_se_jette_compte_dans_le_taux() {
    let taux = Some(Taux {
        a_partir_de: 100_000,
        fois: 1,
    });
    let bornes = Bornes { taux, ..BORNES };
    let gros = vec![0; 1 << 20];
    let mut archives = Vec::new();
    for genre in *b"25g" {
        let octets = [entree_tar(b"d", genre, &gros), vec![0; 1024]].concat();
        archives.push(("a.tar.gz", gz(&octets)));
        archives.push(("a.tar.zst", zst(&octets)));
    }
    let mut lien = sevenz_rust2::ArchiveEntry::new_file("d");
    lien.has_windows_attributes = true;
    lien.windows_attributes = 0x400;
    let mut archive = sevenz_rust2::ArchiveWriter::new(std::io::Cursor::new(Vec::new())).unwrap();
    archive.push_archive_entry(lien, Some(&gros[..])).unwrap();
    archives.push(("a.7z", archive.finish().unwrap().into_inner()));
    for (i, (nom, octets)) in archives.iter().enumerate() {
        let banc = Banc::new(nom, octets);
        assert_eq!(
            banc.extraire(&bornes, ""),
            Err(Borne::Taux.into()),
            "{nom}, {i}"
        );
        assert!(
            Banc::new(nom, octets)
                .extraire(&bornes.sans_taux(), "")
                .is_ok(),
            "{nom}, {i}"
        );
    }
}

/// Deux dictionnaires qui tiennent chacun, mais pas ensemble.
#[test]
fn les_dictionnaires_d_un_bloc_7z_s_ajoutent() {
    // Un contenu qui ne se compresse pas : le second dictionnaire est aussi grand que le premier.
    let mut graine = 1_u32;
    let hasard: Vec<u8> = std::iter::repeat_with(|| {
        graine = graine.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (graine >> 24) as u8
    })
    .take(1 << 20)
    .collect();
    let lzma = || sevenz_rust2::EncoderMethod::LZMA2.into();
    let bornes = Bornes {
        memoire_kio: 1600,
        place: 2 << 20,
        ..BORNES
    };
    let un = fabriques::sept_z_par(&[lzma()], &[("a", &hasard)]);
    assert!(Banc::new("a.7z", &un).extraire(&bornes, "").is_ok());
    let deux = fabriques::sept_z_par(&[lzma(), lzma()], &[("a", &hasard)]);
    assert_eq!(
        Banc::new("a.7z", &deux).extraire(&bornes, ""),
        Err(Borne::Memoire.into())
    );
    let large = Bornes {
        memoire_kio: 3200,
        ..bornes
    };
    assert!(Banc::new("a.7z", &deux).extraire(&large, "").is_ok());
}

#[test]
fn trop_d_entrees_arretent() {
    let bornes = Bornes {
        entrees: 10,
        ..BORNES
    };
    let noms: Vec<String> = (0..11).map(|i| format!("f{i}")).collect();
    let fichiers: Vec<(&str, &[u8])> = noms.iter().map(|n| (n.as_str(), &b""[..])).collect();
    // Peu d'entrées, mais des dossiers que rien ne déclare.
    let profond: [(&str, &[u8]); 1] = [("1/2/3/4/5/6/7/8/9/10/x", b"")];
    // Le même dossier, encore et encore.
    let repete = [("d/", &b""[..]); 11];
    for elements in [&fichiers[..], &profond, &repete] {
        for (nom, octets) in partout(elements) {
            let banc = Banc::new(nom, &octets);
            assert_eq!(
                banc.extraire(&bornes, ""),
                Err(Borne::Entrees.into()),
                "{nom}"
            );
        }
    }
    for (nom, octets) in partout(&fichiers[..10]) {
        assert!(
            Banc::new(nom, &octets).extraire(&bornes, "").is_ok(),
            "{nom}"
        );
    }
    let trop = format!("{}x", "d/".repeat(64));
    for (nom, octets) in partout(&[(&trop, b"")]) {
        let banc = Banc::new(nom, &octets);
        assert_eq!(
            banc.extraire(&BORNES, ""),
            Err(Borne::Profondeur.into()),
            "{nom}"
        );
    }
}

#[test]
fn trop_de_memoire_s_arrete() {
    // Un dictionnaire de 8 Mio pour 1 Mio de données : 7z et xz.
    let bornes = Bornes {
        memoire_kio: 64,
        ..BORNES
    };
    for (nom, octets) in partout(&[("a", &vec![b'x'; 1 << 20])]) {
        if nom == "a.7z" || nom == "a.tar.xz" {
            let banc = Banc::new(nom, &octets);
            assert_eq!(
                banc.extraire(&bornes, ""),
                Err(Borne::Memoire.into()),
                "{nom}"
            );
        }
    }
}

/// Deux entrées du sommaire pour les mêmes octets : la bombe qui se recouvre, même sous un seul nom.
#[test]
fn un_zip_dont_les_fichiers_se_recouvrent_se_refuse() {
    let contenu = [b'x'; 100];
    for noms in [["a", "b"], ["a", "a"]] {
        let mut octets = zip_plein(&[(noms[0], &contenu), (noms[1], &contenu)]);
        fabriques::pointer_sur_la_premiere(&mut octets, 1);
        let banc = Banc::new("a.zip", &octets);
        assert_eq!(
            banc.extraire(&BORNES, ""),
            Err(EchecDExtraction::Hostile),
            "{noms:?}"
        );
    }
}

/// Une taille énorme annoncée ne fait rien refuser ni réserver ; une taille trop petite n'ouvre pas la porte.
#[test]
fn une_taille_annoncee_fausse_ne_compte_pas() {
    let bornes = Bornes {
        place: 1000,
        ..BORNES
    };
    let mut octets = zip_plein(&[("a", b"abc")]);
    fabriques::annoncer(&mut octets, 0, 0xFFFF_FFF0);
    let banc = Banc::new("a.zip", &octets);
    assert_eq!(banc.extraire(&bornes, "").unwrap().octets, 3);

    let mut octets = zip_plein(&[("a", &[b'x'; 5000])]);
    fabriques::annoncer(&mut octets, 0, 3);
    let banc = Banc::new("a.zip", &octets);
    assert!(banc.extraire(&bornes, "").is_err());
    assert!(ecrits(&banc) <= 1000);

    // Un tar qui annonce plus qu'il n'a : tronqué.
    let octets = [entete_tar_de(1 << 40), vec![b'x'; 512]].concat();
    let banc = Banc::new("a.tar", &octets);
    assert_eq!(banc.extraire(&bornes, ""), Err(EchecDExtraction::Abime));
}

fn entete_tar_de(taille: u64) -> Vec<u8> {
    fabriques::entete_tar(b"a", b'0', taille)
}

/// Un fichier à trous se refuse plutôt que de s'écrire mal : celui de GNU, ceux de PAX.
#[test]
fn un_tar_a_trous_se_refuse() {
    let mut gnu = ::tar::Header::new_gnu();
    gnu.as_gnu_mut().unwrap().name[0] = b'a';
    gnu.as_gnu_mut().unwrap().realsize[..11].copy_from_slice(b"00000010000");
    gnu.set_entry_type(::tar::EntryType::GNUSparse);
    gnu.set_size(0);
    gnu.set_cksum();
    let cas = [
        [gnu.as_bytes().to_vec(), vec![0; 1024]].concat(),
        [
            pax(&[("GNU.sparse.major", "1"), ("GNU.sparse.minor", "0")]),
            entree_tar(b"a", b'0', b"0\n"),
            vec![0; 1024],
        ]
        .concat(),
    ];
    for octets in cas {
        let banc = Banc::new("a.tar", &octets);
        assert!(matches!(
            banc.extraire(&BORNES, ""),
            Err(EchecDExtraction::Methode(_))
        ));
        assert!(banc.noms().is_empty());
    }

    // Une carte des trous sans fin compte dans le taux.
    gnu.as_gnu_mut().unwrap().isextended[0] = 1;
    gnu.set_cksum();
    let mut suite = [0; 512];
    suite[504] = 1;
    let octets = [gnu.as_bytes().to_vec(), suite.repeat(2000)].concat();
    let taux = Some(Taux {
        a_partir_de: 100_000,
        fois: 1,
    });
    let banc = Banc::new("a.tar.gz", &gz(&octets));
    let echec = banc.extraire(&Bornes { taux, ..BORNES }, "");
    assert_eq!(echec, Err(Borne::Taux.into()));
}

/// Le contenu changé d'un octet se voit, là où le format a une somme de contrôle.
#[test]
fn un_contenu_abime_se_dit() {
    // Rangé tel quel : l'octet changé se décode sans erreur, seule la somme le trahit.
    let mut octets = fabriques::zip_range(&[("a", b"bonjour")]);
    let place = octets.windows(7).position(|o| o == b"bonjour").unwrap();
    octets[place] = b'B';
    let banc = Banc::new("a.zip", &octets);
    assert_eq!(banc.extraire(&BORNES, ""), Err(EchecDExtraction::Abime));

    // La fin du flux, après celle du tar : une somme fausse se lit aussi.
    let brut = tar_plein(&[("a", b"bonjour")]);
    for (nom, mut octets, depuis_la_fin) in
        [("a.tar.gz", gz(&brut), 8), ("a.tar.zst", zst(&brut), 1)]
    {
        let place = octets.len() - depuis_la_fin;
        octets[place] ^= 1;
        let banc = Banc::new(nom, &octets);
        assert_eq!(
            banc.extraire(&BORNES, ""),
            Err(EchecDExtraction::Abime),
            "{nom}"
        );
    }
}

/// Toutes les archives d'essai, un RAR compris, avec un mot de passe quand il en faut un.
fn toutes() -> Vec<(&'static str, Vec<u8>, &'static str)> {
    let elements: [(&str, &[u8]); 3] = [("d/", b""), ("d/a.txt", b"bonjour bonjour"), ("b", b"x")];
    let mut toutes: Vec<_> = partout(&elements)
        .into_iter()
        .map(|(nom, octets)| (nom, octets, ""))
        .collect();
    let rar = |nom| fs::read(donnees(nom)).unwrap();
    toutes.push(("a.rar", rar("version.rar"), ""));
    toutes.push(("b.rar", rar("comment-hpw-password.rar"), "password"));
    toutes
}

/// Essayer un mot de passe est lent exprès : une place sur neuf.
fn pas(secret: &str) -> usize {
    if secret.is_empty() { 1 } else { 9 }
}

/// Efface ce que l'essai d'avant a laissé, sans refaire le banc.
fn recommencer(banc: &Banc, octets: &[u8]) {
    fs::remove_dir_all(&banc.provisoire).unwrap();
    fs::create_dir(&banc.provisoire).unwrap();
    fs::write(&banc.archive, octets).unwrap();
}

#[test]
fn chaque_archive_coupee_a_chaque_octet() {
    for (nom, octets, secret) in toutes() {
        let banc = Banc::new(nom, &octets);
        let entiere = banc.extraire(&BORNES, secret).unwrap();
        for fin in (0..octets.len()).step_by(pas(secret)) {
            // Un tar n'est que des blocs : quelques coupes par bloc disent tout.
            if nom == "a.tar" && !matches!(fin % 512, 0 | 1 | 100 | 511) {
                continue;
            }
            recommencer(&banc, &octets[..fin]);
            // Après le dernier fichier, il peut ne manquer que la marque de fin, ou la somme d'un tar compressé.
            if let Ok(extrait) = banc.extraire(&BORNES, secret) {
                let tout_y_est = extrait.fichiers == entiere.fichiers && extrait.fin_incertaine;
                let permis = nom.ends_with("rar")
                    || nom == "a.tar"
                    || nom.starts_with("a.tar.") && tout_y_est;
                assert!(permis, "{nom} coupée à {fin}");
                assert!(extrait.fichiers <= entiere.fichiers, "{nom} coupée à {fin}");
            }
            banc.verifier_les_alentours();
        }
    }
}

#[test]
fn chaque_octet_change_ne_fait_ni_panique_ni_sortie() {
    for (nom, octets, secret) in toutes() {
        let banc = Banc::new(nom, &octets);
        for place in (0..octets.len()).step_by(pas(secret)) {
            // La somme de l'en-tête d'un tar trahit le moindre changement : quelques places suffisent.
            if nom == "a.tar" && (place >= 512 || place % 16 != 0) {
                continue;
            }
            let mut changes = octets.clone();
            // Tout l'octet, ou un seul bit.
            changes[place] ^= if place % 2 == 0 { 0xFF } else { 0x01 };
            recommencer(&banc, &changes);
            let _ = banc.extraire(&BORNES, secret);
            banc.verifier_les_alentours();
            assert!(ecrits(&banc) <= BORNES.place, "{nom}, octet {place}");
        }
    }
}
