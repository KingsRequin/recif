//! Ce qui entre dans une archive : chaque élément, une fois, sous le nom qu'il y prend. Aucun fichier ne s'ouvre, aucun lien ne se
//! suit.

use std::char::decode_utf16;
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::fs::{self, Metadata, ReadDir};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use recif_core::apercu::Jeton;
use recif_core::chemin::{CleDeChemin, ClesDesAncetres, chemin_exact, lettre_du_chemin, rebaser};
use recif_core::noms::Distincts;

use super::EchecDeCreation;

pub(super) enum Trouve {
    Dossier(Element),
    Fichier(Element),
    /// Un lien ou une jonction.
    Lien,
    Illisible(PathBuf),
}

pub(super) struct Element {
    /// À prendre à la lettre ([`chemin_exact`]).
    pub chemin: PathBuf,
    /// Son nom dans l'archive, séparé par « / ».
    pub nom: String,
    /// Son vrai nom ne s'écrit pas en Unicode.
    pub nom_corrige: bool,
    pub vu: Metadata,
}

/// Chaque source et son nom dans l'archive : son chemin depuis le dossier commun à toutes. Une source déjà contenue dans une autre
/// ne compte pas ; sur des disques différents, chacune prend son seul nom.
pub(super) fn racines(
    sources: &[PathBuf],
    jeton: &Jeton,
) -> Result<Vec<(PathBuf, String)>, EchecDeCreation> {
    let mut toutes: HashSet<CleDeChemin> = HashSet::with_capacity(sources.len());
    let mut uniques = Vec::with_capacity(sources.len());
    for source in sources {
        verifier(jeton)?;
        let cles = ClesDesAncetres::de(source);
        if toutes.insert(CleDeChemin::des_composants(source)) {
            uniques.push((source.as_path(), cles));
        }
    }
    let contenue = |cles: &ClesDesAncetres| cles.iter().skip(1).any(|cle| toutes.contains(cle));
    let gardees = uniques.iter().filter(|(_, cles)| !contenue(cles));
    let gardees: Vec<&Path> = gardees.map(|(source, _)| *source).collect();
    let mut commun = gardees.first().and_then(|premiere| premiere.parent());
    for source in &gardees {
        verifier(jeton)?;
        while let Some(dossier) = commun
            && !dans(source, dossier)
        {
            commun = dossier.parent();
        }
    }
    let mut distincts = Distincts::default();
    let mut nommer = |source: &Path| {
        let relatif = commun.and_then(|dossier| rebaser(source, dossier, Path::new("")));
        if let Some(relatif) = relatif.filter(|relatif| relatif.file_name().is_some()) {
            let noms: Vec<String> = relatif.iter().map(|nom| nom_unicode(nom).0).collect();
            return noms.join("/");
        }
        // Un disque entier porte sa lettre.
        let seul = source.file_name().map(OsStr::to_owned);
        let seul = seul.unwrap_or_else(|| {
            let lettre = lettre_du_chemin(source).map_or("Disque".to_owned(), String::from);
            OsString::from(lettre)
        });
        let nom = distincts.nommer(&seul, chemin_exact(source).is_dir());
        nom_unicode(&nom).0
    };
    let nommees = gardees
        .into_iter()
        .map(|source| verifier(jeton).map(|()| (source.to_owned(), nommer(source))));
    nommees.collect()
}

fn verifier(jeton: &Jeton) -> Result<(), EchecDeCreation> {
    if jeton.perime() {
        return Err(EchecDeCreation::Arrete);
    }
    Ok(())
}

/// Vrai si `chemin` est `dossier`, ou dedans.
fn dans(chemin: &Path, dossier: &Path) -> bool {
    rebaser(chemin, dossier, dossier).is_some()
}

/// `nom` en Unicode, et vrai s'il a fallu le changer : une unité isolée s'écrit par son numéro, pour que deux noms restent deux.
fn nom_unicode(nom: &OsStr) -> (String, bool) {
    if let Some(nom) = nom.to_str() {
        return (nom.to_owned(), false);
    }
    let mut ecrit = String::new();
    for lu in decode_utf16(nom.encode_wide()) {
        match lu {
            Ok(signe) => ecrit.push(signe),
            Err(isolee) => ecrit += &format!("_{:X}_", isolee.unpaired_surrogate()),
        }
    }
    (ecrit, true)
}

