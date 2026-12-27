use super::super::echange::{Nouvelle, Ordre, lire_nouvelle, lire_ordre};
use super::*;

#[test]
fn un_ordre_traverse_le_tube() {
    let charger = |chemin: &str, wid| Ordre::Charger {
        chargement: u64::MAX,
        chemin: chemin.into(),
        wid,
    };
    let ordres = [
        Ordre::Fond("#101113".into()),
        charger(r"\\?\C:\Été\a b.mkv", Some(-7)),
        charger(r"C:\a.mp3", None),
        Ordre::Pause(true),
        Ordre::Chercher(12.25),
        Ordre::Son(false),
        Ordre::Arreter,
    ];
    let octets: Vec<u8> = ordres.iter().flat_map(Ordre::en_octets).collect();
    let mut flux = octets.as_slice();
    for ordre in &ordres {
        assert_eq!(lire_ordre(&mut flux).unwrap(), *ordre);
    }
    assert!(flux.is_empty());
}

#[test]
fn une_nouvelle_traverse_le_tube() {
    use EvenementLecteur::*;
    let dit = |evenement| Nouvelle::Dit {
        chargement: 3,
        evenement,
    };
    let nouvelles = [
        Nouvelle::Commence {
            mode: ModeLecture::Video,
            chargement: 9,
        },
        Nouvelle::Commence {
            mode: ModeLecture::Son,
            chargement: 10,
        },
        dit(Pret),
        dit(PremiereImage),
        dit(Position {
            secondes: 1.5,
            duree: 0.0,
        }),
        dit(EnPause(true)),
        dit(EnPause(false)),
        dit(Fin),
        dit(Erreur),
        dit(Absent),
        dit(RienALire),
        Nouvelle::Note("refusé".into()),
    ];
    let octets: Vec<u8> = nouvelles.iter().flat_map(Nouvelle::en_octets).collect();
    let mut flux = octets.as_slice();
    for nouvelle in &nouvelles {
        assert_eq!(lire_nouvelle(&mut flux).unwrap(), *nouvelle);
    }
    assert!(flux.is_empty());
}

#[test]
fn une_note_trop_longue_se_coupe_entre_deux_lettres() {
    let octets = Nouvelle::Note(format!("a{}", "é".repeat(2_000))).en_octets();
    let Ok(Nouvelle::Note(lue)) = lire_nouvelle(&mut octets.as_slice()) else {
        panic!("une note");
    };
    assert_eq!(lue, format!("a{}", "é".repeat(499)));
}

#[test]
fn des_octets_faux_sont_une_erreur() {
    for faux in [
        &[0][..],
        &[99],
        &[2, 1, 0],
        // Une note, une couleur de quatre milliards d'octets.
        &[3, 255, 255, 255, 255],
        &[1, 255, 255, 255, 255],
    ] {
        assert!(lire_ordre(&mut &*faux).is_err(), "{faux:?}");
        assert!(lire_nouvelle(&mut &*faux).is_err(), "{faux:?}");
    }
    // Une position qui n'est pas un nombre.
    let mut octets = Nouvelle::Dit {
        chargement: 1,
        evenement: EvenementLecteur::Position {
            secondes: f64::NAN,
            duree: 1.0,
        },
    }
    .en_octets();
    assert!(lire_nouvelle(&mut octets.as_slice()).is_err());
    octets.pop();
    assert!(lire_nouvelle(&mut octets.as_slice()).is_err());
}
