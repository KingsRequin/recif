//! Le renommage en lot : prévoir les noms, puis renommer par Windows.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use recif_core::lot::{AVoir, Base, Regle, prevoir};
use recif_sys::operations::Demande;

use super::{Atelier, Rendu, chronometrer, passes, remplir};

pub fn mesurer(atelier: &Atelier) -> Rendu {
    let nombre = atelier.nombre;
    let noms: Vec<_> = (0..nombre)
        .map(|i| format!("Été IMG_{i}.JPG").into())
        .collect();
    let elements: Vec<_> = (noms.iter().cloned())
        .map(|nom| AVoir {
            nom,
            est_dossier: false,
        })
        .collect();
    let regle = Regle {
        base: Base::Modele {
            texte: "Vacances d'été #".to_owned(),
            depart: 1,
            chiffres: 5,
        },
        ..Regle::default()
    };
    let autres = (0..nombre).map(|i| OsString::from(format!("Été autre_{i}.JPG")));
    let melange = noms.iter().cloned().chain(autres).collect();
    for pris in [noms, melange] {
        let durees = passes(|_| {
            let (duree, prevus) = chronometrer(|| prevoir(&elements, &regle, &pris));
            assert_eq!(prevus.len(), nombre);
            Ok(duree)
        })?;
        atelier.dire(format_args!(
            "{nombre} noms prévus dans un dossier de {} : {durees}",
            pris.len()
        ));
    }

    let dossier = atelier.dossier("permutes")?;
    let permutes = nombre / 10;
    remplir(&dossier, permutes, false, |_| Vec::new())?;
    let durees = passes(|_| {
        let nom = |i: usize| dossier.join(format!("element-{:06}.txt", i % permutes));
        renommer(
            atelier,
            (0..permutes).map(|i| (nom(i), nom(i + 1))).collect(),
        )
    })?;
    atelier.dire(format_args!("{permutes} fichiers permutés : {durees}"));

    let dossier = atelier.dossier("nouveaux")?;
    remplir(&dossier, nombre, false, |_| Vec::new())?;
    let nom = |passe: usize, i: usize| nom_de_la_passe(&dossier, passe, i);
    let durees = passes(|passe| {
        renommer(
            atelier,
            (0..nombre)
                .map(|i| (nom(passe, i), nom(passe + 1, i)))
                .collect(),
        )
    })?;
    atelier.dire(format_args!("{nombre} fichiers renommés : {durees}"));
    Ok(())
}

fn nom_de_la_passe(dossier: &Path, passe: usize, i: usize) -> PathBuf {
    dossier.join(match passe {
        0 => format!("element-{i:06}.txt"),
        _ => format!("Passe {passe} {i:06}.txt"),
    })
}

fn renommer(atelier: &Atelier, paires: Vec<(PathBuf, PathBuf)>) -> Rendu<std::time::Duration> {
    let (duree, bilan) = chronometrer(|| atelier.faire(Demande::RenommerEnLot { paires }));
    let bilan = bilan?;
    if !bilan.restes.is_empty() || !bilan.provisoires.is_empty() {
        return Err("tout n'a pas été renommé".into());
    }
    Ok(duree)
}