/// Montre à `visiter` chaque élément des `racines`, un dossier avant son contenu, sauf ce que `sauf` reconnaît.
pub(super) fn parcourir(
    racines: &[(PathBuf, String)],
    sauf: fn(&OsStr) -> bool,
    jeton: &Jeton,
    visiter: &mut dyn FnMut(Trouve) -> Result<(), EchecDeCreation>,
) -> Result<(), EchecDeCreation> {
    // Les dossiers ouverts, du plus haut au plus profond.
    let mut ouverts: Vec<(ReadDir, PathBuf, String)> = Vec::new();
    for (racine, nom) in racines {
        verifier(jeton)?;
        // À la lettre : « a. » se lirait « a ». Tout ce qu'un dossier contient en hérite.
        let exacte = chemin_exact(racine);
        let vu = fs::symlink_metadata(&exacte).ok();
        let corrige = racine.file_name().is_some_and(|nom| nom.to_str().is_none());
        entrer(exacte, (nom.clone(), corrige), vu, &mut ouverts, visiter)?;
        while let Some((lecture, chemin, devant)) = ouverts.last_mut() {
            verifier(jeton)?;
            let entree = match lecture.next() {
                Some(Ok(entree)) => entree,
                Some(Err(_)) => {
                    let illisible = Trouve::Illisible(chemin.clone());
                    ouverts.pop();
                    visiter(illisible)?;
                    continue;
                }
                None => {
                    ouverts.pop();
                    continue;
                }
            };
            let nom = entree.file_name();
            if sauf(&nom) {
                continue;
            }
            let (nom, corrige) = nom_unicode(&nom);
            let nom = format!("{devant}/{nom}");
            // Sur Windows, ce que le dossier en dit : l'élément ne s'ouvre pas.
            let vu = entree.metadata().ok();
            entrer(entree.path(), (nom, corrige), vu, &mut ouverts, visiter)?;
        }
    }
    Ok(())
}

/// Montre un élément, et ouvre son contenu si c'est un dossier.
fn entrer(
    chemin: PathBuf,
    (nom, nom_corrige): (String, bool),
    vu: Option<Metadata>,
    ouverts: &mut Vec<(ReadDir, PathBuf, String)>,
    visiter: &mut dyn FnMut(Trouve) -> Result<(), EchecDeCreation>,
) -> Result<(), EchecDeCreation> {
    let Some(vu) = vu else {
        return visiter(Trouve::Illisible(chemin));
    };
    if vu.is_symlink() {
        return visiter(Trouve::Lien);
    }
    let est_dossier = vu.is_dir();
    if est_dossier {
        match fs::read_dir(&chemin) {
            Ok(lecture) => ouverts.push((lecture, chemin.clone(), nom.clone())),
            Err(_) => return visiter(Trouve::Illisible(chemin)),
        }
    }
    let element = Element {
        chemin,
        nom,
        nom_corrige,
        vu,
    };
    visiter(if est_dossier {
        Trouve::Dossier(element)
    } else {
        Trouve::Fichier(element)
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use super::*;

    fn jeton(perime: bool) -> Jeton {
        Jeton::new(Arc::default(), u64::from(perime))
    }

    /// Dix mille éléments choisis d'un coup : un travail en carré prendrait des dizaines de secondes.
    #[test]
    fn dix_mille_sources_se_rangent_vite() {
        let sources: Vec<PathBuf> = (0..10_000)
            .map(|i| PathBuf::from(format!(r"D:\photos\{i}.jpg")))
            .collect();
        let debut = Instant::now();
        let racines = racines(&sources, &jeton(false)).unwrap();
        assert!(
            debut.elapsed() < Duration::from_secs(3),
            "{:?}",
            debut.elapsed()
        );
        assert_eq!(racines.len(), 10_000);
        assert_eq!(racines[7].1, "7.jpg");
    }

    #[test]
    fn l_arret_s_entend_avant_le_premier_fichier() {
        let sources = [PathBuf::from(r"D:\a"), PathBuf::from(r"D:\b")];
        let arret = racines(&sources, &jeton(true)).err();
        assert_eq!(arret, Some(EchecDeCreation::Arrete), "les racines");

        // Des fichiers seuls : aucun dossier ne s'ouvre.
        let racines = racines(&sources, &jeton(false)).unwrap();
        let mut vus = 0;
        let arret = parcourir(&racines, |_| false, &jeton(true), &mut |_| {
            vus += 1;
            Ok(())
        });
        assert_eq!(
            (arret, vus),
            (Err(EchecDeCreation::Arrete), 0),
            "le parcours"
        );
    }
}
