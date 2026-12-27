//! Le protocole des deux tubes : ce qui s'écrit se relit, et rien de faux ne passe, ne panique ni
//! ne réserve de place.

use std::io;

use super::super::echange::{
    Demande, Fiche, Reponse, echanger, ecrire_reponse, lire_demande, servir,
};
use super::*;

fn page(numero: u32, taille: (u32, u32)) -> Demande {
    Demande::Page {
        chemin: PathBuf::from(r"\\?\C:\é\a🐠.pdf"),
        empreinte: (u64::MAX, 7),
        numero,
        taille,
    }
}

fn ouvrir() -> Demande {
    Demande::Ouvrir(PathBuf::from(r"C:\a.pdf"))
}

fn fiche() -> Fiche {
    Fiche {
        empreinte: (1, 2),
        tailles: vec![(595.0, 842.0), (0.0, 0.0)],
        titre: Some("Été".to_owned()),
        auteur: None,
    }
}

/// Ce que Récif comprend quand l'enfant répond `octets` à `demande`.
fn recu(demande: &Demande, mut octets: &[u8]) -> io::Result<Result<Reponse, Echec>> {
    echanger(&mut io::sink(), &mut octets, demande)
}

fn ecrite(reponse: Result<Reponse, Echec>) -> Vec<u8> {
    let mut octets = Vec::new();
    ecrire_reponse(&mut octets, &reponse).unwrap();
    octets
}

#[test]
fn ce_qui_s_ecrit_se_relit() {
    for demande in [ouvrir(), page(3, (600, 849))] {
        let mut octets = Vec::new();
        let _ = echanger(&mut octets, &mut io::empty(), &demande);
        assert_eq!(lire_demande(&mut &octets[..]).unwrap(), demande);
        for coupe in 0..octets.len() {
            assert!(lire_demande(&mut &octets[..coupe]).is_err());
        }
    }
    let octets = ecrite(Ok(Reponse::Fiche(fiche())));
    assert_eq!(
        recu(&ouvrir(), &octets).unwrap(),
        Ok(Reponse::Fiche(fiche()))
    );
    for coupe in 0..octets.len() {
        assert!(recu(&ouvrir(), &octets[..coupe]).is_err(), "{coupe}");
    }
    let image = ImageRgba {
        largeur: 2,
        hauteur: 1,
        pixels: vec![1, 2, 3, 4, 5, 6, 7, 8],
    };
    let octets = ecrite(Ok(Reponse::Page(image.clone())));
    let relue = recu(&page(0, (2, 1)), &octets).unwrap();
    assert_eq!(relue, Ok(Reponse::Page(image)));
    assert!(recu(&page(0, (2, 1)), &octets[..8]).is_err(), "tronquée");
    for echec in [
        Echec::Illisible,
        Echec::Vide,
        Echec::Protege,
        Echec::DansLeNuage,
        Echec::TropGros,
    ] {
        assert_eq!(recu(&ouvrir(), &ecrite(Err(echec))).unwrap(), Err(echec));
    }
}

#[test]
fn une_reponse_fausse_est_une_erreur() {
    let empreinte = [0; 16];
    let long = |n: u32| n.to_le_bytes();
    let taille = [0; 8];
    let cas: [(&str, Vec<u8>); 7] = [
        ("issue inconnue", vec![6]),
        ("issue absurde", vec![255]),
        (
            "aucune page",
            [&[0], &empreinte[..], &long(0), &long(0), &long(0)].concat(),
        ),
        (
            "pages démesurées",
            [&[0], &empreinte[..], &long(u32::MAX)].concat(),
        ),
        (
            "moins de pages que dit",
            [&[0], &empreinte[..], &long(1 << 20), &taille].concat(),
        ),
        (
            "titre démesuré",
            [
                &[0],
                &empreinte[..],
                &long(1),
                &taille,
                &long(5000),
                &[b'a'; 5000],
                &long(0),
            ]
            .concat(),
        ),
        (
            "titre mal codé",
            [
                &[0],
                &empreinte[..],
                &long(1),
                &taille,
                &long(1),
                &[0xFF],
                &long(0),
            ]
            .concat(),
        ),
    ];
    for (nom, octets) in cas {
        assert!(recu(&ouvrir(), &octets).is_err(), "{nom}");
    }
    // Des dimensions impossibles sont celles d'une page abîmée.
    let faussees = Fiche {
        tailles: vec![
            (f32::NAN, 1.0),
            (f32::INFINITY, -3.0),
            (2.0, f32::NEG_INFINITY),
        ],
        ..fiche()
    };
    let octets = ecrite(Ok(Reponse::Fiche(faussees)));
    let Ok(Reponse::Fiche(lue)) = recu(&ouvrir(), &octets).unwrap() else {
        panic!("une fiche");
    };
    assert_eq!(lue.tailles, [(0.0, 1.0), (0.0, 0.0), (2.0, 0.0)]);
}

#[test]
fn servir_rouvre_ce_qu_il_n_a_plus_mais_pas_un_autre() {
    let (_com, _dossier, chemin) = ecrit(&pdf(&[PORTRAIT; 2], b"/Title (T)"));
    let demander = |demandes: &[Demande]| {
        let mut entree = Vec::new();
        for demande in demandes {
            let _ = echanger(&mut entree, &mut io::empty(), demande);
        }
        let mut sortie = Vec::new();
        servir(&entree[..], &mut sortie);
        sortie
    };
    let sortie = demander(&[Demande::Ouvrir(chemin.clone())]);
    let Ok(Reponse::Fiche(fiche)) = recu(&ouvrir(), &sortie).unwrap() else {
        panic!("il s'ouvre");
    };
    assert_eq!(
        (fiche.tailles.len(), fiche.titre.as_deref()),
        (2, Some("T"))
    );
    // Un processus neuf, à qui l'on demande tout de suite une page.
    let demande = Demande::Page {
        chemin: chemin.clone(),
        empreinte: fiche.empreinte,
        numero: 1,
        taille: (60, 85),
    };
    let sortie = demander(&[demande.clone(), demande.clone()]);
    assert_eq!(sortie.len(), 2 * (1 + 60 * 85 * 4), "deux pages");
    fs::write(&chemin, pdf(&[PORTRAIT; 3], b"")).unwrap();
    assert_eq!(demander(&[demande]), ecrite(Err(Echec::Illisible)));
    let absent = Demande::Ouvrir(PathBuf::from(r"C:\absent\a.pdf"));
    assert_eq!(demander(&[absent]), ecrite(Err(Echec::Illisible)));
}
