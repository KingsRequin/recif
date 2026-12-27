use super::*;
use crate::distant::Genre;

/// Les octets du protocole, écrits à la main : la relecture seule ne verrait pas deux erreurs qui se répondent.
#[test]
fn les_octets_sont_ceux_du_protocole() {
    assert_eq!(bonjour(), [0, 0, 0, 5, 1, 0, 0, 0, 3]);
    assert_eq!(
        Demande::EtatSuivi(b"/a").ecrire(7),
        [0, 0, 0, 11, 17, 0, 0, 0, 7, 0, 0, 0, 2, b'/', b'a']
    );
    let lire = Demande::Lire {
        poignee: b"h",
        position: 1 << 32,
        taille: 0x8000,
    };
    let attendu = [
        &[0, 0, 0, 22, 5, 0, 0, 0, 9, 0, 0, 0, 1, b'h'][..],
        &[0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0x80, 0],
    ];
    assert_eq!(lire.ecrire(9), attendu.concat());
    let ouvrir = Demande::Ouvrir {
        chemin: b"f",
        acces: acces::LIRE,
        attributs: Attributs::default(),
    };
    assert_eq!(
        ouvrir.ecrire(1),
        [
            0, 0, 0, 18, 3, 0, 0, 0, 1, 0, 0, 0, 1, b'f', 0, 0, 0, 1, 0, 0, 0, 0
        ]
    );
}

/// Une longueur se juge avant toute allocation, et un nombre annoncé ne réserve rien.
#[test]
fn un_paquet_geant_n_alloue_rien() {
    assert_eq!(longueur([0; 4]), Err(Illisible));
    assert_eq!(longueur((1_u32 << 20).to_be_bytes()), Ok(1 << 20));
    assert_eq!(longueur(((1_u32 << 20) + 1).to_be_bytes()), Err(Illisible));
    // Le début d'un message d'accueil (« Welcome »).
    assert_eq!(longueur(*b"Welc"), Err(Illisible));
    for genre in [102, 103, 104] {
        let corps = [&[genre, 0, 0, 0, 1][..], &[0xFF; 4]].concat();
        assert_eq!(Reponse::lire(&corps), Err(Illisible), "genre {genre}");
    }
    // Des attributs qui en annoncent quatre milliards d'autres.
    let corps = [&[105, 0, 0, 0, 1, 0x80, 0, 0, 0][..], &[0xFF; 4]].concat();
    assert_eq!(Reponse::lire(&corps), Err(Illisible));
}

#[test]
fn une_date_apres_2038_reste_juste() {
    let attributs = Attributs {
        mode: Some(0o100_644),
        dates: Some((0, 2_400_000_000)),
        ..Attributs::default()
    };
    assert_eq!(attributs.etat().modifie, Some(2_400_000_000));
}

#[test]
fn le_genre_vient_du_mode() {
    let genre = |mode| {
        let attributs = Attributs {
            mode,
            ..Attributs::default()
        };
        attributs.etat().genre
    };
    assert_eq!(genre(Some(0o040_755)), Genre::Dossier);
    assert_eq!(genre(Some(0o100_600)), Genre::Fichier);
    assert_eq!(genre(Some(0o120_777)), Genre::Lien);
    for special in [0o010_600, 0o020_600, 0o060_600, 0o140_600] {
        assert_eq!(genre(Some(special)), Genre::Special, "{special:o}");
    }
    assert_eq!(genre(Some(0o644)), Genre::Illisible);
    assert_eq!(genre(None), Genre::Illisible);
}

/// Le texte d'un serveur ne ressort nulle part ; certains n'en mettent pas.
#[test]
fn le_texte_d_un_refus_ne_se_garde_pas() {
    let sans_texte = [101, 0, 0, 0, 4, 0, 0, 0, 3];
    let avec = [&sans_texte[..], &[0, 0, 0, 6], b"secret", &[0, 0, 0, 0]].concat();
    for corps in [&sans_texte[..], &avec] {
        let lu = Reponse::lire(corps);
        assert_eq!(lu, Ok((4, Reponse::Statut(statut::DROIT))));
        assert!(!format!("{lu:?}").contains("secret"));
    }
}

#[test]
fn la_place_et_les_limites() {
    let nombres = |n: &[u64]| -> Vec<u8> { n.iter().flat_map(|n| n.to_be_bytes()).collect() };
    let dite = nombres(&[512, 4096, 1000, 300, 200, 0, 0, 0, 42, 0, 255]);
    let attendue = Place {
        libre: 200 * 4096,
        total: 1000 * 4096,
    };
    assert_eq!(place(&dite), Ok(attendue));
    assert_eq!(volume(&dite), Ok(42));
    assert_eq!(volume(&dite[..64]), Err(Illisible));
    assert_eq!(
        limites(&nombres(&[262_144, 261_120, 9, 0])),
        Ok((261_120, 9))
    );
    assert_eq!(limites(&nombres(&[1])), Err(Illisible));
}

#[test]
fn des_textes_a_la_suite() {
    let deux = avec_des_textes(&[b"/a", b"/bc"]);
    assert_eq!(deux, b"\0\0\0\x02/a\0\0\0\x03/bc");
    assert_eq!(les_textes(&deux), Ok(vec![&b"/a"[..], b"/bc"]));
    assert_eq!(les_textes(&deux[..8]), Err(Illisible));
}

/// Un nom, un chemin ou un contenu n'ira pas au journal par mégarde.
#[test]
fn debug_ne_dit_ni_nom_ni_contenu() {
    let attributs = Attributs::default();
    let nom = b"secret";
    let dits = [
        format!("{:?}", Demande::Etat(nom)),
        format!("{:?}", Demande::Renommer { de: nom, vers: nom }),
        format!("{:?}", Nomme { nom, attributs }),
        format!("{:?}", Reponse::Donnees(nom)),
        format!("{:?}", Reponse::Noms(vec![Nomme { nom, attributs }])),
    ];
    for dit in dits {
        assert!(
            !dit.contains("secret") && !dit.contains("115, 101"),
            "{dit}"
        );
    }
}
